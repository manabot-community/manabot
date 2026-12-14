"""Reusable settings for current self-play recipes. No builder executes training."""

from typing import Literal

from manabot.env.decision_settings import DecisionSettings
from manabot.infra.config import MatchConfig, validate_training_head_width
from manabot.infra.run_settings import RunSettings
from manabot.policy.config import PolicyConfig
from manabot.training.decks import UniformDecks
from manabot.training.learning import (
    DampedPolicyLearning,
    LearnerDecisionSchedule,
    Learning,
)
from manabot.training.loops.self_play import SelfPlay
from manabot.training.state.game_errors import GameErrorPolicy
import managym

# Semantic pack of the selected Allies/Lessons matchup that current recipes train on.
PACK = "ur-lessons-vs-gw-allies"

# Length of the reference curve for the damped rule.
REFERENCE_UPDATES = 10_000

# Sampled self-play estimates decisions from the complete-games quota floor.
SAMPLED_STREAMS = 256
SAMPLED_TRANSITIONS = 64


def move_learning(
    schedule: LearnerDecisionSchedule | None = None,
) -> DampedPolicyLearning:
    """Ataraxos move learning; a schedule pins its curves to a reference horizon."""
    return DampedPolicyLearning(gradient="damped_policy", decision_schedule=schedule)


def fitted_horizon(wall_seconds: float, seconds_per_update: float) -> int:
    """Updates a wall-bounded run is expected to reach, capped at the reference.

    `seconds_per_update` is a measured (calibration) cost; no slowdown allowance
    is applied, because the end of the damped curve is flat and a run reaching
    only part of its horizon still ends at a low rate.
    """
    if wall_seconds <= 0 or seconds_per_update <= 0:
        raise ValueError("wall and per-update seconds must be positive")
    return max(1, min(REFERENCE_UPDATES, int(wall_seconds // seconds_per_update)))


class SelfPlayRecipe(RunSettings):
    """Validate the execution device before Etude opens the named run."""

    device: Literal["cpu", "mps", "cuda"] = "cpu"


# ---------------------------------------------------------------------------
# Matches
# ---------------------------------------------------------------------------


def gray_ogre_match() -> MatchConfig:
    """The small Gray Ogre against Llanowar Elves matchup for belief and local search."""
    return MatchConfig(
        hero_deck={"Mountain": 8, "Gray Ogre": 8},
        villain_deck={"Forest": 8, "Llanowar Elves": 8},
    )


def sampled_self_play(
    *,
    policy: PolicyConfig,
    decisions: DecisionSettings,
    wall_seconds: float,
    seconds_per_update: float,
    deck_source: UniformDecks | None = None,
    match: MatchConfig | None = None,
    elemental_uniform: bool = False,
    workers: int = 4,
) -> SelfPlay:
    """Damped self-play over a sampled roster with a fixed, fitted rate horizon.

    The launch owns the time allowance and update target. These settings retain
    the horizon calculated before launch, including on a target-only continuation.
    """
    validate_training_head_width(policy.width, policy.heads)
    updates = fitted_horizon(wall_seconds, seconds_per_update)
    return SelfPlay(
        deck_source=deck_source,
        match=match,
        decisions=decisions,
        policy=policy,
        streams=SAMPLED_STREAMS,
        transitions=SAMPLED_TRANSITIONS,
        matchup_curriculum="elemental-uniform" if elemental_uniform else "fixed",
        learning=move_learning(
            LearnerDecisionSchedule(
                transitions=updates * SAMPLED_STREAMS * SAMPLED_TRANSITIONS,
                reference_steps=REFERENCE_UPDATES,
            )
        ),
        game_errors=GameErrorPolicy(threshold=0.25, recover_capacity=True),
        device="cuda",
        workers=workers,
    )


# ---------------------------------------------------------------------------
# Self-play loop settings


def elemental_self_play() -> SelfPlay:
    """The current Elemental settings: damped-policy self-play over the ten decks.

    Both seats learn, each game draws its pair uniformly from the authored
    Elemental roster, and an engine failure ends one game within a 10% rolling
    limit.
    Milestones fall every 50 updates. CPU unless the caller changes `device`.
    """
    pack = "elemental-world-v2"
    first, second = managym.authored_deck_keys(pack)[:2]
    return SelfPlay(
        match=MatchConfig.authored(pack, first, second).model_copy(
            update={"content_pack": pack}
        ),
        decisions=DecisionSettings(max_actions=64),
        policy=PolicyConfig(64, 4, 2),
        learning=move_learning(),
        behavior="current-self",
        streams=256,
        transitions=64,
        learning_seats="both",
        matchup_curriculum="elemental-uniform",
        game_errors=GameErrorPolicy(
            threshold=0.1, window=100, warmup=100, max_game_actions=40000
        ),
        checkpoint_every=50,
    )


def gray_ogre_self_play(*, horizon: int) -> SelfPlay:
    """A tiny PPO self-play policy on the Gray Ogre matchup, for belief pilots."""
    return SelfPlay(
        match=gray_ogre_match(),
        policy=PolicyConfig(16, 2, 1),
        learning=Learning(horizon=horizon, epochs=1, minibatches=1),
        streams=2,
        transitions=16,
    )
