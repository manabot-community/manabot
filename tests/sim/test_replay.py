from pathlib import Path

import pytest

from manabot.infra.identity import canonical_sha256
from manabot.sim.frames import recorded_viewer_frame
from manabot.sim.replay import (
    read_trace,
    record_actions,
    replay_environment,
    replay_games,
    write_trace,
)
from managym.recording import GameInputs, PlayerSetup


@pytest.fixture
def setup() -> GameInputs:
    return GameInputs(
        seed=7,
        players=[
            PlayerSetup(name="first", decklist={"Mountain": 2}, sideboard={}),
            PlayerSetup(name="second", decklist={"Forest": 2}, sideboard={}),
        ],
    )


def test_record_actions_round_trip(setup: GameInputs, tmp_path: Path) -> None:
    actions = [0, 0, 0]
    game = record_actions(
        setup, actions, players=("a", "b"), source={"kind": "evaluation"}
    )
    path = tmp_path / "game.commands.jsonl.gz"
    write_trace(path, [game])
    games = read_trace(path)
    assert [row["command"]["offer_id"] for row in games[0]["decisions"]] == actions
    for row in games[0]["decisions"]:
        assert "answers" not in row["command"]
        assert "choices" not in row["chosen_offer"]
    receipt = replay_games(games)
    assert receipt.passed and receipt.decisions == len(actions)


def test_historical_command_tape_verifies_without_rewriting_evidence(setup: GameInputs):
    game = record_actions(setup, [0, 0, 0], players=("a", "b"), source={})
    game.pop("game_trace_sha256")
    game["viewer_frame_version"] = "native-decision-context-v2"
    env, _ = replay_environment(game)
    try:
        for revision, row in enumerate(game["decisions"]):
            frame = recorded_viewer_frame(game, env.last_raw_obs, env._engine, revision)
            row["frame_sha256"] = canonical_sha256(frame)
            row["chosen_offer"]["choices"] = []
            row["command"]["answers"] = []
            row["command_sha256"] = canonical_sha256(row["command"])
            env.step(row["command"]["offer_id"])
    finally:
        env.close()
    game["game_trace_sha256"] = canonical_sha256(game)
    digest = canonical_sha256(game)
    assert replay_games([game]).passed
    assert canonical_sha256(game) == digest

    row = game["decisions"][0]
    row["command"]["answers"] = [1]
    row["command_sha256"] = canonical_sha256(row["command"])
    game.pop("game_trace_sha256")
    game["game_trace_sha256"] = canonical_sha256(game)
    assert replay_games([game]).command_mismatches == 1


def test_record_actions_refuses_unoffered_action(setup: GameInputs) -> None:
    with pytest.raises(ValueError, match="action not offered: 1000"):
        record_actions(setup, [1000], players=("a", "b"), source={})
