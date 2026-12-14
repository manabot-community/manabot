"""Admit seat input families and share the native decision settings for a game."""

from dataclasses import dataclass

from manabot.env.decision_settings import DecisionSettings
from manabot.env.observation import ObservationSpace, encode_policy_batch, shared_space
from manabot.policy.rows import PolicySpace
from manabot.policy.spans import ObservationSelection
import managym


def decision_settings(space: PolicySpace) -> DecisionSettings:
    if isinstance(space, PolicySpace):
        return space.settings
    return DecisionSettings.from_config(space.config)


def v11_decision_rows(
    space: ObservationSpace,
    observation: managym.Observation,
    *,
    blank_decision_memory: bool = False,
) -> ObservationSelection:
    batch = encode_policy_batch(
        space, [observation], blank_decision_memory=blank_decision_memory
    )
    return ObservationSelection.from_batch(space, batch)


@dataclass(frozen=True)
class GamePolicyInput:
    settings: DecisionSettings
    v11: ObservationSpace | None
    on_demand: bool

    @property
    def decision_memory(self) -> bool:
        return self.v11 is not None and self.v11.config.max_decision_records > 0

    @property
    def decision_memory_include_own(self) -> bool:
        return self.v11 is not None and self.v11.config.decision_memory_include_own


def game_input(*spaces: PolicySpace, seat_mana: bool) -> GamePolicyInput:
    """Resolve shared capacity and widen the encoder only when a v11 seat reads it."""
    if not spaces:
        spaces = (ObservationSpace(),)
    settings = decision_settings(spaces[0])
    fields = ("max_actions", "action_overflow")
    if seat_mana:
        fields += ("mana_payment", "mana_floats")
    for space in spaces[1:]:
        other = decision_settings(space)
        for field in fields:
            if getattr(other, field) != getattr(settings, field):
                raise ValueError(
                    f"players have different observation layouts ({field})"
                )
    v11 = [space for space in spaces if isinstance(space, ObservationSpace)]
    on_demand = len(v11) != len(spaces)
    if on_demand and any(space.config.decision_memory_include_own for space in v11):
        raise ValueError(
            "players have different observation layouts (decision_memory_include_own)"
        )
    shared = shared_space(*v11, seat_mana=seat_mana) if v11 else None
    return GamePolicyInput(settings, shared, on_demand)
