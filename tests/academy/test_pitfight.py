"""A Pitfight battle is an ordinary Academy game whose setup the Fight owns."""

import json
from pathlib import Path
import random
from typing import Any

from fastapi.testclient import TestClient
import pytest

from managym.academy import server, trace as trace_store
from managym.academy.analysis import analysis_choices
from managym.academy.attempts import AttemptStore, RetainedAttempt
from managym.academy.game_setup import continuation_config, setup_draft, shown_setup
from managym.academy.numbers import game_numbers
from managym.academy.recording import Recording, walk_attempt
from managym.academy.server import app
from managym.academy.trace import GameConfig
from tests.academy.socket_messages import make_command, play_frame, settled_message
from tests.academy.test_played_replay import play

# The carryover preset's Build B: the opponent when the person takes Build A.
HIDDEN_HAND = ["Great Sable Stag", "Kitchen Finks", "Prosperous Innkeeper"]
HIDDEN_UPGRADE = "Immediate Action"


def fight(tmp_path: Path, **config: Any) -> server.GameSession:
    game = server.GameSession(tmp_path)
    game.new_game(
        {
            "pitfight": {"scenario": "carryover", "build": "a"},
            "seed": 5,
            "auto_pass": False,
            **config,
        }
    )
    return game


def stored(game: server.GameSession) -> RetainedAttempt:
    attempt = game.attempt_store.load_attempt(game.match_id)
    assert attempt is not None
    return attempt


def leaked(payload: Any, names: list[str]) -> list[str]:
    text = json.dumps(payload)
    return [name for name in names if name in text]


def test_a_fight_plays_to_the_engines_result_and_replays(tmp_path: Path) -> None:
    game = fight(tmp_path, villain_type="random")
    play(game, random.Random(3))
    attempt = stored(game)
    result = attempt.trace["pitfight_result"]
    assert attempt.trace["end_reason"] == "game_over"
    assert set(result) == {
        "outcome",
        "loss_reasons",
        "surviving_treasures",
        "revealed_upgrades",
        "final_poison",
    }
    assert result["final_poison"][0] >= 3
    assert attempt.trace["config"]["hero_deck"] == {}
    assert attempt.trace["config"]["villain_deck"] == {}

    # One replay path: the walk opens from the Fight and reaches its end.
    walker = walk_attempt(attempt)
    for _ in walker.run():
        pass
    assert walker.stop is not None and walker.stop.status != "diverged"
    assert walker.env.state_digest() == attempt.trace["final_digest"]
    assert game_numbers(attempt) is not None

    # Replay never shows both hands of a Fight, even after its result.
    recording = Recording(game.match_id, attempt.trace, attempt)
    position = recording.positions[-1]
    assert not recording.can_reveal(position)
    assert recording.read(position.key)["can_reveal"] is False
    with pytest.raises(ValueError, match="spectator_view_unavailable"):
        recording.read(position.key, reveal=True)


