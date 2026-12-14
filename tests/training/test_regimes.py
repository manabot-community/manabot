"""Training contracts, credit boundaries, and experiment controls."""

from pathlib import Path

import numpy as np
import pytest
import torch

from manabot.backends.torch.rl import selected_rows
from manabot.policy.prepare import reference_distribution
from manabot.policy.rows import PolicySpace
from manabot.training.learning import DampedPolicyLearning
from manabot.verify.text_observation import priority_root

ROOT = Path(__file__).resolve().parents[2]


def test_selected_rows_can_be_empty() -> None:
    assert selected_rows(torch.zeros(4), 0.25, 0.01).numel() == 0


@pytest.mark.parametrize("kind", ["uniform", "action_type_uniform"])
def test_reference_mass_on_native_offers_in_selected_order(kind: str) -> None:
    space = PolicySpace()
    games = [
        priority_root(hand, ("Mountain",))
        for hand in (("Mountain", "Mountain", "Lightning Bolt"), ("Mountain",))
    ]
    raw = [game.observation_for_player(game.current_agent_index()) for game in games]
    batch = space.concatenate([space.encode(game) for game in games])
    expected = np.zeros((len(raw), batch.action_capacity), np.float32)
    for row, obs in enumerate(raw):
        types = [int(offer.action_type) for offer in obs.action_space.actions]
        for slot, tag in enumerate(types):
            expected[row, slot] = 1 / (
                len(types) if kind == "uniform" else len(set(types)) * types.count(tag)
            )
    np.testing.assert_allclose(reference_distribution(batch, kind), expected)
    selected = batch.select(np.array([1, 0, 1]))
    np.testing.assert_allclose(
        reference_distribution(selected, kind), expected[[1, 0, 1]]
    )


def test_legacy_learning_discriminator_is_rejected() -> None:
    with pytest.raises(ValueError):
        DampedPolicyLearning.model_validate({"gradient": "ataraxos_move"})
    rule = DampedPolicyLearning(gradient="damped_policy")
    assert rule.model_dump()["gradient"] == "damped_policy"
