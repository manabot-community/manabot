"""Configuration for opt-in decoupled long-horizon critic heads.

Kept free of Torch imports so checkpoint inspection and CLI paths stay lightweight.
"""

from typing import Literal

from pydantic import Field, model_validator

from manabot.infra.schema import Strict

DecoupledCriticMode = Literal["detached_mc", "aux_mc_trunk", "privileged_distill"]

DECOUPLED_WEIGHTS_FILE = "decoupled-critic.safetensors"
DECOUPLED_STATE_FILE = "decoupled-critic.json"
DECOUPLED_CONTINUATION_FILES: tuple[str, ...] = (
    DECOUPLED_WEIGHTS_FILE,
    DECOUPLED_STATE_FILE,
)


class DecoupledCriticConfig(Strict):
    """Decoupled long-horizon value head trained alongside the standing GAE critic.

    - `detached_mc`: stop-gradient auxiliary head on Scene value features trained
      with `mc_lambda` returns (1.0 = exact terminal outcomes + self-bootstrap at
      exact-quota cuts) over uniform uncensored rows.
    - `aux_mc_trunk`: same decoupled readout plus a damped auxiliary MC gradient
      into the shared Scene trunk on active minibatch rows (leaving GAE advantages
      unchanged).
    - `privileged_distill`: asymmetric privileged critic seeing both viewer and
      opponent-hand Scene features trained on `mc_lambda` returns, distilled into
      the viewer-safe detached public value head.
    """

    mode: DecoupledCriticMode
    mc_lambda: float = Field(default=1.0, ge=0.0, le=1.0)
    learning_rate: float = Field(default=1e-4, gt=0.0, allow_inf_nan=False)
    max_grad_norm: float = Field(default=0.5, gt=0.0, allow_inf_nan=False)
    rows_per_update: int = Field(default=4096, ge=1, strict=True)
    minibatch_rows: int = Field(default=256, ge=1, strict=True)
    trunk_weight: float = Field(default=0.25, ge=0.0, allow_inf_nan=False)
    distill_outcome_blend: float = Field(
        default=0.0, ge=0.0, le=1.0, allow_inf_nan=False
    )
    ema: float = Field(default=0.99, ge=0.0, lt=1.0, allow_inf_nan=False)
    export_as_value: bool = True
    seed_offset: int = Field(default=31_337, ge=0, strict=True)

    @model_validator(mode="after")
    def _validate_mode_fields(self) -> "DecoupledCriticConfig":
        if self.mode == "aux_mc_trunk" and self.trunk_weight <= 0.0:
            raise ValueError("aux_mc_trunk requires positive trunk_weight")
        return self

    @property
    def needs_opponent_observations(self) -> bool:
        return self.mode == "privileged_distill"
