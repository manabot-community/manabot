"""A host-provided booster crosses the viewer boundary only when opened."""

import json

import pytest

from manabot.semantic.text_observation import capture_text_decision
import managym
from managym._managym import _policy_input
from managym.academy.presentation import PresentationProjector
from managym.experience_projection import definition_names
from tests.fixtures.recorded_commands import preferred_action


class BoosterSetup(managym.GameSetup):
    _sealed_packs_json = json.dumps(
        {"kind": "packs", "seats": [[["Opt", "Dark Ritual"], ["Lightning Bolt"]], []]}
    )


@pytest.mark.parametrize("payment", ["manual", "auto"])
def test_open_pack_reveal_and_exact_pick(payment: managym.ManaPayment) -> None:
    env = managym.Env(seed=71)
    obs, _ = env.reset(
        BoosterSetup(
            [
                managym.PlayerConfig("a", {"Swamp": 20, "Booster Tutor": 20}),
                managym.PlayerConfig("b", {"Island": 40}),
            ],
            mana_payment=(payment, payment),
        )
    )
    env.enable_presentation()
    names = definition_names(env)
    pack = {"Opt", "Dark Ritual"}

    def check_views(visible: set[str]) -> None:
        for viewer in (0, 1):
            board = env.observation_for_player(viewer)
            assert board.validate()
            assert {card.name for card in board.agent_sideboard} == visible
            for frames in (False, True):
                graph = _policy_input(env, viewer=viewer, card_frames=frames)
                projected = {names.get(node.definition) for node in graph.nodes}
                assert projected & (pack | {"Lightning Bolt"}) == visible
            for hidden in (pack | {"Lightning Bolt"}) - visible:
                assert hidden not in board.toJSON()
                assert hidden not in env.presentation_facts_json(viewer)

    check_views(set())
    for revision in range(32):
        actions = obs.action_space.actions
        obs, *_ = env.step(
            preferred_action(
                actions,
                managym.ActionEnum.PRIORITY_PLAY_LAND,
                managym.ActionEnum.PRIORITY_CAST_SPELL,
                managym.ActionEnum.TAP_FOR_COST,
                managym.ActionEnum.PRIORITY_PASS_PRIORITY,
            )
        )
        if obs.agent_sideboard:
            break
    else:
        pytest.fail("Booster Tutor never opened the pack")

    check_views(pack)
    for viewer in (0, 1):
        events = PresentationProjector().project(
            env.presentation_facts_json(viewer),
            from_revision=revision,
            to_revision=revision + 1,
            caused_by=None,
        )
        assert {
            card
            for event in events
            if event["kind"]["kind"] == "revealed"
            for card in event["kind"]["cards"]
        } == pack

    decision = capture_text_decision(env)
    assert "opened booster pack" in decision.text
    assert "Lightning Bolt" not in decision.text
    assert len(decision.actions) == 2
    position = env.snapshot()
    cold = managym.GameSnapshot.from_replay_json(position.to_replay_json())
    picks = set()
    for action in decision.actions:
        command = action.command.to_json()
        fork = position.restore()
        restored = cold.restore()
        assert fork.execute_semantic_command_json(
            command
        ) == restored.execute_semantic_command_json(command)
        assert fork.state_digest() == restored.state_digest()
        for viewer in (0, 1):
            assert not restored.observation_for_player(viewer).agent_sideboard
        (pick,) = pack.intersection(restored.hand_snapshot(0).cards)
        assert pick in action.description
        picks.add(pick)
    assert picks == pack
