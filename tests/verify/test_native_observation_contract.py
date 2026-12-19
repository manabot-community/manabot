"""Match live policy choices to the viewer and to buffered vector steps."""

from __future__ import annotations

import numpy as np
import pytest

from manabot.policy.rows import PolicySpace, step_buffers
from manabot.semantic.learning import TOKEN_KINDS
from manabot.semantic.text_observation import capture_text_decision, submit_response
from manabot.verify.text_observation import priority_root
import managym
from managym._managym import _policy_input
from managym.enums import ActionEnum
from managym.experience_projection import definition_names
from tests.fixtures.input_nodes import (
    answer,
    columns,
    focused_target,
    object_in,
    offer_edges,
    printing,
    relation,
    word,
)


def make_player_configs() -> list[managym.PlayerConfig]:
    return [
        managym.PlayerConfig("Red Mage", {"Mountain": 10, "Gray Ogre": 20}),
        managym.PlayerConfig("Green Mage", {"Forest": 10, "Llanowar Elves": 20}),
    ]


def random_valid_action(obs: managym.Observation, rng: np.random.Generator) -> int:
    return int(rng.integers(0, len(obs.action_space.actions)))


def test_opening_play_offers_focus_the_matching_hand_cards() -> None:
    env = managym.Env(seed=7)
    env.reset(make_player_configs())
    env.step(0)
    obs, *_ = env.step(0)
    graph = _policy_input(env)
    hand = {card.id: card.registry_key for card in obs.agent_cards}
    actions = obs.action_space.actions
    assert any(action.focus for action in actions) and any(
        not action.focus for action in actions
    )
    for edge, action in zip(offer_edges(graph), actions, strict=True):
        if action.focus:
            [card] = action.focus
            node = focused_target(edge)
            assert graph.nodes[node].definition == hand[card]
            assert columns(graph, node)["zone"] == int(managym.ZoneEnum.HAND) + 1
        else:
            assert edge.target == edge.source


def test_policy_action_count_overflow_is_a_capacity_error() -> None:
    assert managym.policy_action_count(70, 64, "first-legal") == 64
    with pytest.raises(managym.ObservationCapacity, match="actions 70 > 64"):
        managym.policy_action_count(70, 64)


def test_vector_buffered_steps_match_returned_outcomes_and_policy_rows() -> None:
    rng = np.random.default_rng(1234)
    space = PolicySpace()
    num_envs = 4
    player_configs = make_player_configs()

    direct = managym.VectorEnv(
        num_envs=num_envs,
        seed=123,
        skip_trivial=True,
        player_policies=("agent", "random"),
    )
    hot = managym.VectorEnv(
        num_envs=num_envs,
        seed=123,
        skip_trivial=True,
        player_policies=("agent", "random"),
    )
    buffers = step_buffers(num_envs)
    hot.set_step_outcomes(buffers)

    def compare(live: list[bool]) -> None:
        buffered = space.read(hot, live, "error")
        expected = space.read(direct, live, "error")
        assert len(buffered) == len(expected) == sum(live)
        if any(live):
            assert (
                buffered.inputs[0].batch.handle.tables()
                == expected.inputs[0].batch.handle.tables()
            )

    direct_reset = direct.reset_all(player_configs)
    hot.reset_all_into_buffers(player_configs)

    compare([True] * num_envs)
    np.testing.assert_allclose(buffers["rewards"], np.zeros(num_envs, dtype=np.float64))
    np.testing.assert_array_equal(
        buffers["terminated"], np.zeros(num_envs, dtype=np.uint8)
    )
    np.testing.assert_array_equal(
        buffers["truncated"], np.zeros(num_envs, dtype=np.uint8)
    )

    last_direct_step = direct_reset
    for _ in range(60):
        actions = [random_valid_action(obs, rng) for obs, _ in last_direct_step]
        direct_step = direct.step(actions)
        hot.step_into_buffers(actions)

        expected_rewards = np.array([step[1] for step in direct_step], dtype=np.float64)
        expected_terminated = np.array(
            [step[2] for step in direct_step], dtype=np.uint8
        )
        expected_truncated = np.array([step[3] for step in direct_step], dtype=np.uint8)
        np.testing.assert_allclose(buffers["rewards"], expected_rewards, atol=1e-12)
        np.testing.assert_array_equal(buffers["terminated"], expected_terminated)
        np.testing.assert_array_equal(buffers["truncated"], expected_truncated)

        compare(((expected_terminated | expected_truncated) == 0).tolist())

        hot_infos = [dict(info) for info in hot.get_last_info()]
        direct_infos = [dict(info) for _, _, _, _, info in direct_step]
        assert hot_infos == direct_infos

        last_direct_step = [(obs, info) for obs, _, _, _, info in direct_step]
        if expected_terminated.any() or expected_truncated.any():
            # Finished slots stay parked; deal fresh games on both paths.
            last_direct_step = direct.reset_all(player_configs)
            hot.reset_all_into_buffers(player_configs)
            compare([True] * num_envs)


