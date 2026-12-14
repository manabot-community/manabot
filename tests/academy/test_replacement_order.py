"""A real replacement decision stays intact from policy input to Review."""

from pathlib import Path

import pytest

from manabot.semantic.text_observation import capture_text_decision, submit_response
import managym
from managym._managym import _policy_input
from managym.academy import server
from managym.academy.recording import Recording
from managym.academy.trace import GameConfig, academy_actions
from managym.bots import BotPolicy, passive_policy
from managym.experience import ExperienceFrame
from managym.experience_projection import definition_names
from tests.academy.socket_messages import make_command
from tests.fixtures.scene_nodes import (
    ask_text,
    focused_target,
    offer_edges,
    printing,
    word,
)


def preferred_action(offered: list[str], priorities: list[str]) -> int | None:
    for label in priorities:
        if label in offered:
            return offered.index(label)
    return None


def cast_damage(env: managym.Env, obs: managym.Observation) -> int:
    """Develop a Tyrant, then aim one Bolt at the affected player's Lion."""
    board = {card.characteristics.name for card in obs.agent_permanents}
    defenders = {card.characteristics.name for card in obs.opponent_permanents}
    fired = any(
        card.characteristics.name == "Lightning Bolt"
        and card.zone == managym.ZoneEnum.GRAVEYARD
        for card in obs.agent_cards
    )
    labels = ["Keep hand", "Target Savannah Lions", "Play Mountain"]
    if "Twinflame Tyrant" not in board:
        labels.append("Cast Twinflame Tyrant")
    elif (
        {"Crystal Barricade", "Savannah Lions"} <= defenders
        and not obs.stack_objects
        and not fired
    ):
        labels.append("Cast Lightning Bolt")
    offered = [action["description"] for action in academy_actions(obs, 1)]
    choice = preferred_action(offered, labels)
    return passive_policy(env, obs) if choice is None else choice


def test_damage_replacement_offers_reach_policy_text_and_academy(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    def scripted_opponent(config: GameConfig, *, seat: int = 1) -> BotPolicy:
        assert config.human_seat == 0 and seat == 1
        return cast_damage

    monkeypatch.setattr(server, "build_villain_policy", scripted_opponent)
    game = server.GameSession(trace_dir=tmp_path)
    frame = game.new_game(
        {
            "hero_deck": {
                "Plains": 32,
                "Crystal Barricade": 4,
                "Savannah Lions": 4,
            },
            "villain_deck": {
                "Mountain": 32,
                "Twinflame Tyrant": 4,
                "Lightning Bolt": 4,
            },
            "villain_type": "passive",
            "auto_pass": False,
            "mana_payment": "auto",
            "seed": 1,
        }
    )["recovery"]["frame"]
    assert game.env is not None and game.trace is not None
    sources = {
        "Crystal Barricade": "Prevent all damage",
        "Twinflame Tyrant": "Double the damage",
    }
    for ordinal in range(64):
        context = frame["projection"].get("decision_context") or {}
        if context.get("stage") == "order_replacement":
            break
        board = {card["name"] for card in frame["projection"]["agent"]["battlefield"]}
        offered = [offer["label"] for offer in frame["offers"]]
        labels = ["Keep hand", "Play Plains"]
        labels.extend(
            f"Cast {name}"
            for name in ("Crystal Barricade", "Savannah Lions")
            if name not in board
        )
        labels.append("Pass priority")
        labels.extend(label for label in offered if label.startswith("Do not attack"))
        choice = preferred_action(offered, labels)
        assert choice is not None, offered
        result = game.hero_command(
            make_command(frame, frame["offers"][choice], f"prefix.{ordinal}")
        )
        assert result["status"] == "accepted"
        frame = result["update"]["frame"]
    else:
        raise AssertionError("Lightning Bolt never reached the replacement decision")

    pending = ExperienceFrame.model_validate(frame)
    assert pending.action_space == "MODAL"
    assert pending.prompt is not None and pending.prompt.kind == "modal"
    assert pending.projection.decision_context is not None
    assert pending.projection.decision_context.actor == 0
    instruction = "Choose the next replacement to apply to the proposed event."
    assert pending.projection.decision_context.instruction == instruction
    assert len(pending.offers) == 2
    assert {offer.label for offer in pending.offers} == {
        f"{name}: {effect}" for name, effect in sources.items()
    }

    env = game.env
    obs = game.obs
    assert obs is not None
    graph = _policy_input(env)
    assert ask_text(graph)[0] == word("variant", "Rule::Replacements")
    edges = offer_edges(graph)
    names = definition_names(env)

    text = capture_text_decision(env)
    assert f"Stage: order replacement. {instruction}" in text.text
    assert len(text.actions) == 2
    for edge, offer, action in zip(edges, pending.offers, text.actions, strict=True):
        (subject,) = offer.subjects
        name = subject.object.label
        assert offer.label == f"{name}: {sources[name]}"
        permanent = next(
            permanent
            for permanent in (*obs.agent_permanents, *obs.opponent_permanents)
            if permanent.characteristics.name == name
        )
        assert offer.focus == [permanent.id] == [subject.object.display_id]
        assert printing(names, graph, focused_target(edge)) == name
        assert action.description.startswith("Choose mode P")
        assert f"({name});" in action.description
        assert action.description.endswith(f"Native description: {offer.label}")

    replay = managym.GameSnapshot.from_replay_json(
        env.snapshot().to_replay_json()
    ).restore()
    assert replay.state_digest() == env.state_digest()
    assert replay.semantic_decision_frame_json() == env.semantic_decision_frame_json()
    pick = next(
        offer
        for offer in frame["offers"]
        if offer["label"].startswith("Twinflame Tyrant:")
    )
    restored_text = capture_text_decision(replay)
    choice = next(
        action
        for action in restored_text.actions
        if action.description.endswith(pick["label"])
    )
    submit_response(replay, restored_text, choice.reference)

    index = len(game.trace.events)
    result = game.hero_command(make_command(frame, pick, "replacement"))
    assert result["status"] == "accepted"
    for event in game.trace.events[index + 1 :]:
        replay.step(event.action)
    assert replay.state_digest() == env.state_digest()
    assert env.semantic_decision_frame_json() == replay.semantic_decision_frame_json()
    (lions,) = [
        permanent
        for permanent in env.observation_for_player(0).agent_permanents
        if permanent.characteristics.name == "Savannah Lions"
    ]
    assert lions.damage == 0

    attempt = game.attempt_store.load_attempt(game.match_id)
    assert attempt is not None
    recording = Recording(game.match_id, attempt.trace, attempt)
    assert recording.read(f"after:{index}")["description"] == (
        "Lightning Bolt: Twinflame Tyrant: Double the damage"
    )
    game.close("test")
