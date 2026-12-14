"""Native offer limits and mana settings for a game."""

from typing import Literal

from pydantic import BaseModel, ConfigDict, Field

from managym import ManaFloats, ManaPayment

__all__ = ["DecisionSettings"]


class DecisionSettings(BaseModel):
    model_config = ConfigDict(extra="forbid", frozen=True)

    max_actions: int = Field(default=512, gt=0)
    action_overflow: Literal["error", "first-legal"] = "error"
    mana_payment: ManaPayment = "manual"
    mana_floats: ManaFloats = "off"


def shared_settings(*seats: DecisionSettings, seat_mana: bool) -> DecisionSettings:
    """Require equal offer limits. Scalar simulations also share mana settings."""
    if not seats:
        return DecisionSettings()
    first = seats[0]
    fields = ("max_actions", "action_overflow")
    if seat_mana:
        fields += ("mana_payment", "mana_floats")
    for other in seats[1:]:
        for field in fields:
            if getattr(other, field) != getattr(first, field):
                raise ValueError(f"players have different decision settings ({field})")
    return first
