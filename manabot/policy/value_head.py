"""Internal critic value-head parameterizations over signed outcomes in [-1, 1].

Supports the standing scalar regression head alongside opt-in 3-bin win/draw/loss
(`categorical_wdl`) and multi-bin Histogram Loss Gaussian (`hl_gauss`,
Farebrother et al. 2024) distributional critics. Every head exposes the same
expected signed outcome in [-1, 1] to collection, search, and evaluation.
"""

from collections.abc import Mapping
from dataclasses import dataclass
import math
from typing import Literal

import numpy as np
from numpy.typing import NDArray

type ValueHeadKind = Literal["scalar", "categorical_wdl", "hl_gauss"]

HL_GAUSS_DEFAULT_BINS = 21
HL_GAUSS_DEFAULT_SIGMA_RATIO = 0.75


@dataclass(frozen=True)
class ValueHeadConfig:
    kind: ValueHeadKind = "scalar"
    bins: int | None = None
    sigma_ratio: float | None = None

    def __post_init__(self) -> None:
        if self.kind not in ("scalar", "categorical_wdl", "hl_gauss"):
            raise ValueError(f"unknown value head kind {self.kind!r}")
        if self.kind == "hl_gauss":
            if self.bins is None or isinstance(self.bins, bool) or self.bins < 3:
                raise ValueError("hl_gauss value head requires integer bins >= 3")
            if (
                self.sigma_ratio is None
                or isinstance(self.sigma_ratio, bool)
                or not math.isfinite(self.sigma_ratio)
                or self.sigma_ratio <= 0
            ):
                raise ValueError("hl_gauss value head requires finite sigma_ratio > 0")
        elif self.bins is not None or self.sigma_ratio is not None:
            raise ValueError(
                f"value head {self.kind!r} does not accept bins or sigma_ratio"
            )

    @property
    def output_dim(self) -> int:
        if self.kind == "scalar":
            return 1
        if self.kind == "categorical_wdl":
            return 3
        assert self.bins is not None
        return self.bins

    @property
    def bin_width(self) -> float:
        if self.kind != "hl_gauss":
            raise ValueError("bin_width is only defined for hl_gauss value heads")
        assert self.bins is not None
        return 2.0 / (self.bins - 1)

    @property
    def sigma(self) -> float:
        if self.kind != "hl_gauss":
            raise ValueError("sigma is only defined for hl_gauss value heads")
        assert self.sigma_ratio is not None
        return self.sigma_ratio * self.bin_width

    def hl_gauss_centers(self) -> NDArray[np.float32]:
        """Equally spaced signed-outcome bin centers spanning [-1, +1] inclusively."""
        if self.kind != "hl_gauss":
            raise ValueError("hl_gauss_centers requires an hl_gauss value head")
        assert self.bins is not None
        return np.linspace(-1.0, 1.0, self.bins, dtype=np.float32)

    def hl_gauss_edges(self) -> NDArray[np.float32]:
        """`bins + 1` edges extended by half a bin width so centers hit exact ±1."""
        if self.kind != "hl_gauss":
            raise ValueError("hl_gauss_edges requires an hl_gauss value head")
        assert self.bins is not None
        half = 0.5 * self.bin_width
        return np.linspace(-1.0 - half, 1.0 + half, self.bins + 1, dtype=np.float32)

    def to_metadata(self) -> dict[str, object]:
        if self.kind == "scalar":
            return {"kind": "scalar"}
        if self.kind == "categorical_wdl":
            return {"kind": "categorical_wdl"}
        return {
            "kind": "hl_gauss",
            "bins": self.bins,
            "sigma_ratio": self.sigma_ratio,
        }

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
        if kind == "hl_gauss":
            if set(raw) != {"kind", "bins", "sigma_ratio"}:
                raise ValueError(
                    f"unexpected hl_gauss value_head fields: {sorted(raw)}"
                )
            bins = raw["bins"]
            sigma_ratio = raw["sigma_ratio"]
            if not isinstance(bins, int) or isinstance(bins, bool):
                raise ValueError("hl_gauss bins must be an integer")
            if not isinstance(sigma_ratio, (int, float)) or isinstance(
                sigma_ratio, bool
            ):
                raise ValueError("hl_gauss sigma_ratio must be a number")
            return cls(kind="hl_gauss", bins=bins, sigma_ratio=float(sigma_ratio))
        raise ValueError(f"unknown value_head kind {kind!r}")


SCALAR_VALUE_HEAD = ValueHeadConfig()
WDL_VALUE_HEAD = ValueHeadConfig(kind="categorical_wdl")


def hl_gauss_value_head(
    bins: int = HL_GAUSS_DEFAULT_BINS,
    sigma_ratio: float = HL_GAUSS_DEFAULT_SIGMA_RATIO,
) -> ValueHeadConfig:
    return ValueHeadConfig(kind="hl_gauss", bins=bins, sigma_ratio=sigma_ratio)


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
