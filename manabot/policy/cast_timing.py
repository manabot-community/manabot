"""Classify priority decisions with a spell cast and a pass available."""

from collections.abc import Iterable, Iterator
from dataclasses import dataclass
from functools import cache
from typing import Literal

import numpy as np

from manabot.policy.input import input_columns
from manabot.policy.rows import PolicyRows
from managym.enums import ActionEnum, PhaseEnum as Phase

CastTimingBucket = Literal["main1", "main2", "opponent_turn"]
CAST_TIMING_BUCKETS: tuple[CastTimingBucket, ...] = ("main1", "main2", "opponent_turn")


@cache
def _timing_layout(
    card_frames: bool,
) -> tuple[tuple[int, int], int, int, int]:
    """Resolve Player(is_viewer, active) and Turn(phase) columns from the native schema."""
    player_kind: tuple[int, int] | None = None
    viewer_col = active_col = phase_col = -1
    for kind, fields in input_columns(card_frames):
        names = [name for name, *_ in fields]
        if "is_viewer" in names and "active" in names:
            player_kind = kind
            viewer_col = names.index("is_viewer")
            active_col = names.index("active")
        if "phase" in names:
            phase_col = names.index("phase")
    if player_kind is None or phase_col < 0:
        raise ValueError("Policy input is missing player or turn timing columns")
    return player_kind, viewer_col, active_col, phase_col


def cast_timing(
    is_active: bool, phase: Phase | None, offers_cast: bool, offers_pass: bool
) -> CastTimingBucket | None:
    """Return the timing bucket for a choice between casting and passing."""
    if offers_cast and offers_pass:
        if not is_active:
            return "opponent_turn"
        if phase == Phase.PRECOMBAT_MAIN:
            return "main1"
        if phase == Phase.POSTCOMBAT_MAIN:
            return "main2"
    return None


@dataclass(frozen=True)
class CastOpportunity:
    row: int
    bucket: CastTimingBucket
    # Views over the native legal prefix, indexed by action slot.
    casts: np.ndarray
    passes: np.ndarray


def cast_opportunities(
    observations: PolicyRows, indexes: Iterable[int] | None = None
) -> Iterator[CastOpportunity]:
    """Yield choices between casting and passing in the requested row order."""
    if indexes is None:
        indexes = range(len(observations))
    for index in indexes:
        row = observations.inputs[index]
        kinds = row.action_metadata[:, 0]
        casts = kinds == ActionEnum.PRIORITY_CAST_SPELL
        passes = kinds == ActionEnum.PRIORITY_PASS_PRIORITY
        if not (casts.any() and passes.any()):
            continue
        (player_code, player_value), viewer_col, active_col, phase_col = _timing_layout(
            row.card_frames
        )
        nodes = row.nodes
        values = row.batch.values
        turn_node = nodes[row.turn]
        phase_code = int(values[int(turn_node["value_start"]) + phase_col])
        phase = Phase(phase_code - 1) if phase_code > 0 else None
        is_active: bool | None = None
        player_indices = np.flatnonzero(
            (nodes["kind"] == player_code) & (nodes["value"] == player_value)
        )
        for node_index in player_indices:
            start = int(nodes[node_index]["value_start"])
            if values[start + viewer_col] != 0:
                is_active = bool(values[start + active_col])
                break
        if is_active is None:
            raise ValueError("Policy input is missing its viewer player node")
        bucket = cast_timing(is_active, phase, True, True)
        if bucket is not None:
            yield CastOpportunity(index, bucket, casts, passes)


def sampled_pass_timing(
    observations: PolicyRows, action_types: np.ndarray
) -> np.ndarray:
    """Timing bucket for each sampled pass with a cast available, in flat row order."""
    # Native priority puts every cast before pass, even with a truncated prefix.
    passes = np.flatnonzero(action_types == ActionEnum.PRIORITY_PASS_PRIORITY)
    buckets = np.full(action_types.size, None, dtype=object)
    for choice in cast_opportunities(observations, passes):
        buckets[choice.row] = choice.bucket
    return buckets
