"""Host validation shared by policy backends before preparing observation indexes.

Native batches certify row boundaries and joins. Admission binds those rows to
the policy layout, saved vocabularies and optional memory inputs.
"""

from dataclasses import dataclass

import numpy as np

from manabot.env.observation import ObservationSpace
from manabot.infra.config import ModelConfig, ObservationConfig
from manabot.policy.prepare import (
    Tables,
)
from manabot.policy.readings import Readings


def binding(model: ModelConfig, space: ObservationSpace, readings: Readings) -> str:
    """The configuration a prepared batch belongs to, independent of weights.

    Compared in process and stored nowhere; the readings (and so the saved
    widths) are part of it, since they decide every prepared number."""
    key = model.model_dump_json() + "\n" + space.config.model_dump_json()
    return key + f"\nreadings={sorted(readings.items())}"


class BindingCache:
    """Reuse a binding while the model, observation config and readings match its snapshot."""

    def __init__(self) -> None:
        self.snapshot: tuple[ModelConfig, ObservationConfig, Readings, str] | None = (
            None
        )

    def get(
        self, model: ModelConfig, space: ObservationSpace, readings: Readings
    ) -> str:
        cached = self.snapshot
        if cached is None or cached[:3] != (model, space.config, readings):
            cached = (
                model.model_copy(deep=True),
                space.config.model_copy(deep=True),
                dict(readings),
                binding(model, space, readings),
            )
            self.snapshot = cached
        return cached[3]


def history_config(config: ModelConfig, observation_space: ObservationSpace) -> None:
    """Check the optional history encoders against their native observation contract."""
    if (
        config.decision_memory != "none"
        and not observation_space.config.max_decision_records
    ):
        raise ValueError(
            "decision-memory model requires explicit observation capacities"
        )
    if config.decision_memory != "none" and not config.catalog_records():
        raise ValueError("decision memory requires a catalog world")
    if config.recent_events and (
        config.world is None or observation_space.config.policy_history_version != 1
    ):
        raise ValueError("recent events require world and policy_history_version=1")
    if (
        not config.recent_events
        and observation_space.config.policy_history_version != 0
    ):
        raise ValueError(
            "history observation contract requires recent_events ActorCritic"
        )


@dataclass(frozen=True)
class Spec:
    """Configuration and immutable vocabularies shared by admission and preparation."""

    model: ModelConfig
    space: ObservationSpace
    tables: Tables
    definition_count: int

    @property
    def binding(self) -> str:
        return binding(self.model, self.space, self.tables.layout.readings)


def definition_ids(
    ids: np.ndarray, size: int, lookup: np.ndarray | None = None
) -> np.ndarray:
    """Validate transport ids and return their optional catalog rows."""
    kind = "semantic" if lookup is not None else "card"
    message = f"policy received an unadmitted {kind} definition"
    if (ids.dtype.kind not in "iu" and not (ids == np.floor(ids)).all()) or not (
        (ids >= 0) & (ids < size)
    ).all():
        raise ValueError(message)
    rows = ids.astype(np.int64)
    if lookup is not None:
        rows = lookup[rows]
        if (rows < 0).any():
            raise ValueError(message)
    return rows