def test_the_opponents_build_never_reaches_the_browser(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(trace_store, "TRACES_DIR", tmp_path)
    server.LIVE_GAMES.clear()
    with TestClient(app) as client:
        with client.websocket_connect("/ws/play") as websocket:
            websocket.send_json(
                {
                    "type": "new_game",
                    "config": {
                        "pitfight": {"scenario": "carryover", "build": "a"},
                        # Passive never casts or turns an Upgrade face up.
                        "villain_type": "passive",
                        "seed": 5,
                    },
                }
            )
            reply = settled_message(websocket)
            frame = reply["recovery"]["frame"]
            (upgrade,) = frame["projection"]["agent"]["command"]
            assert upgrade["name"] == "Muzzio's Preparations"
            assert upgrade["chosen"] == "card name Goldspan Dragon"
            assert upgrade["types"]["is_conspiracy"]
            opponent = frame["projection"]["opponent"]
            # The opponent's face-down Upgrade is counted, never named.
            assert opponent["zone_counts"]["COMMAND"] == 1
            assert not opponent.get("command")
            assert reply["setup"]["pitfight"]["build"] == "a"
            assert frame["deck_names"]["hero"] == "Pitfight · Carryover"
            assert "villain" not in reply["setup"]["pitfight"]
            assert leaked(reply, HIDDEN_HAND + [HIDDEN_UPGRADE]) == []
            game_id = reply["game"]

        summaries = client.get("/api/traces").json()
        index = client.get(f"/api/traces/{game_id}/recording").json()
        position = client.get(
            f"/api/traces/{game_id}/positions/latest", params={"reveal": True}
        )
    assert leaked(summaries, HIDDEN_HAND + [HIDDEN_UPGRADE]) == []
    assert leaked(index, HIDDEN_HAND + [HIDDEN_UPGRADE]) == []
    assert index["pitfight"] == {"scenario": "carryover", "build": "a"}
    assert position.status_code == 409
    row = next(row for row in summaries if row["id"] == game_id)
    decks = {player["kind"]: player["deck"] for player in row["players"]}
    # Unfinished, the bot's deck reads `closed` like any closed game's.
    assert decks == {"human": "Pitfight · Carryover", "bot": "closed"}

    # Shown after game over too: the Fight owns the cards, no deck reveals them.
    config = GameConfig(
        **AttemptStore(tmp_path / "play.sqlite").load(game_id)["config"]
    )
    assert leaked(shown_setup(config, game_over=True), HIDDEN_HAND) == []


def test_swap_play_draw_keeps_each_sides_build(tmp_path: Path) -> None:
    hand = ["Lightning Bolt", "Kitchen Finks", "Mother of Runes", "Mantis Rider"]
    first = fight(
        tmp_path / "first",
        villain_type="passive",
        pitfight={
            "scenario": "carryover",
            "build": "a",
            "hand": hand,
            "basics": ["Forest", "Mountain", "Plains"],
        },
    )
    assert first.trace is not None
    played = first.trace.config
    draft = continuation_config(setup_draft(played), {}, "swap_sides")
    second = server.GameSession(tmp_path / "second")
    second.new_game(draft)
    assert second.trace is not None
    swapped = second.trace.config
    assert (played.human_seat, swapped.human_seat) == (0, 1)
    assert swapped.pitfight is not None and played.pitfight is not None
    assert swapped.pitfight.hero == played.pitfight.hero
    assert swapped.pitfight.villain == played.pitfight.villain
    assert swapped.pitfight.hero["hand"] == hand
    # The person now acts second: the opponent took the first turn.
    frame = second.current_message()["recovery"]["frame"]
    assert frame["projection"]["agent"]["player_index"] == 1


def test_a_fight_refuses_controls_that_would_show_or_move_the_opponents_build(
    tmp_path: Path,
) -> None:
    game = fight(tmp_path, villain_type="passive")
    with pytest.raises(server.PlayRequestError, match="hidden"):
        game.set_open_hands(True)
    frame = game.current_message()["recovery"]["frame"]
    with pytest.raises(ValueError, match="swap_unavailable"):
        game.swap_sides(
            request_id="swap",
            match_id=frame["match_id"],
            expected_revision=frame["revision"],
        )
    with pytest.raises(ValueError, match="played_from_unavailable"):
        server.GameSession(tmp_path / "on").new_game(
            {"played_from": {"trace_id": game.match_id, "event": 0}}
        )
    choices = analysis_choices(stored(game), server.policy_admissions())
    assert choices.policies == [] and "Pitfight" in (choices.unavailable or "")


@pytest.mark.parametrize(
    ("config", "error"),
    [
        ({"villain_type": "heuristic"}, "built-in heuristic"),
        ({"pitfight": {"scenario": "round1"}, "villain_type": "search"}, "opponent"),
        (
            {"pitfight": {"scenario": "round1"}, "hero_deck_pool": "pool:x"},
            "does not take",
        ),
        ({"pitfight": {"scenario": "round1"}, "open_hands": True}, "hidden"),
        ({"pitfight": {"scenario": "round9"}}, "scenario"),
        ({"pitfight": {"scenario": []}}, "scenario"),
        (
            {"pitfight": {"scenario": "round1", "hand": ["Black Lotus"] * 3}},
            "unknown Pitfight card: Black Lotus",
        ),
    ],
)
def test_new_game_refuses_mixed_or_invalid_fights(
    config: dict[str, Any], error: str
) -> None:
    with pytest.raises(ValueError, match=error):
        server._parse_game_config(config)


def test_a_fight_defaults_to_the_builtin_heuristic(tmp_path: Path) -> None:
    game = fight(tmp_path)
    assert game.trace is not None
    assert game.trace.config.villain_type == "heuristic"
    assert server._opponent_label(game.trace.config) == "Heuristic · scripted"
    play(game, random.Random(4), commands=40)


def test_an_ordinary_games_record_has_no_pitfight_key() -> None:
    config = server._parse_game_config({"villain_type": "random", "seed": 1})
    assert "pitfight" not in config.to_record()
    assert type(config.to_rust()).__name__ == "GameSetup"


def test_validate_reads_only_the_persons_build() -> None:
    with TestClient(app) as client:
        catalog = client.get("/api/pitfight/catalog").json()
        duplicate = client.post(
            "/api/pitfight/validate",
            json={
                "scenario": "round1",
                "build": "a",
                "hand": ["Boros Charm", "Lightning Bolt", "Mantis Rider"],
            },
        ).json()
        valid = client.post(
            "/api/pitfight/validate",
            json={
                "scenario": "round1",
                "build": "b",
                "hand": ["Boros Charm", "Lightning Bolt", "Mantis Rider"],
                "basics": ["Mountain", "Mountain", "Plains"],
            },
        ).json()
    assert len(catalog["pool"]) == 250
    first, carry = catalog["scenarios"]
    assert (first["scenario"], first["stage"]) == ("round1", 3)
    assert (carry["scenario"], carry["stage"]) == ("carryover", 4)
    assert carry["builds"]["b"]["upgrades"][0] == {
        "kind": "immediate_action",
        "chosen_name": "Great Sable Stag",
        "revealed": False,
    }
    # Build A's sideboard holds Boros Charm; the engine's message names no seat.
    assert duplicate == {
        "valid": False,
        "error": "duplicate card: Boros Charm",
        "hint": "Each card appears once across your hand and sideboard; pick another.",
    }
    assert valid == {"valid": True, "stage": 3}


def test_an_opponent_streak_past_the_bound_stops_with_no_result(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(trace_store, "TRACES_DIR", tmp_path)
    monkeypatch.setattr(server, "MAX_AUTOPLAY_STEPS", 2)
    server.LIVE_GAMES.clear()
    with TestClient(app) as client:
        with client.websocket_connect("/ws/play") as websocket:
            websocket.send_json(
                {
                    "type": "new_game",
                    "config": {
                        "pitfight": {"scenario": "round1"},
                        "seed": 5,
                        # Every hero decision surfaces, so only the bot streaks.
                        "auto_pass": False,
                    },
                }
            )
            reply = settled_message(websocket)
            for index in range(64):
                if reply["type"] == "error":
                    break
                frame = play_frame(reply)
                offer = next(
                    (
                        o
                        for o in frame["offers"]
                        if o["action_type"].endswith("PASS_PRIORITY")
                    ),
                    frame["offers"][0],
                )
                websocket.send_json(
                    {
                        "type": "command",
                        "command": make_command(frame, offer, f"c{index}"),
                    }
                )
                reply = settled_message(websocket)
    assert reply["type"] == "error" and reply.get("game_stopped") is True, reply
    [row] = AttemptStore(tmp_path / "play.sqlite").summaries()
    attempt = AttemptStore(tmp_path / "play.sqlite").load(row["id"])
    assert attempt is not None
    assert attempt["end_reason"] == "decision_limit"
    assert attempt["winner"] is None and attempt.get("pitfight_result") is None
