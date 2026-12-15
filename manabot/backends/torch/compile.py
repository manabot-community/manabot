"""CUDA forward compilation for Torch training and evaluation.

Inductor compiles board scoring and program encoding with dynamic shapes.
A weak-key cache holds the single- and multi-sequence callables for each
policy and execution mode outside the module tree used by optimizers,
checkpoints and EMA copies.

Before the first compiled call for a handle, `compile_cache` checks the
machine-wide local disk cache and then R2 (persisting R2 hits locally so later
processes and entry points reuse them without network traffic). Process exit
exports one snapshot of the accumulated artifacts.

Only CUDA forwards opt in; CPU, MPS, debug forwards, and explicit eager scopes
run eagerly. CUDA Graphs (`mode="reduce-overhead"`) are intentionally omitted
because variable graph and program shapes trigger excessive captures.
"""

from __future__ import annotations

from collections.abc import Callable, Iterator
from contextlib import contextmanager
from contextvars import ContextVar
import os
from typing import TYPE_CHECKING, Any
from weakref import WeakKeyDictionary

import torch
from torch.fx.experimental.dynamic_spec import ShapesSpec

from manabot.backends.torch.compile_cache import cache_enabled, cache_key, load_cache

if TYPE_CHECKING:
    from manabot.backends.torch.policy import BoardEncoder

_EAGER_OVERRIDE: ContextVar[bool] = ContextVar(
    "manabot_torch_eager_forward", default=False
)
type _ForwardBody = Callable[..., Any]
type _HandleKey = tuple[
    _ForwardBody, ShapesSpec, torch.device, bool, bool, torch.dtype | None
]
_COMPILED_FORWARDS: WeakKeyDictionary[BoardEncoder, dict[_HandleKey, _ForwardBody]] = (
    WeakKeyDictionary()
)
_DEFAULT_MAX_COMPILE_THREADS = 4


def env_compile_enabled() -> bool:
    """Whether `MANABOT_TORCH_COMPILE` allows CUDA compilation (default: enabled)."""
    value = os.environ.get("MANABOT_TORCH_COMPILE", "1").strip().lower()
    return value not in {"0", "false", "no", "off"}


@contextmanager
def eager_forward() -> Iterator[None]:
    """Run Torch policy forwards eagerly within this scope (for parity/benchmarks)."""
    token = _EAGER_OVERRIDE.set(True)
    try:
        yield
    finally:
        _EAGER_OVERRIDE.reset(token)


def compilation_allowed() -> bool:
    """Whether ambient process/context controls allow compiled CUDA forwards."""
    return not _EAGER_OVERRIDE.get() and env_compile_enabled()


def _configure_inductor_threads() -> None:
    """Cap default Inductor worker processes unless the environment chose one.

    High-core hosts default Inductor to up to 32 compiler workers, multiplying
    host RSS during packed multi-seed training.
    """
    if "TORCHINDUCTOR_COMPILE_THREADS" in os.environ:
        return
    import torch._inductor.config as inductor_config

    if inductor_config.compile_threads > _DEFAULT_MAX_COMPILE_THREADS:
        inductor_config.compile_threads = _DEFAULT_MAX_COMPILE_THREADS


def run_compiled_forward[R](
    policy: BoardEncoder,
    body: Callable[..., R],
    *inputs: object,
    dynamic_shapes: ShapesSpec,
) -> R:
    """Run the compiled forward body, warming from local/R2 MegaCache on first use."""
    device = policy.words.weight.device
    dtype = (
        torch.get_autocast_dtype("cuda")
        if device.type == "cuda" and torch.is_autocast_enabled("cuda")
        else None
    )
    key = (
        body,
        dynamic_shapes,
        device,
        torch.is_grad_enabled(),
        torch.is_inference_mode_enabled(),
        dtype,
    )
    handles = _COMPILED_FORWARDS.setdefault(policy, {})
    compiled = handles.get(key)
    if compiled is not None:
        return compiled(policy, *inputs)

    if cache_enabled():
        load_cache(cache_key(policy, device))
    _configure_inductor_threads()
    compiled = torch.compile(
        body,
        backend="inductor",
        fullgraph=True,
        dynamic_shapes=dynamic_shapes,
        isolate_recompiles=True,
    )
    result = compiled(policy, *inputs)
    handles[key] = compiled
    return result
