"""Play printed spell profiles through the viewer-facing Command surface."""

import pytest

from manabot.semantic.text_observation import capture_text_decision, submit_response
from manabot.verify.text_observation import priority_root
import managym
from managym._managym import _policy_input
from managym.experience_projection import decision_surface_view, describe_actions
from tests.fixtures.input_nodes import (
    ask_text,
    columns,
    literal_parts,
    offer_edges,
    word,
)


def choose(env: managym.Env, wording: str) -> None:
    decision = capture_text_decision(env)
    [action] = [action for action in decision.actions if wording in action.description]
    submit_response(env, decision, action.reference)


def test_spew_flame_resolution_grants_only_the_smaug_profile() -> None:
    creature = "Smaug, the Great Calamity"
    adventure = "Spew Flame"
    target = "Gray Ogre"
    env = priority_root(
        (creature, "Counterspell"),
        ("Mountain",) * 12,
        opponent=(target, "Island", "Island"),
    )
    actor = env.current_agent_index()
    assert actor is not None
    env.scenario_clear_hand(1 - actor)
    env.scenario_force_card_in_hand(1 - actor, "Counterspell")
    env.scenario_refresh()
    hand = capture_text_decision(env)
    casts = [
        action for action in hand.actions if action.description.startswith("Cast ")
    ]
    assert len(casts) == 2
    [inset] = [action for action in casts if adventure in action.description]
    assert any(creature in action.description for action in casts if action != inset)
    observation = env.observation_for_player(actor)
    offers = offer_edges(_policy_input(env))
    projected = [
        a for a in describe_actions(observation) if a["type"] == "PRIORITY_CAST_SPELL"
    ]
    assert {a["description"] for a in projected} == {
        f"Cast {creature}",
        f"Cast {adventure}",
    }
    for action in projected:
        offer = offers[action["index"]]
        assert (word("field", "adventure") in offer.literal) == (
            adventure in action["description"]
        )
    submit_response(env, hand, inset.reference)
    targets = capture_text_decision(env)
    assert "casting its Adventure" in targets.text
    assert (
        ask_text(_policy_input(env))
        == literal_parts(offers[hand.actions.index(inset)])[0].text
    )
    [ogre] = [action for action in targets.actions if target in action.description]
    submit_response(env, targets, ogre.reference)
    choose(env, "Pass priority")
    for viewer in (0, 1):
        [stack] = decision_surface_view(env, viewer)["stack_objects"]
        assert adventure in stack["label"]
    countered = env.clone_env()
    choose(countered, "Counterspell")
    choose(countered, adventure)
    choose(countered, "Pass priority")
    choose(countered, "Pass priority")
    after_counter = capture_text_decision(countered)
    counter_board = decision_surface_view(countered, actor)
    assert any(
        card["name"] == target for card in counter_board["opponent"]["battlefield"]
    )
    assert not any(creature in action.description for action in after_counter.actions)
    assert any(
        creature in line and "zone graveyard" in line
        for line in after_counter.text.splitlines()
    )

    choose(env, "Pass priority")
    exile = capture_text_decision(env)
    resolved_board = decision_surface_view(env, actor)
    assert any(card["name"] == creature for card in resolved_board["agent"]["exile"])
    assert any(
        card["name"] == target for card in resolved_board["opponent"]["graveyard"]
    )
    [recast] = [
        action for action in exile.actions if action.description.startswith("Cast ")
    ]
    assert creature in recast.description and adventure not in recast.description
    assert "from exile on an adventure" in recast.description
    assert "permanent spell only" in exile.text
    offer = offer_edges(_policy_input(env))[exile.actions.index(recast)]
    assert word("field", "permission") in offer.literal
    assert word("field", "adventure") not in literal_parts(offer)[0].text
    submit_response(env, exile, recast.reference)
    [spell] = env.observation_for_player(actor).stack_objects
    assert spell.characteristics is not None and spell.characteristics.name == creature
    choose(env, "Pass priority")
    choose(env, "Pass priority")
    board = decision_surface_view(env, actor)
    assert any(card["name"] == creature for card in board["agent"]["battlefield"])


@pytest.mark.parametrize(
    ("front", "other", "lands", "costs", "back_creature"),
    [
        (
            "Twinmaw Stormbrood",
            "Charring Bite",
            ("Mountain",) * 5 + ("Plains",),
            (6, 2),
            False,
        ),
        (
            "Monica Rambeau",
            "Photon, Living Light",
            ("Mountain",) * 3 + ("Plains",) * 3,
            (3, 5),
            True,
        ),
    ],
)
def test_printed_profiles_have_distinct_commands_and_policy_rows(
    front: str,
    other: str,
    lands: tuple[str, ...],
    costs: tuple[int, int],
    back_creature: bool,
) -> None:
    env = priority_root((front,), lands, opponent=("Gray Ogre",))
    actor = env.current_agent_index()
    assert actor is not None
    observation = env.observation_for_player(actor)
    actions = [
        action
        for action in describe_actions(observation)
        if action["type"] == "PRIORITY_CAST_SPELL"
    ]
    assert {a["description"] for a in actions} == {f"Cast {front}", f"Cast {other}"}
    offers = offer_edges(_policy_input(env))
    left, right = [offers[a["index"]] for a in actions]
    assert left.target == right.target
    assert left.literal != right.literal
    for name, mana_value, creature in (
        (front, costs[0], True),
        (other, costs[1], back_creature),
    ):
        branch = env.clone_env()
        decision = capture_text_decision(branch)
        [cast] = [
            action
            for action in decision.actions
            if action.description.startswith("Cast ")
            and (other in action.description) == (name == other)
        ]
        submit_response(branch, decision, cast.reference)
        if not creature:
            choose(branch, "Gray Ogre")
        if not branch.observation_for_player(actor).stack_objects:
            choose(branch, "Pay the offered cost")
        for viewer in (0, 1):
            observation = branch.observation_for_player(viewer)
            [spell] = observation.stack_objects
            characteristics = spell.characteristics
            assert characteristics is not None
            assert characteristics.name == name
            assert characteristics.mana_cost.mana_value == mana_value
            assert characteristics.card_types.is_creature == creature
            graph = _policy_input(branch, viewer=viewer, card_frames=True)
            [stack] = [
                i
                for i in range(len(graph.nodes))
                if columns(graph, i).get("stack_depth") == 1
            ]
            assert columns(graph, stack)["mana_value"] == mana_value
            assert columns(graph, stack)["is_creature"] == creature


def test_a_fused_split_spell_announces_both_halves() -> None:
    env = priority_root(
        ("Wear // Tear",),
        ("Mountain", "Mountain", "Plains", "Plains"),
        opponent=("Soul-Guide Lantern", "Goblin Bombardment"),
    )
    actor = env.current_agent_index()
    assert actor is not None
    opponent = 1 - actor
    env.scenario_clear_hand(opponent)
    env.scenario_force_battlefield(opponent, "Soul-Guide Lantern")
    env.scenario_force_battlefield(opponent, "Goblin Bombardment")
    env.scenario_refresh()
    choose(env, "(fused)")
    assert "casting its fused halves" in capture_text_decision(env).text
