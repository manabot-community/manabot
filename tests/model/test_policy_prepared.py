"""A prepared copy belongs to its exact source until cast. Codie copies the prepare spell."""

from dataclasses import replace

import pytest
import torch

from manabot.semantic.learning import TOKEN_KINDS
from manabot.verify.modal_spells import choices, choose, pay
from manabot.verify.text_observation import priority_root
import managym
from managym._managym import _policy_input as observe, _PolicyInput
from tests.fixtures.input_nodes import (
    about,
    answer,
    ask_text,
    columns,
    focused_target,
    literal_parts,
    object_in,
    offer_edges,
    read_priority,
    relation,
    resolve,
    seeded_policy,
    word,
)


def spells(graph: _PolicyInput) -> list[int]:
    return [i for i, node in enumerate(graph.nodes) if object_in(node, "spell")]


CAST_FROM_EXILE = [word("field", "cast_from"), word("variant", "ZoneType::Exile")]


def test_soul_tether_links_its_preparer_then_resolves_twice() -> None:
    creatures = ("Konstrari Improviser", "Heartwood Crafter")
    env = priority_root(
        (*creatures, "Counterspell"),
        ("Codie, Ravenous Codex", "Forest") + ("Mountain",) * 6 + ("Island",) * 2,
    )
    choose(env, f"({creatures[0]})")
    resolve(env)
    choose(env, f"({creatures[1]})")
    resolve(env)

    graph = observe(env)
    labels = choices(env)
    offers = [
        o
        for o in offer_edges(graph)
        if literal_parts(o)[0].word == word("field", "prepared")
    ]
    links = {a.source: a.target for a in graph.edges if relation(a, "Source")}
    assert len(offers) == len(links) == len(set(links.values())) == 2
    for offer in offers:
        exile = focused_target(offer)
        source = links[exile]
        assert columns(graph, exile)["zone"] == int(managym.ZoneEnum.EXILE) + 1
        assert object_in(graph.nodes[source], "permanent")
        assert graph.nodes[source].definition == graph.nodes[exile].definition
        assert graph.nodes[exile].programs == [literal_parts(offer)[0].text]
    cast, kept = (
        next(o for o in offers if f"from {creature}" in labels[o.offered])
        for creature in creatures
    )
    body = literal_parts(cast)[0].text
    assert body == literal_parts(kept)[0].text
    kept_printing = graph.nodes[focused_target(kept)].definition
    env.step(cast.offered)
    resolve(env)  # Pay for the cast, then resolve Codie's trigger.
    for _ in range(2):
        graph = observe(env)
        copy, original = spells(graph)
        assert about(graph) == copy
        (link,) = [a for a in graph.edges if relation(a, "Source")]
        assert graph.nodes[link.target].definition == kept_printing
        assert [columns(graph, i)["stack_depth"] for i in (copy, original)] == [1, 2]
        assert all(columns(graph, i)["from_prepared"] for i in (copy, original))
        assert all(columns(graph, i)["is_copy"] for i in (copy, original))
        assert graph.nodes[copy].programs == [body]
        assert graph.nodes[original].programs == [body, CAST_FROM_EXILE]
        choose(env, "Pass priority")
    graph = observe(env)
    (original,) = spells(graph)
    assert about(graph) == original and columns(graph, original)["from_prepared"]
    resolve(env)
    viewer = env.current_agent_index()
    assert viewer is not None
    permanents = env.observation_for_player(viewer).agent_permanents
    tokens = [p for p in permanents if p.characteristics.name == "Heartwood Token"]
    assert len(tokens) == 2
    assert [value for kind, value in body if kind == TOKEN_KINDS["definition_ref"]] == [
        tokens[0].registry_key
    ]


