"""Choice audits resolve native aliases without labelling choices by storage id."""

import json
from pathlib import Path
import time

import numpy as np
import pytest

from manabot.policy.rows import PackedInputs, PolicyRows, PolicySpace
from manabot.semantic.text_observation import capture_text_decision, submit_response
from manabot.verify.choice_corpus import (
    _audit,
    _signatures,
    action_inputs,
    choice_setup,
    collect_choices,
    input_collisions,
    reverse_nodes,
    reverse_offers,
)
from manabot.verify.text_observation import priority_root
import managym
from managym.enums import ActionEnum


def choose(env: managym.Env, *choices: str) -> managym.Observation:
    for choice in choices:
        decision = capture_text_decision(env)
        action = next(
            action for action in decision.actions if action.description == choice
        )
        submit_response(env, decision, action.reference)
    actor = env.current_agent_index()
    assert actor is not None
    return env.observation_for_player(actor)


def test_payment_source_names_the_battlefield_object() -> None:
    env = priority_root((), ("Island", "Island", "Island", "Flexible Waterbender"))
    raw = choose(env, "Activate ability of P4 (Flexible Waterbender); ability 1")
    signatures = _signatures(raw)
    index, action = next(
        (index, action)
        for index, action in enumerate(raw.action_space.actions)
        if int(action.action_type) == ActionEnum.PAY_COST
    )
    permanent = next(
        item for item in raw.agent_permanents if item.object_id == action.focus[0]
    )
    assert permanent.id != permanent.object_id
    descriptor = json.loads(signatures[index])[-1][0]
    assert descriptor[:3] == ["permanent", "self", permanent.registry_key]
    inputs = action_inputs(PolicySpace().encode(env).inputs[0])
    assert inputs[index].source.definition == permanent.registry_key
    assert inputs[index].source == inputs[index].target
    assert inputs[1 - index].target.definition == permanent.registry_key
    assert inputs[1 - index].target != inputs[index].target


def test_stack_aliases_share_a_signature_and_reach_collision_inputs() -> None:
    env = priority_root(
        ("Waterbending Lesson",),
        ("Island", "Island", "Island", "Island", "Gray Ogre", "Hill Giant"),
    )
    # The Lesson remains on the stack while its resolution payment is pending.
    raw = choose(env, "Cast C1 (Waterbending Lesson)", "Pass priority", "Pass priority")
    spell = raw.stack_objects[0]
    assert spell.object_id is not None
    # Both viewer aliases name the same pending spell. The live graph binds
    # all three offers to that spell and distinguishes the two tap targets.
    ogre, giant, decline = action_inputs(PolicySpace().encode(env).inputs[0])
    assert ogre.source == giant.source == decline.source == decline.target
    assert decline.source.definition == spell.source_card_registry_key
    assert ogre.target.definition != giant.target.definition
    space = raw.action_space
    action = space.actions[-1]
    signatures = []
    for identity in (spell.stack_object_id, spell.object_id):
        action.focus = [identity]
        space.actions = [action]
        raw.action_space = space
        signatures.append(_signatures(raw))
    assert signatures[0] == signatures[1]


@pytest.mark.parametrize("card_frames", [False, True])
def test_permutations_rebind_graph_roots_and_legal_slots(card_frames: bool) -> None:
    env = priority_root(("Mountain",), ("Island", "Mountain", "Gray Ogre"))
    space = PolicySpace(card_frames=card_frames)
    original = space.encode(env)
    (row,) = original.inputs
    assert row.action_count > 1
    moved = reverse_nodes(original)
    assert moved.inputs[0].turn != row.turn
    assert moved.inputs[0].holder == row.node_count - 1 - row.holder
    np.testing.assert_array_equal(moved.inputs[0].nodes, row.nodes[::-1])
    assert action_inputs(moved.inputs[0]) == action_inputs(row)
    reversed_rows = reverse_offers(moved)
    assert action_inputs(reversed_rows.inputs[0]) == action_inputs(row)[::-1]
    np.testing.assert_array_equal(
        reversed_rows.action_metadata[0], row.action_metadata[::-1]
    )
    assert (
        reverse_nodes(reverse_offers(reversed_rows)).tables()
        == space.encode(env).tables()
    )


def test_audit_rejects_wrong_chooser_and_duplicate_slots() -> None:
    env = priority_root(("Mountain",), ("Gray Ogre",))
    raw = env.scenario_refresh()
    rows = PolicySpace().encode(env)
    (row,) = rows.inputs
    with pytest.raises(ValueError, match="chooser"):
        _audit(rows, raw, 1 - row.viewer)
    edges = row.edges.copy()
    edges["offered"][edges["offered"] == 1] = 0
    duplicate = PackedInputs.from_tables(rows.tables() | {"edges": edges.tobytes()})
    with pytest.raises(ValueError, match="one answer edge"):
        _audit(PolicyRows((duplicate.row(0),), rows.action_capacity), raw, row.viewer)


def test_collision_check_ignores_distinct_slots_and_action_metadata() -> None:
    env = priority_root(("Mountain",), ("Gray Ogre",))
    signatures = _signatures(env.scenario_refresh())
    rows = PolicySpace().encode(env)
    (row,) = rows.inputs
    assert not input_collisions(row, signatures)
    # Give pass the land's binding, leaving the two action types intact.
    edges = row.edges.copy()
    (land,) = np.flatnonzero(edges["offered"] == 0)
    (skip,) = np.flatnonzero(edges["offered"] == 1)
    edges[skip] = edges[land]
    edges["offered"][skip] = 1
    tied = PackedInputs.from_tables(rows.tables() | {"edges": edges.tobytes()})
    assert input_collisions(tied.row(0), signatures) == [[0, 1]]
    assert not input_collisions(tied.row(0), [signatures[0]] * 2)


def test_frozen_choices_replay_both_deck_orders_and_successors(tmp_path: Path) -> None:
    space = PolicySpace(card_frames=True)
    cases, counts, findings = collect_choices(
        tmp_path, 4002, time.perf_counter() + 60, space=space, closest=True
    )
    assert not findings and counts["terminal_games"] == 8
    assert all(
        not input_collisions(case.rows.inputs[0], case.signatures) for case in cases
    )
    receipts = json.loads((tmp_path / "cases.json").read_text())
    with np.load(tmp_path / "observations.npz") as archive:
        for swapped in (False, True):
            receipt = next(r for r in receipts if r["swapped"] == swapped)
            env = managym.Env(seed=receipt["seed"])
            raw, _ = env.reset(choice_setup(space, swapped))
            for index in receipt["trace"]:
                raw, *_ = env.step(index)
            assert env.state_digest() == receipt["digest"]
            assert raw.toJSON() == receipt["raw_json"]
            assert _signatures(raw) == receipt["signatures"]
            rows = space.encode(env)
            assert rows.seats == (env.current_agent_index(),)
            for name, data in rows.tables().items():
                assert archive[f"{receipt['name']}/{name}"].tobytes() == data
            for group, digest in zip(
                receipt["groups"], receipt["successors"], strict=True
            ):
                branch = env.clone_env()
                branch.step(group[0])
                assert branch.state_digest() == digest
            assert env.state_digest() == receipt["digest"]
