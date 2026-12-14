"""Combat log-odds on the learner's retained offers."""

from unittest.mock import Mock

import numpy as np
import pytest
import torch

from manabot.backends.torch.collection import CollectionSession
from manabot.backends.torch.scene_policy import ScenePolicy
from manabot.env.match import Match, Reward
from manabot.infra.config import RewardConfig
from manabot.recipes.builders import gray_ogre_match
from manabot.training.combat_probe import combat_probe
from manabot.training.rollout.collection import (
    RolloutBatch,
    close_collector,
    collect,
    open_collector,
)


@pytest.fixture(scope="module")
def rollout() -> tuple[RolloutBatch, ScenePolicy]:
    with torch.random.fork_rng(devices=[]):
        torch.manual_seed(1)
        policy = ScenePolicy(16, 2, depth=1)
        collector = open_collector(
            policy.observation_space,
            Match(gray_ogre_match()),
            Reward(RewardConfig()),
            num_envs=2,
            seed=1,
            opponent_mode="self",
            games_per_stream=1,
            numerics=CollectionSession(device="cpu", seed=1),
        )
        try:
            return collect(collector, policy, 1), policy
        finally:
            close_collector(collector)


def test_gaps_follow_declaration_slot_and_weight_partial_chunks(rollout) -> None:
    batch, _ = rollout
    policy = Mock()
    policy.prepare.side_effect = lambda rows, **kwargs: rows

    def score(rows):
        logits = np.array(
            [
                meta[:, 1] * (10 if i == 0 else -2)
                for i, meta in enumerate(rows.action_metadata)
            ]
        )
        return logits, None

    policy.evaluate.side_effect = score
    metrics = combat_probe(policy, batch, limit=3, execution_rows=2)
    assert metrics["combat/attack/decisions"] == 3
    assert metrics["combat/attack/gap"] == pytest.approx(6)
    assert metrics["combat/attack/saturated"] == pytest.approx(2 / 3)
    assert all(len(call.args[0]) <= 2 for call in policy.prepare.call_args_list)


def test_no_combat_skips_forward(rollout) -> None:
    batch, _ = rollout
    policy = Mock()
    opening = batch.observation_selection.select(np.array([0]))
    assert (
        combat_probe(
            policy,
            Mock(observation_selection=opening, action_data=batch.action_data.row(0)),
        )
        == {}
    )
    policy.prepare.assert_not_called()


def test_combat_probe_under_bfloat16_forward_precision(rollout) -> None:
    batch, policy = rollout
    with torch.autocast("cpu", dtype=torch.bfloat16):
        metrics = combat_probe(policy, batch, limit=2)
    assert np.isfinite(metrics["combat/attack/gap"])