def test_vector_env_requires_outcome_buffers_before_buffered_reset() -> None:
    unconfigured = managym.VectorEnv(
        num_envs=2,
        seed=1000,
        skip_trivial=True,
        player_policies=("agent", "agent"),
    )
    with pytest.raises(RuntimeError, match="set_step_outcomes"):
        unconfigured.reset_all_into_buffers(make_player_configs())


@pytest.mark.parametrize(
    ("card", "frequency"),
    [("Fatal Fissure", "Once"), ("Ruinous Waterbending", "EachMatch")],
)
def test_waiting_delayed_trigger_names_frequency_and_lifetime(
    card: str, frequency: str
) -> None:
    env = priority_root((card,), ("Swamp",) * 7, opponent=("Gray Ogre",))
    obs = env.scenario_refresh()
    ogre = obs.opponent_permanents[0].id
    for _ in range(12):
        if any(frame.kind == 10 for frame in obs.continuation):
            break
        actions = obs.action_space.actions
        ranked = sorted(
            range(len(actions)),
            key=lambda index: (
                actions[index].action_type
                not in (
                    ActionEnum.PRIORITY_CAST_SPELL,
                    ActionEnum.CHOOSE_TARGET,
                    ActionEnum.PAY_COST,
                )
                or (
                    actions[index].action_type == ActionEnum.CHOOSE_TARGET
                    and ogre not in actions[index].focus
                ),
                actions[index].action_type != ActionEnum.PRIORITY_PASS_PRIORITY,
            ),
        )
        obs, *_ = env.step(ranked[0])
    else:
        raise AssertionError(f"{card} trigger is not waiting")
    graph = _policy_input(env)
    [watcher] = [
        i
        for i, node in enumerate(graph.nodes)
        if [word("variant", "DelayedExpiry::ThisTurn")] in node.programs
    ]
    assert [word("variant", f"DelayedFrequency::{frequency}")] in graph.nodes[
        watcher
    ].programs
    if frequency == "Once":
        [watched] = [
            edge.target
            for edge in graph.edges
            if edge.source == watcher and answer(edge, "watched")
        ]
        assert printing(definition_names(env), graph, watched) == "Gray Ogre"
        assert any(
            edge.source == watcher
            and edge.target == watched
            and answer(edge, "remembered")
            for edge in graph.edges
        )


