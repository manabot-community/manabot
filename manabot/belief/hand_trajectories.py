"""Viewer-safe native rows and supervised hand targets from closed-game journals."""

from dataclasses import dataclass

import numpy as np

from manabot.belief.deck_gameplay import InvalidClosedGame, replay_closed_game
from manabot.belief.hand_prediction import (
    HandConditions,
    hand_conditions,
)
from manabot.policy.rows import PolicyRows, PolicySpace
import managym
from managym.enums import ZoneEnum
from managym.recording import GameInputs


@dataclass(frozen=True, slots=True)
class HandTrajectoryRoot:
    decision_index: int
    turn: int
    observation: PolicyRows
    conditions: HandConditions
    target: np.ndarray  # Unknown copies only, on the root card axis


@dataclass(frozen=True, slots=True)
class HandTrajectory:
    game_key: str
    roots: tuple[HandTrajectoryRoot, ...]
    capacity_overflows: int


def extract_hand_trajectory(
    game: GameInputs,
    space: PolicySpace,
    *,
    game_key: str,
    rng: np.random.Generator,
    roots_per_seat: int = 8,
    skip_trivial: bool = True,
) -> HandTrajectory | None:
    """Sample roots across a complete game and retain viewer rows before labels."""
    if roots_per_seat < 1:
        raise ValueError("roots_per_seat must be positive")
    candidates: tuple[list[HandTrajectoryRoot], list[HandTrajectoryRoot]] = ([], [])
    stride = max(1, len(game.actions) // (4 * roots_per_seat))
    offsets = rng.integers(stride, size=2)
    seen = [0, 0]
    capacity_overflows = 0
    try:
        for index, env, obs, _ in replay_closed_game(game, skip_trivial=skip_trivial):
            opponent = obs.opponent
            if opponent.zone_counts[int(ZoneEnum.HAND)] <= sum(
                opponent.known_hand.values()
            ):
                continue
            viewer = 0 if obs.agent.player_index == 0 else 1
            pick = seen[viewer] % stride == offsets[viewer]
            seen[viewer] += 1
            if not pick:
                continue
            try:
                observation = space.encode(env)
            except managym.ObservationCapacity:
                capacity_overflows += 1
                continue
            except managym.AgentError:
                # A decision that cannot be projected has no training input.
                continue
            label = game.players[1 - viewer]
            try:
                branch = env.hypothesize_decklist(
                    env.known_decklist(viewer),
                    managym.Deck(label.decklist, label.sideboard),
                    int(rng.integers(2**63)),
                )
            except (managym.InfeasibleHypothesis, managym.SamplingExhausted):
                continue
            conditions = hand_conditions(
                label.decklist, branch.hidden_hand_constraints_json(viewer)
            )
            if conditions is None or conditions.hidden_size == 0:
                continue
            snapshot = env.hand_snapshot(1 - viewer)
            target = conditions.target(dict(snapshot.cards))
            candidates[viewer].append(
                HandTrajectoryRoot(
                    index, int(obs.turn.turn_number), observation, conditions, target
                )
            )
    except InvalidClosedGame:
        return None

    roots = []
    for seat in candidates:
        keep = rng.permutation(len(seat))[:roots_per_seat]
        roots.extend(seat[index] for index in sorted(keep))
    return HandTrajectory(game_key, tuple(roots), capacity_overflows)
