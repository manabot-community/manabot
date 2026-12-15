"""Group weights for new self-play games, indexed by completed learner decisions.

The schedule owns no decks or runtime state. Groups name the contiguous
groups in a run's deck source, in roster order.
"""

from __future__ import annotations

from dataclasses import dataclass
from math import isfinite
from typing import Annotated

import numpy as np
from pydantic import (
    Field,
    model_validator,
)

from manabot.infra.identity import StrictModel
from manabot.training.learning import completed_transitions


class DeckStage(StrictModel):
    name: str = Field(min_length=1)
    weights: tuple[Annotated[float, Field(ge=0, allow_inf_nan=False)], ...]
    transitions: int | None = Field(default=None, ge=1, strict=True)
    blend_transitions: int = Field(default=0, ge=0, strict=True)

    @model_validator(mode="after")
    def valid_stage(self) -> DeckStage:
        total = sum(self.weights)
        if not isfinite(total) or total <= 0:
            raise ValueError("stage weights must have a finite positive sum")
        if self.transitions is not None and self.blend_transitions > self.transitions:
            raise ValueError("blend cannot exceed the stage length")
        return self


class DeckSchedule(StrictModel):
    groups: tuple[str, ...] = Field(min_length=1)
    stages: tuple[DeckStage, ...] = Field(min_length=1)
    same_group_prob: float = Field(default=1.0, ge=0, le=1, allow_inf_nan=False)
    group_families: tuple[int, ...] = Field(
        default=(), exclude_if=lambda families: not families
    )
    same_family_prob: float = Field(
        default=0.0, ge=0, le=1, allow_inf_nan=False, exclude_if=lambda p: p == 0.0
    )

    @model_validator(mode="after")
    def valid_schedule(self) -> DeckSchedule:
        if any(not group.strip() for group in self.groups) or len(
            set(self.groups)
        ) != len(self.groups):
            raise ValueError("deck schedule groups must be nonempty and unique")
        if any(len(stage.weights) != len(self.groups) for stage in self.stages):
            raise ValueError("stage weights must align with deck schedule groups")
        if any(stage.transitions is None for stage in self.stages[:-1]) or (
            self.stages[-1].transitions is not None
        ):
            raise ValueError("only the last deck stage must be open-ended")
        if self.group_families:
            if len(self.group_families) != len(self.groups):
                raise ValueError("group_families must align with deck schedule groups")
            if any(family < 0 for family in self.group_families):
                raise ValueError("group_families must be nonnegative integers")
        elif self.same_family_prob > 0.0:
            raise ValueError("same_family_prob requires group_families")
        return self


def _stage_at(
    schedule: DeckSchedule, learner_transitions: int | None
) -> tuple[int, int]:
    """Zero-based stage index and elapsed decisions before the next update."""
    elapsed = completed_transitions(learner_transitions)
    for index, stage in enumerate(schedule.stages):
        length = stage.transitions
        if length is None or elapsed < length:
            return index, elapsed
        elapsed -= length
    raise AssertionError("the last stage has no end")


def active_stage(
    schedule: DeckSchedule,
    *,
    learner_transitions: int | None,
) -> int:
    """Zero-based stage index for the update about to run."""
    return _stage_at(schedule, learner_transitions)[0]


# Metric names use these strings; per-row cohort codes index them (-1 is none).
COHORTS = ("old", "new")


@dataclass(frozen=True)
class StageCohorts:
    """Groups an update's stage inherited (`old`) and introduced (`new`)."""

    stage: int
    stage_start_transitions: int
    old_groups: tuple[int, ...]
    new_groups: tuple[int, ...]


def stage_cohorts(
    schedule: DeckSchedule,
    *,
    learner_transitions: int | None,
) -> StageCohorts:
    """Partition the groups by when a stage first used them.

    A replaced group stays `old`, so retention of it remains measurable.
    """
    stage = active_stage(schedule, learner_transitions=learner_transitions)
    earlier = schedule.stages[:stage]
    start = sum(past.transitions or 0 for past in earlier)
    seen = {g for past in earlier for g, w in enumerate(past.weights) if w > 0}
    return StageCohorts(
        stage=stage,
        stage_start_transitions=start,
        old_groups=tuple(sorted(seen)),
        new_groups=tuple(
            g
            for g, w in enumerate(schedule.stages[stage].weights)
            if w > 0 and g not in seen
        ),
    )


def classify_cohort_rows(
    schedule: DeckSchedule,
    deck_groups: np.ndarray,
    *,
    learner_transitions: int | None,
) -> np.ndarray:
    """Each row's `COHORTS` index from its acting seat's deck group."""
    old = stage_cohorts(schedule, learner_transitions=learner_transitions).old_groups
    codes = np.where(np.isin(deck_groups, old), 0, 1)
    return np.where(deck_groups < 0, -1, codes).astype(np.int8)


def _normalized(weights: tuple[float, ...]) -> tuple[float, ...]:
    total = sum(weights)
    return tuple(weight / total for weight in weights)


def active_group_weights(
    schedule: DeckSchedule,
    *,
    learner_transitions: int | None,
) -> tuple[float, ...]:
    """Mix normalized stage targets for the update about to run."""
    index, elapsed = _stage_at(schedule, learner_transitions)
    stage = schedule.stages[index]
    target = _normalized(stage.weights)
    blend = stage.blend_transitions
    if index == 0 or elapsed >= blend:
        return target
    previous = _normalized(schedule.stages[index - 1].weights)
    alpha = elapsed / blend
    return tuple(
        (1.0 - alpha) * start + alpha * end
        for start, end in zip(previous, target, strict=True)
    )