def test_bumi_scheduled_combat_restriction_reaches_the_active_player() -> None:
    env = priority_root((), ("Bumi, Unleashed", "Swamp"), opponent=("Swamp",))
    obs = env.scenario_refresh()
    for _ in range(100):
        if any(frame.kind == 12 for frame in obs.continuation):
            break
        actions = obs.action_space.actions
        attack = next(
            (
                i
                for i, action in enumerate(actions)
                if action.action_type == ActionEnum.DECLARE_ATTACKER and action.declared
            ),
            None,
        )
        quiet = next(
            (
                i
                for i, action in enumerate(actions)
                if action.action_type == ActionEnum.PRIORITY_PASS_PRIORITY
            ),
            0,
        )
        obs, *_ = env.step(attack if attack is not None else quiet)
    else:
        raise AssertionError("Bumi's additional combat was not scheduled")
    graph = _policy_input(env)
    [active] = [
        node for i, node in enumerate(graph.nodes) if columns(graph, i).get("active")
    ]
    [combat] = [
        p for p in active.programs if p[0] == word("field", "additional_combat")
    ]
    assert word("variant", "CardType::Land") in combat
    assert "land" in next(
        frame.attackers for frame in obs.continuation if frame.kind == 12
    )


def test_merchant_food_tap_count_tracks_the_remaining_cost() -> None:
    env = priority_root(
        ("Unlucky Cabbage Merchant", "Unlucky Cabbage Merchant", "Llanowar Elves"),
        ("The Cabbage Merchant", "Forest", "Forest", "Forest", "Forest"),
    )
    owner = env.current_agent_index()
    assert owner is not None
    for food_count in (1, 2):
        obs = env.observation_for_player(owner)
        cast_index = next(
            index
            for index, action in enumerate(obs.action_space.actions)
            if int(action.action_type) == ActionEnum.PRIORITY_CAST_SPELL
        )
        env.step(cast_index)
        for _ in range(16):
            obs = env.observation_for_player(owner)
            if (
                sum(
                    perm.characteristics.name == "Food Token"
                    for perm in obs.agent_permanents
                )
                == food_count
                and not obs.stack_objects
            ):
                break
            actor = env.current_agent_index()
            assert actor is not None
            pending = env.observation_for_player(actor)
            index = next(
                index
                for index, action in enumerate(pending.action_space.actions)
                if int(action.action_type)
                in (ActionEnum.PAY_COST, ActionEnum.PRIORITY_PASS_PRIORITY)
            )
            env.step(index)
        else:
            raise AssertionError("Food creation did not resolve")
    # Every Forest is tapped; the Foods pay for the Elves.
    decision = capture_text_decision(env)
    cast = next(a for a in decision.actions if "Llanowar Elves" in a.description)
    submit_response(env, decision, cast.reference)
    decision = capture_text_decision(env)
    activation = next(
        action
        for action in decision.actions
        if "Activate" in action.description
        and "The Cabbage Merchant" in action.description
    )
    submit_response(env, decision, activation.reference)
    for remaining in (2, 1):
        actor = env.current_agent_index()
        assert actor is not None
        obs = env.observation_for_player(actor)
        assert obs.continuation[-1].mode == remaining
        assert _policy_input(env).ask.remaining == remaining
        decision = capture_text_decision(env)
        assert f"{remaining} tap selections still required" in decision.text
        assert all(
            "Tap Food Token to pay" in action.description for action in decision.actions
        )
        submit_response(env, decision, decision.actions[0].reference)


