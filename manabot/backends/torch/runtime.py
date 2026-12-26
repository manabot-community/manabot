"""Torch thread, precision and device setup, and policy construction.

The composition root has already chosen the device; a missing one is refused,
never replaced by CPU.
"""

from __future__ import annotations

from collections.abc import Iterator
from contextlib import contextmanager

import torch

from manabot.backends.torch import state
from manabot.backends.torch.policy import Policy
from manabot.backends.torch.precision import apply_matmul_precision
from manabot.policy.checkpoint import (
    PolicyCheckpoint,
)
from manabot.policy.config import PolicyConfig
from manabot.policy.rows import PolicySpace
from manabot.policy.value_head import (
    SCALAR_VALUE_HEAD,
    ValueHeadConfig,
    adapt_scalar_parameters_to_wdl,
)
from manabot.training.learning import Precision
from manabot.training.mps import mps_torch_error


def admit_execution(device: str) -> None:
    """Refuse an unavailable device before a run opens."""
    require_device(device)


def require_device(device: str) -> None:
    if device == "cuda" and not torch.cuda.is_available():
        raise ValueError("CUDA requested but unavailable; CPU fallback is forbidden")
    if device == "mps" and (error := mps_torch_error()) is not None:
        raise ValueError(error)
    if device == "mps" and not torch.backends.mps.is_available():
        raise ValueError("MPS requested but unavailable; CPU fallback is forbidden")


def configure(threads: int, precision: Precision, device: str) -> None:
    torch.set_num_threads(threads)
    apply_matmul_precision(precision)
    require_device(device)


def threads() -> int:
    return torch.get_num_threads()


def create_policy(
    space: PolicySpace,
    config: PolicyConfig,
    *,
    pretrained: PolicyCheckpoint | None = None,
    value_head: ValueHeadConfig = SCALAR_VALUE_HEAD,
    adapt_scalar_to_wdl: bool = False,
) -> Policy:
    if pretrained is not None:
        if (
            adapt_scalar_to_wdl
            and pretrained.value_head.kind == "scalar"
            and value_head.kind == "categorical_wdl"
        ):
            pretrained.require_model(config, SCALAR_VALUE_HEAD)
        else:
            pretrained.require_model(config, value_head)
        if pretrained.space != space:
            raise ValueError("pretrained policy has another observation config")
    agent = Policy.from_config(config, space=space)
    if value_head.kind != "scalar":
        agent._configure_value_head(value_head)
    if pretrained is not None:
        bound = pretrained.bound_parameters(agent.vocabulary)
        if (
            adapt_scalar_to_wdl
            and pretrained.value_head.kind == "scalar"
            and value_head.kind == "categorical_wdl"
        ):
            bound = adapt_scalar_parameters_to_wdl(bound)
        state.load_policy_arrays(agent, bound)
        agent.world_binding = pretrained.world_binding
    return agent


@contextmanager
def scoped(threads: int, precision: Precision, device: str) -> Iterator[None]:
    require_device(device)
    previous_threads = torch.get_num_threads()
    previous_precision = torch.get_float32_matmul_precision()
    previous_cudnn = torch.backends.cudnn.allow_tf32
    try:
        torch.set_num_threads(threads)
        apply_matmul_precision(precision)
        yield
    finally:
        torch.set_float32_matmul_precision(previous_precision)
        torch.backends.cudnn.allow_tf32 = previous_cudnn
        torch.set_num_threads(previous_threads)


@contextmanager
def preserve_rng(device: str) -> Iterator[None]:
    with torch.random.fork_rng(
        devices=[0] if device in {"cuda", "mps"} else [],
        device_type="mps" if device == "mps" else "cuda",
    ):
        yield


def memory_metrics(device: str) -> dict[str, int]:
    if device == "cuda":
        return {"memory/peak_allocated_cuda_bytes": torch.cuda.max_memory_allocated()}
    elif device == "mps":
        return {
            "memory/allocated_mps_bytes": torch.mps.current_allocated_memory(),
            "memory/driver_allocated_mps_bytes": torch.mps.driver_allocated_memory(),
        }
    return {}


def vram_peak_bytes(device: str) -> int | None:
    return torch.cuda.max_memory_reserved() if device == "cuda" else None


def reset_peak_memory(device: str) -> None:
    if device == "cuda":
        torch.cuda.reset_peak_memory_stats()


def synchronize(device: str) -> None:
    if device == "cuda":
        torch.cuda.synchronize()
    elif device == "mps":
        torch.mps.synchronize()
