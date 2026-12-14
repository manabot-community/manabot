"""Attack and decline must remain learnable through the live decision graph."""

import numpy as np
import pytest
import torch

from manabot.backends.torch.arrays import on_device
from manabot.backends.torch.runtime import scoped
from manabot.backends.torch.scene_policy import ScenePolicy
from manabot.policy.prepare import reference_distribution
from manabot.policy.rows import PolicyRows, PolicySpace
from manabot.verify.choice_corpus import action_inputs, reverse_offers
from manabot.verify.scene_modes import choices, choose
from manabot.verify.text_observation import priority_root
from managym.enums import ActionEnum
from tests.fixtures.scene_nodes import replace_packed


@pytest.fixture
def attack_rows() -> PolicyRows:
    env = priority_root((), ("Gray Ogre",), opponent=("Hill Giant",))
    while "Pass priority" in choices(env):
        choose(env, "Pass priority")
    rows = PolicySpace().encode(env)
    np.testing.assert_array_equal(
        rows.action_metadata[0],
        [[ActionEnum.DECLARE_ATTACKER, 1], [ActionEnum.DECLARE_ATTACKER, 0]],
    )
    attack, decline = action_inputs(rows.inputs[0])
    assert attack.source == decline.source == decline.target
    assert attack.target != decline.target
    return rows


@pytest.mark.parametrize("preferred", [0, 1])
def test_native_attack_choice_can_learn_either_preference(
    attack_rows: PolicyRows,
    preferred: int,
) -> None:
    with scoped(1, "float32", "cpu"), torch.random.fork_rng(devices=[]):
        torch.manual_seed(0)
        agent = ScenePolicy(16, 2, depth=1)
        # Copy the entire answer (target and literal) while keeping distinct
        # declaration metadata. Only the graph can distinguish the logits.
        packed = attack_rows.inputs[0].batch
        edges = packed.edges.copy()
        (decline,) = np.flatnonzero(edges["offered"] == 1)
        (attack,) = np.flatnonzero(edges["offered"] == 0)
        edges[decline] = edges[attack]
        edges["offered"][decline] = 1
        tied = replace_packed(packed, edges=edges)
        erased = PolicyRows((tied.row(0),), attack_rows.action_capacity)
        scores, _ = agent.evaluate(agent.prepare(erased))
        np.testing.assert_allclose(scores[0, 0], scores[0, 1], atol=1e-7)

        inputs = on_device(agent.prepare(attack_rows), "cpu")
        optimizer = torch.optim.Adam(agent.parameters(), lr=0.003)
        for _ in range(40):
            logits, _ = agent.forward_distribution(inputs)
            loss = -logits[0, :2].log_softmax(-1)[preferred]
            optimizer.zero_grad()
            loss.backward()
            optimizer.step()
        with torch.no_grad():
            logits, _ = agent.forward_distribution(inputs)
            assert float(logits[0, :2].softmax(-1)[preferred]) > 0.95
            swapped, _ = agent.forward_distribution(
                on_device(agent.prepare(reverse_offers(attack_rows)), "cpu")
            )
            torch.testing.assert_close(swapped[:, :2], logits[:, [1, 0]])
        for kind in ("uniform", "action_type_uniform"):
            prior = reference_distribution(attack_rows, kind)
            np.testing.assert_allclose(prior[0, :2], [0.5, 0.5])
            assert not prior[0, 2:].any()