def test_announced_prepared_spell_asks_for_its_own_target() -> None:
    env = priority_root(("Hallway Heckler",), ("Mountain",) * 7)
    choose(env, "(Hallway Heckler)")
    resolve(env)
    before = observe(env)
    cast = choose(env, "(Vicious Verse)")
    body = literal_parts(offer_edges(before)[cast])[0].text
    choosing = observe(env)
    assert choosing.nodes[about(choosing)].programs == [body, CAST_FROM_EXILE]
    assert columns(choosing, about(choosing))["from_prepared"]
    assert ask_text(choosing) == body
    target = choose(env, "Target Opponent")
    pay(env)
    stacked = observe(env)
    (edge,) = [
        e for e in stacked.edges if answer(e, "target") and e.source != stacked.turn
    ]
    assert (
        edge.source == about(stacked)
        and stacked.nodes[edge.source].programs[0][
            slice(edge.span.start, edge.span.end)
        ]
        == body
    )
    assert edge.target == focused_target(offer_edges(choosing)[target])
    resolve(env)
    assert columns(observe(env), 1)["life"] == 19


@pytest.fixture(scope="module")
def copy_pair() -> tuple[_PolicyInput, _PolicyInput]:
    # Leave one of each inset in exile in both branches. Their programs are
    # then packed identically even when we blank the stack copy's text gather.
    creatures = ("Konstrari Improviser", "Fatehold Chronologist") * 2
    env = priority_root(
        creatures + ("Counterspell",) * 3 + ("Opt",),
        ("Codie, Ravenous Codex",) + ("Island",) * 19 + ("Mountain",) * 7,
        opponent=("Island", "Island"),
    )
    actor = env.current_agent_index()
    assert actor is not None
    env.scenario_clear_hand(1 - actor)
    env.scenario_force_card_in_hand(1 - actor, "Counterspell")
    env.scenario_refresh()
    for creature in creatures:
        choose(env, f"({creature})")
        resolve(env)
    pair = []
    for order in [("Peer Review", "Soul Tether"), ("Soul Tether", "Peer Review")]:
        branch = env.clone_env()
        for spell in order:
            choose(branch, f"({spell})")
            pay(branch)
            # Remove the original before Codie resolves. The copy still owns
            # the departed spell's program. Counter only the first copy.
            choose(branch, "(Counterspell)")
            choose(branch, f"({spell})")
            resolve(branch)
            resolve(branch)
            if spell == order[0]:
                choose(branch, "(Counterspell)")
                choose(branch, f"({spell})")
                resolve(branch)
        choose(branch, "(Opt)")
        pay(branch)
        choose(branch, "Pass priority")
        assert [s.split()[0] for s in choices(branch)] == ["Cast", "Pass"]
        assert "(Counterspell)" in choices(branch)[0]
        graph = observe(branch)
        top, copy = spells(graph)
        assert about(graph) == top and columns(graph, top)["is_copy"] == 0
        assert columns(graph, copy)["is_copy"]
        assert columns(graph, copy)["from_prepared"]
        viewer = branch.current_agent_index()
        assert viewer is not None
        _, restored_copy = branch.observation_for_player(viewer).stack_objects
        assert restored_copy.from_prepared and restored_copy.mana_spent == 0
        pair.append(graph)
    left, right = pair
    _, occurrence = spells(left)
    for i, (a, b) in enumerate(zip(left.nodes, right.nodes, strict=True)):
        assert (a.kind, a.values) == (b.kind, b.values)
        if i == occurrence:
            assert a.programs != b.programs
        else:
            assert (a.definition, a.programs) == (b.definition, b.programs)
    return left, right


def test_lower_copy_program_reaches_counter_or_pass(
    copy_pair: tuple[_PolicyInput, _PolicyInput],
) -> None:
    policy = seeded_policy()
    readings = []
    for graph in copy_pair:
        _, copy = spells(graph)
        position = policy.prepare(graph)
        # Both copies retain their creature's catalog join. Isolate the
        # lower spell's effect text at an otherwise identical priority choice.
        card_rows = position.node_card.clone()
        card_rows[copy] = 0
        isolated = replace(position, node_card=card_rows)
        blank = isolated.node_text.clone()
        blank[isolated.text_node == copy] = 0
        readings.append(
            (
                read_priority(policy, position, copy),
                read_priority(policy, isolated, copy),
                read_priority(policy, replace(isolated, node_text=blank), copy),
            )
        )
    left, right = readings
    torch.testing.assert_close(left[2], right[2], atol=0, rtol=0)
    for lhs, rhs in zip(left[:2], right[:2], strict=True):
        for a, b in zip(lhs, rhs, strict=True):
            assert (a - b).abs().max() > 1e-7
