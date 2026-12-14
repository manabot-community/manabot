"""Play fixed native starts under one frozen policy without recording replays.

Visitors read one wave of acting-viewer rows before the vector steps. Snapshot
branches can follow the same sampling path with a forced root action.
"""

from collections.abc import Callable, Sequence
from dataclasses import dataclass
from typing import Literal

import numpy as np

from manabot.eval.agents import checked_logits, sample_action
from manabot.policy.prepare import Prepared
from manabot.policy.rows import PolicyRows, PolicySpace, step_buffers
import managym

type Failure = Literal["capacity", "truncated", "step_limit", "game_error"]
type Prepare = Callable[[PolicyRows], Prepared[np.ndarray]]
type Sample = Callable[[np.ndarray, np.ndarray, int], int]
type Evaluate = Callable[[Prepared[np.ndarray]], tuple[np.ndarray, np.ndarray | None]]


@dataclass(frozen=True)
class GameOutcome:
    winner: int | None = None
    failure: Failure | None = None


@dataclass(frozen=True)
class DecisionWave:
    slots: np.ndarray
    actors: np.ndarray
    rows: PolicyRows
    legal: np.ndarray
    logits: np.ndarray
    actions: np.ndarray
    values: np.ndarray | None


type Visit = Callable[[managym.VectorEnv, DecisionWave], None]


@dataclass(frozen=True)
class PolicyGame:
    setup: managym.GameSetup
    seed: int


def play_policy_games(
    space: PolicySpace,
    games: Sequence[PolicyGame],
    seeds: Sequence[int],
    prepare: Prepare,
    forward: Evaluate,
    visit: Visit,
    *,
    max_steps: int,
    sample: Sample = sample_action,
    branches: Sequence[managym.SlotLoad] = (),
    censor_game_errors: bool = False,
) -> list[GameOutcome]:
    """Return outcomes in slot order after visiting every playable decision wave."""
    n = len(games)
    buffers = step_buffers(n)
    vector = managym.VectorEnv(n)
    vector.set_step_outcomes(buffers)
    outcomes: dict[int, GameOutcome] = {}

    vector.reset_each_into_buffers(
        [game.setup for game in games], seeds=[game.seed for game in games]
    )
    if branches:
        vector.load_slots_into_buffers(branches)
    infos = vector.get_last_info()
    for slot in np.flatnonzero(buffers["terminated"]):
        outcomes[slot] = GameOutcome(winner=infos[slot].get("winner_index"))

    rngs = [np.random.default_rng(seed) for seed in seeds]
    for _ in range(max_steps):
        if len(outcomes) == n:
            break
        live = np.ones(n, dtype=bool)
        live[list(outcomes)] = False
        overflow = space.settings.action_overflow
        try:
            rows, read_failures = space.read_slots(vector, live.tolist(), overflow)
        except managym.ObservationCapacity:
            # Offer overflow aborts the whole read before per-slot projection.
            # Identify oversized lanes only on failure and retry the others once.
            summaries = vector.current_action_summaries()
            for slot in np.flatnonzero(live):
                if summaries[slot][0] > space.settings.max_actions:
                    outcomes[slot] = GameOutcome(failure="capacity")
                    live[slot] = False
            if not live.any():
                break
            rows, read_failures = space.read_slots(vector, live.tolist(), overflow)
        if read_failures:
            if not censor_game_errors:
                first_slot, first = next(iter(read_failures.items()))
                raise RuntimeError(
                    f"Policy input read failed in slot {first_slot} ({first.site}): "
                    f"{first.message}"
                )
            for failed_slot in read_failures:
                outcomes[failed_slot] = GameOutcome(failure="game_error")
                live[failed_slot] = False
        slots = np.flatnonzero(live)
        if not len(slots):
            break
        actors = np.asarray(vector.current_agent_indices())[slots]
        prepared = prepare(rows)
        legal = prepared.legal
        raw, values = forward(prepared)
        logits = checked_logits(raw, prepared)
        if values is not None and (
            values.shape != (len(slots),) or not np.isfinite(values).all()
        ):
            raise ValueError("critic must return one finite signed value per row")
        del prepared
        actions = np.asarray(
            [
                sample(
                    logits[row], legal[row], int(rngs[slot].bit_generator.random_raw())
                )
                for row, slot in enumerate(slots)
            ],
            dtype=np.intp,
        )
        visit(vector, DecisionWave(slots, actors, rows, legal, logits, actions, values))

        commands = np.zeros(n, np.intp)
        commands[slots] = actions
        vector.step_isolated_into_buffers(
            commands.tolist(), live.tolist(), recover_capacity=True
        )
        infos = vector.get_last_info()
        for slot in slots:
            info = infos[slot]
            if info.get("game_error_class") == "ObservationCapacity":
                outcomes[slot] = GameOutcome(failure="capacity")
            elif info.get("game_error"):
                if censor_game_errors:
                    outcomes[slot] = GameOutcome(failure="game_error")
                else:
                    raise RuntimeError(
                        f"native game failed in slot {slot}: {info['game_error']}"
                    )
            elif buffers["truncated"][slot]:
                outcomes[slot] = GameOutcome(failure="truncated")
            elif buffers["terminated"][slot]:
                outcomes[slot] = GameOutcome(winner=info.get("winner_index"))

    return [outcomes.get(slot, GameOutcome(failure="step_limit")) for slot in range(n)]
