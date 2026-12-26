"""Internal critic value-head parameterizations over signed outcomes in [-1, 1].

Supports the standing scalar regression head alongside opt-in 3-bin win/draw/loss
(`categorical_wdl`) distributional critics. Every head exposes the same expected
signed outcome in [-1, 1] to collection, search, and evaluation.
"""

from collections.abc import Mapping
from dataclasses import dataclass
from typing import Literal

import numpy as np

type ValueHeadKind = Literal["scalar", "categorical_wdl"]


@dataclass(frozen=True)
class ValueHeadConfig:
    kind: ValueHeadKind = "scalar"

    def __post_init__(self) -> None:
        if self.kind not in ("scalar", "categorical_wdl"):
            raise ValueError(f"unknown value head kind {self.kind!r}")

    @property
    def output_dim(self) -> int:
        return 3 if self.kind == "categorical_wdl" else 1

    def to_metadata(self) -> dict[str, object]:
        return {"kind": self.kind}

    @classmethod
    def from_metadata(cls, raw: Mapping[str, object]) -> "ValueHeadConfig":
        if not isinstance(raw, Mapping):
            raise ValueError("value_head metadata must be a mapping")
        kind = raw.get("kind")
        if kind == "scalar":
            if set(raw) != {"kind"}:
                raise ValueError(f"unexpected scalar value_head fields: {sorted(raw)}")
            return SCALAR_VALUE_HEAD
        if kind == "categorical_wdl":
            if set(raw) != {"kind"}:
                raise ValueError(
                    f"unexpected categorical_wdl value_head fields: {sorted(raw)}"
                )
            return WDL_VALUE_HEAD
        raise ValueError(f"unknown value_head kind {kind!r}")


SCALAR_VALUE_HEAD = ValueHeadConfig()
WDL_VALUE_HEAD = ValueHeadConfig(kind="categorical_wdl")


def value_head_from_architecture(architecture: Mapping[str, object]) -> ValueHeadConfig:
    """Decode optional value_head metadata; legacy scalar checkpoints omit the key."""
    raw = architecture.get("value_head")
    if raw is None:
        return SCALAR_VALUE_HEAD
    if not isinstance(raw, Mapping):
        raise ValueError("architecture value_head must be a mapping")
    return ValueHeadConfig.from_metadata(raw)


def value_head_of(agent: object) -> ValueHeadConfig:
    """Resolve an agent's active value head, honoring legacy OutcomeConfig fixtures."""
    head = getattr(agent, "_value_head", None)
    if isinstance(head, ValueHeadConfig) and head.kind != "scalar":
        return head
    config = getattr(agent, "config", None)
    if getattr(config, "value_kind", "scalar") == "categorical_wdl":
        return WDL_VALUE_HEAD
    if isinstance(head, ValueHeadConfig):
        return head
    return SCALAR_VALUE_HEAD


def adapt_scalar_parameters_to_wdl(
    parameters: Mapping[str, np.ndarray],
    *,
    scale: float = 1.15,
    draw_bias: float = -4.0,
) -> dict[str, np.ndarray]:
    """Project a trained scalar critic readout (`value.2`) to a calibrated 3-bin WDL head.

    Maps scalar signed value `v = w^T h + b` to loss/draw/win logits
    `[-scale * v, draw_bias, +scale * v]`, so initial `E[WDL] ~= tanh(scale * v)`
    tracks `v` closely on `[-0.85, +0.85]` with ~0.9% draw prior and zero warm-start shock.
    """
    adapted = dict(parameters)
    weight = adapted.get("value.2.weight")
    bias = adapted.get("value.2.bias")
    if weight is None or bias is None:
        raise ValueError("scalar checkpoint missing value.2.weight or value.2.bias")
    if weight.ndim != 2 or weight.shape[0] != 1 or bias.shape != (1,):
        raise ValueError(
            "expected scalar value.2 shapes ([1, W], [1]), "
            f"got ({weight.shape}, {bias.shape})"
        )
    w = weight[0].astype(np.float32, copy=False)
    b = float(bias[0])
    adapted["value.2.weight"] = np.stack(
        (-scale * w, np.zeros_like(w), scale * w), axis=0
    ).astype(np.float32)
    adapted["value.2.bias"] = np.array(
        (-scale * b, draw_bias, scale * b), dtype=np.float32
    )
    return adapted