def test_one_creature_tapped_for_mana_or_to_convoke_renders_both_taps() -> None:
    """Both taps share TAP_FOR_COST; the native flag names which pays directly."""
    env = priority_root(
        ("Appeal to Eirdu",),
        ("Savannah Lions", "Gray Ogre", "Hill Giant", "Llanowar Elves"),
    )
    for chosen in ("Cast C1 (Appeal to Eirdu)", "Target P2 (Gray Ogre)", "Decline"):
        decision = capture_text_decision(env)
        action = next(a for a in decision.actions if a.description.startswith(chosen))
        submit_response(env, decision, action.reference)
    decision = capture_text_decision(env)
    assert [action.description for action in decision.actions] == [
        "Tap for mana P4 (Llanowar Elves). Native description: "
        "Tap Llanowar Elves for {G}",
        "Tap for cost P1 (Savannah Lions). Native description: "
        "Tap Savannah Lions to pay {W} (convoke)",
        "Tap for cost P2 (Gray Ogre). Native description: "
        "Tap Gray Ogre to pay {1} (convoke)",
        "Tap for cost P3 (Hill Giant). Native description: "
        "Tap Hill Giant to pay {1} (convoke)",
        "Tap for cost P4 (Llanowar Elves). Native description: "
        "Tap Llanowar Elves to pay {1} (convoke)",
    ]

    graph = _policy_input(env)
    offers = offer_edges(graph)
    assert len(offers) == 5
    assert focused_target(offers[0]) == focused_target(offers[4])
    assert [word("variant", "Toward::Convoke") in e.literal for e in offers] == [
        False,
        True,
        True,
        True,
        True,
    ]

    root = env.state_digest()
    for index in (0, 4):
        fork = env.clone_env()
        forked = capture_text_decision(fork)
        submit_response(fork, forked, forked.actions[index].reference)
        after = capture_text_decision(fork)
        if index == 0:
            assert (
                "Mana to produce: {2}{W} left · {G} floating."
                in after.text.splitlines()
            )
            assert "Committed to this cost:" not in after.text
        else:
            assert (
                "Committed to this cost: tapped Llanowar Elves to convoke."
                in after.text.splitlines()
            )
        assert not any("Llanowar Elves" in a.description for a in after.actions)
    assert env.state_digest() == root


def test_tap_pays_choice_names_its_payment_and_focuses_the_tapped_creature() -> None:
    """A tap-pays mode names the payment; its offers focus the creature tapped."""
    env = priority_root(
        ("Appeal to Eirdu",),
        ("Savannah Lions", "Savannah Lions", "Gray Ogre", "Hill Giant"),
    )
    for chosen in (
        "Cast C1 (Appeal to Eirdu)",
        "Target P3 (Gray Ogre)",
        "Decline",
        "Tap for cost P1 (Savannah Lions)",
    ):
        decision = capture_text_decision(env)
        action = next(a for a in decision.actions if a.description.startswith(chosen))
        submit_response(env, decision, action.reference)
    decision = capture_text_decision(env)
    # Mode 0 is {W} by convoke and mode 5 {1} by convoke; text is one-based.
    assert [action.description for action in decision.actions] == [
        "Choose mode P1 (Savannah Lions); mode 1. Native description: "
        "Savannah Lions pays {W} (convoke)",
        "Choose mode P1 (Savannah Lions); mode 6. Native description: "
        "Savannah Lions pays {1} (convoke)",
    ]

    actor = env.current_agent_index()
    assert actor is not None
    obs = env.observation_for_player(actor)
    assert [action.mode_index for action in obs.action_space.actions] == [0, 5]
    graph = _policy_input(env)
    white, generic = offer_edges(graph)
    focus = focused_target(white)
    assert focus == focused_target(generic)
    assert printing(definition_names(env), graph, focus) == "Savannah Lions"
    assert columns(graph, focus)["tapped"]
    assert word("variant", "Color::White") in white.literal
    assert word("variant", "Color::Generic") in generic.literal


