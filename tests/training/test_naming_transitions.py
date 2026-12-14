"""Ordinary rollout and learning through naming group and name decisions.

Naming adds ordinary decisions: each group choice and the final name choice is
one learner transition with the standard policy, value, discount and credit.
This is a bounded wiring check on real games, not a learning-quality claim.
"""

import numpy as np
import torch

from manabot.backends.torch.collection import (
    CollectionSession as TorchCollectionSession,
)
from manabot.backends.torch.learner import Learner
from manabot.backends.torch.policy import Policy
import manabot.backends.torch.rollout as torch_rollout
from manabot.env.match import Match, Reward
from manabot.infra.config import (
    MatchConfig,
    RewardConfig,
)
from manabot.policy.rows import PolicySpace
from manabot.semantic.learning import TOKEN_KINDS
from manabot.training.learning import Learning
from manabot.training.rollout.collection import (
    RolloutBatch,
    close_collector,
    collect,
    open_collector,
)
from manabot.training.updates.ppo import update_iteration
import managym
from managym.enums import ActionEnum
from tests.fixtures.scene_nodes import word

SOZIN = {"Swamp": 17, "The Rise of Sozin": 23}


def _name_words(batch: RolloutBatch) -> tuple[set[int], set[int]]:
    """Chosen group bounds and individual card names, in the public vocabulary."""
    bounds, names = set(), set()
    for row, action in zip(
        batch.observation_selection.inputs, batch.actions.flat, strict=True
    ):
        if row.action_metadata[action, 0] != ActionEnum.CHOOSE_MODE:
            continue
        (edge,) = row.edges[row.edges["offered"] == action]
        literal = edge["literal"]
        if literal < 0:
            continue
        start, end = row.batch.program_offsets[literal : literal + 2]
        tokens = row.batch.tokens[start:end]
        if len(tokens) == 4 and tuple(tokens[1]) == word("field", "group"):
            bounds.update(int(token) for token in tokens[2:, 1])
        elif len(tokens) == 1 and tokens[0, 0] == TOKEN_KINDS["text"]:
            names.add(int(tokens[0, 1]))
        else:
            continue
        assert row.action_count <= managym.NAME_BRANCHING
    return bounds, names


def test_rollout_and_ppo_update_cover_group_and_name_transitions() -> None:
    torch.manual_seed(243)
    space = PolicySpace()
    collector = open_collector(
        space,
        Match(
            MatchConfig(
                hero="hero", villain="villain", hero_deck=SOZIN, villain_deck=SOZIN
            )
        ),
        Reward(RewardConfig()),
        num_envs=4,
        seed=243,
        opponent_mode="self",
        learning_seats="both",
        numerics=TorchCollectionSession(device="cpu", seed=243, precision="float32"),
    )
    agent = Policy(16, 2, depth=1, space=space)
    try:
        batch = collect(collector, agent, num_steps=64)
    finally:
        close_collector(collector)
    groups, names = _name_words(batch)
    assert groups and names, "self-play reached no naming decision"
    # Every naming transition retains complete behavior evidence.
    batch.check_behavior(torch_rollout)

    learner = Learner(agent, "cpu", minibatch_rows=batch.actions.size, execution_rows=8)
    words = agent.vocabulary.catalog.words
    indexes = [
        [words[TOKEN_KINDS["text"], token] for token in tokens]
        for tokens in (groups, names)
    ]
    before = agent.words.weight.detach().clone()
    update_iteration(
        learner,
        batch,
        Learning(retained_fraction=1, epochs=1, minibatches=1, collection_kl=0),
        0,
        np.random.default_rng(0),
    )
    # The ordinary learner updates public name identities through both kinds
    # of transition; no separate route or joint-path objective exists.
    for rows in indexes:
        assert not torch.equal(agent.words.weight[rows], before[rows])
