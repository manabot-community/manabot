import json
from pathlib import Path

import managym
from manabot.env.decision_settings import DecisionSettings
from manabot.env.observation import step_buffers
from manabot.scene.rows import SceneSpace

trace = json.loads(Path("managym/tests/fixtures/hob_declared_attacker.json").read_text())
players = [managym.PlayerConfig(**player) for player in trace["players"]]
setup = managym.GameSetup(players, decklists=trace["decklists"])
vector = managym.VectorEnv(num_envs=1, seed=trace["seed"], decision_events=True)
space = SceneSpace(DecisionSettings(max_actions=64, action_overflow="first-legal"))
buffers = step_buffers(1)
space.register(vector, buffers)
vector.reset_each_into_buffers([setup], seeds=[trace["seed"]])
for offset, action in enumerate(trace["actions"], start=1):
    rows, failures = space.read_slots(vector, [True], space.settings.action_overflow)
    assert not failures, (offset, failures)
    assert action < rows.action_counts[0], (offset, action, rows.action_counts)
    vector.step_isolated_into_buffers([action], [True])
    (info,) = vector.get_last_info()
    assert "game_error" not in info, (offset, info)
    assert not buffers["terminated"][0] and not buffers["truncated"][0], offset

rows, failures = space.read_slots(vector, [True], space.settings.action_overflow)
assert not failures, failures
(frame_json,) = vector.semantic_decision_frames_json([True])
frame = json.loads(frame_json)
assert frame["actor"] == 1 and frame["revision"] == 70, frame
print(f"69 Scene/vector actions replayed, revision {frame['revision']}, seat {frame['actor']}, {rows.action_counts[0]} legal offers")

for continuation in range(1, 513):
    (frame_json,) = vector.semantic_decision_frames_json([True])
    offers = json.loads(frame_json)["offers"]
    action = next((row["id"] for row in offers if row["verb"] == "pass_priority"), 0)
    vector.step_isolated_into_buffers([action], [True])
    (info,) = vector.get_last_info()
    assert "game_error" not in info and not buffers["truncated"][0], (continuation, info)
    if buffers["terminated"][0]:
        print(f"Game terminated normally after {continuation} additional choices")
        break
else:
    raise AssertionError("continuation reached its 512-action bound")
