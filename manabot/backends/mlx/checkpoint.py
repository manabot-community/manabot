"""Load portable policy weights into the MLX forward.

Sequential module indices gain an MLX `layers` component.
"""

from pathlib import Path
import re
from typing import Literal

import mlx.core as mx
import mlx.nn as nn
from mlx.utils import tree_flatten, tree_unflatten
import numpy as np

from manabot.backends.mlx.arrays import precision_dtype
from manabot.backends.mlx.policy import MLXPolicy
from manabot.policy.checkpoint import (
    ParameterArrays,
    PolicyCheckpoint,
    read_policy_checkpoint,
)
from manabot.policy.protocol import Precision
from manabot.policy.rows import PolicySpace

_SEQUENTIAL = re.compile(r"(^|\.)(projection|mlp|score|value)\.(\d+)\.")
_GRU = {
    "gru.weight_ih_l0": "gru.Wx",
    "gru.weight_hh_l0": "gru.Wh",
    "gru.bias_ih_l0": "gru.input_bias",
    "gru.bias_hh_l0": "gru.hidden_bias",
}


def mlx_parameters(canonical: ParameterArrays) -> dict[str, np.ndarray]:
    """Map PyTorch GRU leaves and sequential indices into MLX names."""
    out: dict[str, np.ndarray] = {}
    for name, tensor in canonical.items():
        leaf = _GRU.get(name) or _SEQUENTIAL.sub(r"\1\2.layers.\3.", name)
        if leaf in out:
            raise KeyError(f"two tensors map to {leaf}")
        out[leaf] = np.ascontiguousarray(tensor)
    return out


def _install(policy: nn.Module, parameters: ParameterArrays) -> None:
    """Verify the checkpoint's parameter names and shapes before installing weights."""
    expected = dict(tree_flatten(policy.parameters()))
    unmapped = sorted(set(parameters) ^ set(expected))
    if unmapped:
        raise KeyError(f"canonical and MLX parameters differ: {unmapped}")
    for key, value in parameters.items():
        if tuple(expected[key].shape) != value.shape:
            raise ValueError(
                f"{key}: canonical {value.shape}, MLX {expected[key].shape}"
            )
    policy.update(
        tree_unflatten([(key, mx.array(value)) for key, value in parameters.items()])
    )


def assemble(
    checkpoint: PolicyCheckpoint, *, precision: Precision | None = None
) -> MLXPolicy:
    policy = MLXPolicy(
        checkpoint.model,
        checkpoint.space,
        precision=precision,
        value_head=checkpoint.value_head,
    )
    _install(policy, mlx_parameters(checkpoint.bound_parameters(policy.vocabulary)))
    policy.world_binding = checkpoint.world_binding
    return policy


class MLXBackend:
    """Load fixed-weight MLX policies at the requested or width-derived precision."""

    name: Literal["mlx"] = "mlx"

    def __init__(self, precision: Precision | None = None) -> None:
        if precision is not None:
            precision_dtype(precision)
        self.precision = precision

    @staticmethod
    def gpu_available() -> bool:
        """Whether MLX can run inference on Metal."""
        return mx.metal.is_available()

    @staticmethod
    def clear_allocator_cache() -> None:
        mx.clear_cache()

    def load_policy(
        self, path: str | Path | PolicyCheckpoint
    ) -> tuple[MLXPolicy, PolicySpace]:
        checkpoint = (
            path if isinstance(path, PolicyCheckpoint) else read_policy_checkpoint(path)
        )
        policy = assemble(checkpoint, precision=self.precision)
        policy.prepare_inference()
        return policy, checkpoint.space
