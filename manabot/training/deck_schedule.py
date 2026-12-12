"""Group weights for new self-play games, indexed by completed learner decisions.

The schedule owns no decks or runtime state. Groups name the contiguous
groups in a run's deck source, in roster order.
"""

from __future__ import annotations

from collections.abc import Mapping
from dataclasses import dataclass
from math import isfinite
from typing import Annotated, Literal
import warnings

import numpy as np
from pydantic import Field, model_validator

from manabot.infra.identity import StrictModel
from manabot.training.learning import UPDATE_SCHEDULE_REMOVAL, completed_transitions


class DeckStage(StrictModel):
    name: str = Field(min_length=1)
    weights: tuple[Annotated[float, Field(ge=0, allow_inf_nan=False)], ...]
    transitions: Annotated[int, Field(ge=1, strict=True)] | None = Field(
        default=None, exclude_if=lambda value: value is None
    )
    blend_transitions: Annotated[int, Field(ge=0, strict=True)] | None = Field(
        default=None, exclude_if=lambda value: value is None
    )
    # compatibility: remove in 0.4.0 (decision-indexed-schedules)
    updates: Annotated[int, Field(ge=1, strict=True)] | None = Field(
        default=None, exclude_if=lambda value: value is None
    )
    blend_updates: Annotated[int, Field(ge=0, strict=True)] | None = Field(
        default=None, exclude_if=lambda value: value is None
    )

    @model_validator(mode="before")
    @classmethod
    def legacy_stage(cls, data: object) -> object:
        # An explicit updates=None is the open-ended stage in historical saves.
        if isinstance(data, Mapping) and ("updates" in data or "blend_updates" in data):
            if "transitions" in data or "blend_transitions" in data:
                raise ValueError("cannot mix deck stage clocks")
            warnings.warn(UPDATE_SCHEDULE_REMOVAL, DeprecationWarning, stacklevel=3)
            if data.get("blend_updates") is None:
                return {**data, "blend_updates": 10}
        return data

    @property
    def clock(self) -> Literal["learner_transitions", "updates"]:
        return "updates" if self.blend_updates is not None else "learner_transitions"

    @property
    def length(self) -> int | None:
        return self.transitions if self.clock == "learner_transitions" else self.updates

    @model_validator(mode="after")
    def valid_stage(self) -> DeckStage:
        total = sum(self.weights)
        if not isfinite(total) or total <= 0:
            raise ValueError("stage weights must have a finite positive sum")
        if (
            self.transitions is not None
            and (self.blend_transitions or 0) > self.transitions
        ):
            raise ValueError("blend_transitions cannot exceed the stage length")
        if self.updates is not None and (self.blend_updates or 0) > self.updates:
            raise ValueError("blend_updates cannot exceed the stage length")
        return self


class DeckSchedule(StrictModel):
    groups: tuple[str, ...] = Field(min_length=1)
    stages: tuple[DeckStage, ...] = Field(min_length=1)
    same_group_prob: float = Field(default=1.0, ge=0, le=1, allow_inf_nan=False)

    @model_validator(mode="after")
    def valid_schedule(self) -> DeckSchedule:
        if any(not group.strip() for group in self.groups) or len(
            set(self.groups)
        ) != len(self.groups):
            raise ValueError("deck schedule groups must be nonempty and unique")
        if any(len(stage.weights) != len(self.groups) for stage in self.stages):
            raise ValueError("stage weights must align with deck schedule groups")
        if any(stage.clock != self.clock for stage in self.stages):
            raise ValueError("cannot mix deck stage clocks")
        if any(stage.length is None for stage in self.stages[:-1]) or (
            self.stages[-1].length is not None
        ):
            raise ValueError("only the last deck stage must be open-ended")
        return self

    @property
    def clock(self) -> Literal["learner_transitions", "updates"]:
        return self.stages[0].clock


def _stage_at(
    schedule: DeckSchedule, update: int | None, learner_transitions: int | None
) -> tuple[int, int]:
    """Zero-based stage index and elapsed work before the next update."""
    if schedule.clock == "learner_transitions":
        elapsed = completed_transitions(learner_transitions)
    else:
        if update is None or update < 1:
            raise ValueError("update must be positive")
        elapsed = update - 1
    for index, stage in enumerate(schedule.stages):
        length = stage.length
        if length is None or elapsed < length:
            return index, elapsed
        elapsed -= length
    raise AssertionError("the last stage has no end")


def active_stage(
    schedule: DeckSchedule,
    update: int | None = None,
    *,
    learner_transitions: int | None = None,
) -> int:
    """Zero-based stage index for the update about to run."""
    return _stage_at(schedule, update, learner_transitions)[0]


# Metric names use these strings; per-row cohort codes index them (-1 is none).
COHORTS = ("old", "new")


@dataclass(frozen=True)
class StageCohorts:
    """Groups an update's stage inherited (`old`) and introduced (`new`)."""

    stage: int
    stage_start_transitions: int | None
    # compatibility: remove in 0.4.0 (decision-indexed-schedules)
    stage_start_update: int | None
    old_groups: tuple[int, ...]
    new_groups: tuple[int, ...]


def stage_cohorts(
    schedule: DeckSchedule,
    update: int | None = None,
    *,
    learner_transitions: int | None = None,
) -> StageCohorts:
    """Partition the groups by when a stage first used them.

    A replaced group stays `old`, so retention of it remains measurable.
    """
    stage = active_stage(schedule, update, learner_transitions=learner_transitions)
    earlier = schedule.stages[:stage]
    start = sum(past.length or 0 for past in earlier)
    seen = {g for past in earlier for g, w in enumerate(past.weights) if w > 0}
    return StageCohorts(
        stage=stage,
        stage_start_transitions=start
        if schedule.clock == "learner_transitions"
        else None,
        stage_start_update=1 + start if schedule.clock == "updates" else None,
        old_groups=tuple(sorted(seen)),
        new_groups=tuple(
            g
            for g, w in enumerate(schedule.stages[stage].weights)
            if w > 0 and g not in seen
        ),
    )


def classify_cohort_rows(
    schedule: DeckSchedule,
    update: int | None = None,
    deck_groups: np.ndarray | None = None,
    *,
    learner_transitions: int | None = None,
) -> np.ndarray:
    """Each row's `COHORTS` index from its acting seat's deck group."""
    if deck_groups is None:
        raise TypeError("deck_groups is required")
    old = stage_cohorts(
        schedule, update, learner_transitions=learner_transitions
    ).old_groups
    codes = np.where(np.isin(deck_groups, old), 0, 1)
    return np.where(deck_groups < 0, -1, codes).astype(np.int8)


def _normalized(weights: tuple[float, ...]) -> tuple[float, ...]:
    total = sum(weights)
    return tuple(weight / total for weight in weights)


def active_group_weights(
    schedule: DeckSchedule,
    update: int | None = None,
    *,
    learner_transitions: int | None = None,
) -> tuple[float, ...]:
    """Mix normalized stage targets for the update about to run."""
    index, elapsed = _stage_at(schedule, update, learner_transitions)
    stage = schedule.stages[index]
    target = _normalized(stage.weights)
    blend = stage.blend_transitions or 0
    if stage.blend_updates is not None:
        # Historical blends take their first step on the stage's first update.
        elapsed += 1
        blend = stage.blend_updates
    if index == 0 or elapsed >= blend:
        return target
    previous = _normalized(schedule.stages[index - 1].weights)
    alpha = elapsed / blend
    return tuple(
        (1.0 - alpha) * start + alpha * end
        for start, end in zip(previous, target, strict=True)
    )