def test_scouts_warning_and_minus_counters_bind_to_player_and_creature() -> None:
    env = priority_root(("Scout's Warning", "Gray Ogre"), ("Plains", "Gray Ogre"))
    owner = env.current_agent_index()
    assert owner is not None
    decision = capture_text_decision(env)
    cast = next(
        action
        for action in decision.actions
        if "Cast" in action.description and "Scout's Warning" in action.description
    )
    submit_response(env, decision, cast.reference)
    for _ in range(16):
        obs = env.observation_for_player(owner)
        if not obs.stack_objects and env.current_agent_index() == owner:
            break
        actor = env.current_agent_index()
        assert actor is not None
        pending = env.observation_for_player(actor)
        index = next(
            index
            for index, action in enumerate(pending.action_space.actions)
            if int(action.action_type)
            in (ActionEnum.PAY_COST, ActionEnum.PRIORITY_PASS_PRIORITY)
        )
        env.step(index)
    else:
        raise AssertionError("Scout's Warning did not resolve")
    obs = env.observation_for_player(owner)
    assert [effect.modification for effect in obs.agent.effects] == [
        "NextCreatureCastFlash"
    ]
    decision = capture_text_decision(env)
    assert (
        "the next creature card played can be played as though it had flash"
        in decision.text
    )
    graph = _policy_input(env, viewer=owner)
    [effect] = [edge for edge in graph.edges if relation(edge, "Affects")]
    assert columns(graph, effect.target)["is_viewer"]
    assert (
        word("variant", "Modification::NextCreatureCastFlash")
        in graph.nodes[effect.source].programs[0]
    )

    ogre = next(
        p for p in obs.agent_permanents if p.characteristics.name == "Gray Ogre"
    )
    env.edit_game_state(
        [managym.GameStateEdit.set_counters(ogre.id, "minus_one_minus_one", 1)]
    )
    graph = _policy_input(env, viewer=owner)
    [affected] = [
        i
        for i, node in enumerate(graph.nodes)
        for p in node.programs
        if word("variant", "CounterKind::minus_one_minus_one") in p
        and (TOKEN_KINDS["integer"], 1) in p
    ]
    assert printing(definition_names(env), graph, affected) == "Gray Ogre"
    assert columns(graph, affected)["power"] == 1


def test_stack_spells_are_separate_from_card_rows() -> None:
    env = priority_root(("Lightning Bolt",), ("Mountain", "Gray Ogre"))
    obs = env.scenario_refresh()
    bolt = next(
        index
        for index, action in enumerate(obs.action_space.actions)
        if int(action.action_type) == ActionEnum.PRIORITY_CAST_SPELL
    )
    obs, *_ = env.step(bolt)
    for _ in range(8):
        if obs.stack_objects:
            break
        actions = obs.action_space.actions
        obs, *_ = env.step(
            next(
                (
                    i
                    for i, action in enumerate(actions)
                    if int(action.action_type)
                    in (ActionEnum.CHOOSE_TARGET, ActionEnum.PAY_COST)
                ),
                0,
            )
        )
    assert len(obs.stack_objects) == 1
    graph = _policy_input(env)
    names = definition_names(env)
    [bolt] = [
        i
        for i, node in enumerate(graph.nodes)
        if names.get(node.definition) == "Lightning Bolt"
        and (object_in(node, "spell") or object_in(node, "card"))
        and columns(graph, i)["viewer_owns"]
    ]
    assert object_in(graph.nodes[bolt], "spell")
    assert columns(graph, bolt)["stack_depth"] == 1


@pytest.mark.parametrize("card_frames", [False, True])
def test_emrakul_protection_reaches_both_viewers(card_frames: bool) -> None:
    name = "Emrakul, the Aeons Torn"
    env = priority_root((), (name,))
    actor = env.current_agent_index()
    catalog = managym.catalog_tokens()
    definition = catalog["registry_names"].index(name)
    start, end = catalog["definition_offsets"][definition : definition + 2]
    printed = zip(
        catalog["token_kind"][start:end], catalog["token_value"][start:end], strict=True
    )
    assert word("variant", "SourceQuality::ColoredSpells") in printed
    for viewer in (0, 1):
        obs = env.observation_for_player(viewer)
        [emrakul] = obs.agent_permanents if viewer == actor else obs.opponent_permanents
        assert emrakul.protection_from == ["colored spells"]
        graph = _policy_input(env, viewer=viewer, card_frames=card_frames)
        [permanent] = [node for node in graph.nodes if object_in(node, "permanent")]
        assert permanent.definition == definition
