"""Exact library facts stay viewer-scoped through transport and policy input."""

import pytest
import torch

from manabot.policy.rows import PackedInputs
from manabot.semantic.text_observation import capture_text_decision
from manabot.verify.text_observation import keep_opening_hands
import managym
from managym._managym import _policy_input
from managym.possible_worlds import PossibleWorldSpace
from tests.fixtures.input_nodes import (
    columns,
    known_library,
    object_in,
    replace_packed,
    seeded_policy,
)


def _root(owner: int) -> managym.Env:
    env = managym.Env(seed=19)
    deck = {"Hakoda, Selfless Commander": 4, "Plains": 20, "Gray Ogre": 16}
    raw, _ = env.reset(
        [managym.PlayerConfig(f"seat {seat}", deck) for seat in range(2)]
    )
    keep_opening_hands(env, raw)
    env.scenario_force_battlefield(owner, "Hakoda, Selfless Commander", True)
    env.scenario_refresh()
    return env


@pytest.mark.parametrize("owner", [0, 1])
def test_library_facts_encode_for_their_owner_and_remain_private(owner: int) -> None:
    env = _root(owner)
    own = env.observation_for_player(owner)
    other = env.observation_for_player(1 - owner)
    assert set(own.agent.known_library) == {0}
    assert not other.opponent.known_library
    assert known_library(_policy_input(env, viewer=owner), 0) == own.agent.known_library
    assert not known_library(_policy_input(env, viewer=1 - owner), 1)
    assert sum(own.agent.unseen_counts.values()) == own.agent.zone_counts[0] - 1


def test_library_facts_reach_text_and_the_actual_torch_policy() -> None:
    env = _root(0)
    assert env.current_agent_index() == 0
    assert "Known library position 1 from top:" in capture_text_decision(env).text
    graph = _policy_input(env)
    (top,) = [
        i
        for i, node in enumerate(graph.nodes)
        if object_in(node, "card") and columns(graph, i)["rank"] == 1
    ]
    packed = PackedInputs.from_inputs([graph])
    fields = list(columns(graph, top))
    start = packed.nodes[top]["value_start"]

    # Keep the same printing, changing only its known location.
    values = packed.values.copy()
    values[start + fields.index("rank")] = 0
    unranked = replace_packed(packed, values=values)
    values[start + fields.index("zone")] = int(managym.ZoneEnum.HAND) + 1
    hand = replace_packed(packed, values=values)
    policy = seeded_policy()
    prepared = policy.prepare_many([batch.row(0) for batch in (packed, unranked, hand)])
    (logits, value), *controls = policy.forward_many(prepared)
    for other_logits, other_value in controls:
        assert not (
            torch.equal(logits, other_logits) and torch.equal(value, other_value)
        )
    (logits.sum() + value.sum()).backward()
    gradient = policy.words.weight.grad
    assert gradient is not None and gradient.abs().sum() > 0


@pytest.mark.parametrize("owner", [0, 1])
def test_visible_library_top_keeps_its_exact_object_in_sampled_worlds(
    owner: int,
) -> None:
    env = _root(owner)
    before = env.observation_for_player(owner)
    visible = [
        (card.id, card.registry_key)
        for card in before.agent_cards
        if card.zone == managym.ZoneEnum.LIBRARY
    ]
    assert len(visible) == 1
    for seed in range(8):
        branch = env.clone_env()
        branch.determinize(seed, owner)
        after = branch.observation_for_player(owner)
        assert [
            (card.id, card.registry_key)
            for card in after.agent_cards
            if card.zone == managym.ZoneEnum.LIBRARY
        ] == visible
    space = PossibleWorldSpace.from_engine(env, viewer=owner)
    branch = space.materialize(
        0, seed=3, refresh_opponent_commitment=owner != env.current_agent_index()
    )
    after = branch.observation_for_player(owner)
    assert [
        (card.id, card.registry_key)
        for card in after.agent_cards
        if card.zone == managym.ZoneEnum.LIBRARY
    ] == visible
