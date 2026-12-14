"""Deterministic failures through the ordinary collector and update boundary."""

import json
from pathlib import Path
import sys
from typing import Any, Literal

import numpy as np
import pytest
import torch

from manabot.backends.torch.collection import (
    CollectionSession as TorchCollectionSession,
)
from manabot.backends.torch.learner import Learner
from manabot.backends.torch.policy import Policy
from manabot.backends.torch.rl import transition_gae
from manabot.env.decision_settings import DecisionSettings
from manabot.env.match import Match, Reward
from manabot.infra.config import (
    MatchConfig,
    RewardConfig,
)
from manabot.policy.rows import PolicyRow, PolicyRows, PolicySpace, ReadFailure
from manabot.training.learning import BatchClosure, Learning
from manabot.training.rollout.collection import (
    Collector,
    _retain_obs_rows,
    close_collector,
    collect,
    open_collector,
)
from manabot.training.state import game_errors
from manabot.training.state.game_errors import (
    GameAttempt,
    GameErrorLedger,
    GameErrorLimit,
    GameErrorPolicy,
    GameErrorState,
    append_attempt,
    open_ledger,
    replay_attempt,
    settle,
)
from manabot.training.updates.ppo import update_iteration
import managym
from managym.recording import runtime_identities
from tests.training.game_error_fixtures import replay_receipt


class ScriptedFailures:
    """Two complete five-move games; stream 1 fails after both seats acted.

    Track retained native rows by game and position to detect leaked rows,
    duplicate steps or cross-game returns.
    """

    skip_trivial = True

    def __init__(
        self,
        collector: Collector,
        *,
        always: bool = False,
        failure_generation: int = 0,
        resource_limit: bool = False,
    ) -> None:
        self.buffers = collector._buffers
        self.markers: dict[PolicyRow, int] = {}
        self.root = managym.Env(seed=0)
        self.root.reset(Match().to_rust())
        self.positions = [0, 0]
        self.generation = [0, 0]
        self.steps = [0, 0]
        self.always = always
        self.failure_generation = failure_generation
        self.resource_limit = resource_limit
        self.infos: list[dict[str, Any]] = [{}, {}]

    def read_policy_rows(
        self, space: PolicySpace, slots: np.ndarray
    ) -> tuple[PolicyRows, dict[int, ReadFailure]]:
        rows = []
        for slot in slots:
            assert self.positions[slot] < 5
            decision = space.encode(self.root)
            self.markers[decision.inputs[0]] = (
                10 * slot + self.positions[slot] + 100 * self.generation[slot]
            )
            rows.append(decision)
        return space.concatenate(rows), {}

    def _acting_player_clocks(self, slots: list[int]) -> list[list[int]]:
        return [[1, 0, 1] for _ in slots]

    def current_agent_indices(self) -> list[int]:
        return [-1 if position == 5 else position % 2 for position in self.positions]

    def current_game_seeds(self) -> list[int]:
        return [row + self.generation[row] * 2 for row in (0, 1)]

    def step_isolated_into_buffers(
        self, actions: list[int], active: list[bool]
    ) -> None:
        self.buffers["terminated"].fill(0)
        self.buffers["truncated"].fill(0)
        self.infos = [{}, {}]
        for row, enabled in enumerate(active):
            if not enabled:
                continue
            self.steps[row] += 1
            if self.positions[row] == 3 and (
                self.always
                or (row == 1 and self.generation[row] == self.failure_generation)
            ):
                if self.resource_limit:
                    self.positions[row] += 1
                else:
                    self.infos[row] = {
                        "game_error": "not enough producible mana",
                        "game_error_class": "AgentError",
                    }
                continue
            self.positions[row] += 1
            if self.positions[row] == 5:
                self.buffers["terminated"][row] = 1
                self.infos[row] = {"winner_index": 1}

    def current_action_summaries(self) -> list[tuple[int, str]]:
        return [
            (
                600
                if self.resource_limit
                and row == 1
                and self.generation[row] == self.failure_generation
                and pos == 4
                else 2,
                "Priority",
            )
            for row, pos in enumerate(self.positions)
        ]

    def semantic_decision_frames_json(self, active: list[bool]) -> list[str | None]:
        return [
            self.root.semantic_decision_frame_json() if live else None
            for live in active
        ]

    def load_slots_into_buffers(self, requests: list[managym.SlotLoad]) -> None:
        for request in requests:
            row = request.slot
            self.generation[row] += 1
            self.positions[row] = 0

    def get_last_info(self) -> list[dict[str, Any]]:
        return self.infos


def agent() -> Policy:
    torch.set_num_threads(1)
    return Policy(16, 2, depth=1)


def attempt(failed: bool, seed: int = 0) -> GameAttempt:
    return GameAttempt(
        stream=0,
        seed=seed,
        seat=0,
        matchup=MatchConfig(),
        outcome="engine_error" if failed else "completed",
        discarded_samples=3 if failed else 0,
        valid_samples=4 if not failed else 0,
    )


def test_unreadable_allowance_uses_settled_games_and_expires() -> None:
    policy = GameErrorPolicy(
        window=4, warmup=4, threshold=0.8, unreadable_threshold=0.25
    )
    failed = GameAttempt(
        stream=0,
        seed=609,
        seat=0,
        matchup=MatchConfig(),
        outcome="unreadable",
        scene_settings=DecisionSettings(),
        unreadable_site="projection.rs:10",
    )
    state = settle(GameErrorState(), failed, policy)
    interrupted = attempt(False).model_copy(update={"outcome": "abandoned"})
    for _ in range(3):
        state = settle(state, attempt(False), policy)
        state = settle(state, interrupted, policy)

    state = settle(
        state, failed.model_copy(update={"unreadable_site": "(1, 7)"}), policy
    )
    assert state.stop_reason is None
    assert state.unreadable_counts == {"projection.rs:10": 1, "(1, 7)": 1}
    assert state.unreadable_recent == [5]


def test_replay_retains_the_03_viewer_and_decision_settings(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    receipt = GameAttempt.model_validate_json(
        '{"stream":0,"seed":609,"seat":1,"matchup":{},"outcome":"unreadable",'
        '"scene_settings":{"max_actions":64,"action_overflow":"first-legal",'
        '"mana_payment":"manual","mana_floats":"off"},"unreadable_site":"projection.rs:10"}'
    )
    assert receipt.scene_settings == DecisionSettings(
        max_actions=64, action_overflow="first-legal"
    )
    env = managym.Env(seed=receipt.seed)
    env.reset(Match(receipt.matchup).to_rust())
    assert env.current_agent_index() == 0
    receipt.frame_json = env.semantic_decision_frame_json()
    project = game_errors._policy_input
    viewers = []

    def record_viewer(engine, count, **kwargs):
        item = project(engine, count, **kwargs)
        rows = PolicyRows.from_input(item, 64)
        viewers.append((rows.seats, rows.action_counts.tolist()))
        return item

    monkeypatch.setattr(game_errors, "_policy_input", record_viewer)
    assert replay_attempt(receipt)["status"] == "advanced"
    assert viewers == [((1,), [0])]


def _tolerant_collector(
    model: Policy,
    ledger: GameErrorLedger,
    *,
    seats: Literal["one", "both"] = "both",
    closure: BatchClosure = "complete-games",
) -> Collector:
    collector = open_collector(
        model.observation_space,
        Match(),
        Reward(RewardConfig()),
        num_envs=2,
        opponent_mode="self",
        learning_seats=seats,
        batch_closure=closure,
        game_errors=ledger.policy,
        record_attempt=lambda state, row: append_attempt(ledger, state, row, {}),
        numerics=TorchCollectionSession(device="cpu", seed=0, precision="float32"),
    )
    return collector


def test_ledger_keeps_the_identities_bound_at_open(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    identities = {"engine_extension_sha256": "loaded native bytes"}
    monkeypatch.setattr(game_errors, "runtime_identities", lambda: identities)
    ledger, state = open_ledger(tmp_path / "attempts.jsonl", GameErrorPolicy())
    identities["engine_extension_sha256"] = "rebuilt native bytes"

    append_attempt(ledger, state, attempt(True), {})

    assert json.loads(ledger.path.read_bytes())["identities"] == {
        "engine_extension_sha256": "loaded native bytes"
    }


@pytest.mark.parametrize(
    ("identity_fields", "reason", "matches"),
    [
        ({}, "recorded runtime identities are missing", None),
        ({"engine_extension_sha256": "other"}, "native bytes differ", False),
        ({"engine_recording_source_sha256": "other"}, "engine source differs", False),
    ],
)
def test_ledger_cli_requires_opt_in_for_unverified_runtime(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
    identity_fields: dict[str, str],
    reason: str,
    matches: bool | None,
) -> None:
    row = attempt(True)
    row.actions = [-1]
    entry: dict[str, object] = {"attempt": row.model_dump(mode="json")}
    if identity_fields:
        entry["identities"] = {**runtime_identities(), **identity_fields}
    path = tmp_path / "recorded.jsonl"
    original = json.dumps(entry) + "\n"
    path.write_text(original)
    argv = ["game_errors", str(path), "--attempt", "1", "--worker"]
    monkeypatch.setattr(sys, "argv", argv)
    with pytest.raises(SystemExit) as refused:
        game_errors.main()
    assert refused.value.code == 2
    error = capsys.readouterr().err
    assert reason in error and "--allow-changed-runtime" in error

    argv.append("--allow-changed-runtime")
    game_errors.main()
    replay = json.loads(capsys.readouterr().out)
    assert replay["matches_runtime"] is matches
    assert replay["status"] == "failed"
    assert path.read_bytes() == original.encode()


@pytest.mark.parametrize(
    ("failed", "reason"),
    [(False, "select a failed attempt"), (True, "must be an object")],
)
def test_ledger_cli_refuses_unreplayable_entry(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
    failed: bool,
    reason: str,
) -> None:
    path = tmp_path / "attempts.jsonl"
    entry: dict[str, object] = {"attempt": attempt(failed).model_dump(mode="json")}
    if failed:
        entry["identities"] = []
    path.write_text(json.dumps(entry))
    argv = ["game_errors", str(path), "--attempt", "1", "--worker"]
    monkeypatch.setattr(sys, "argv", [*argv, "--allow-changed-runtime"])
    with pytest.raises(SystemExit) as refused:
        game_errors.main()
    assert refused.value.code == 2
    assert reason in capsys.readouterr().err


@pytest.mark.parametrize("threshold", [0.1, 0.25])
def test_strict_threshold_window_and_restart(tmp_path: Path, threshold: float) -> None:
    policy = GameErrorPolicy(threshold=threshold)
    failures = round(threshold * 100)
    ledger, state = open_ledger(tmp_path / "first.jsonl", policy)
    for index in range(99):
        state = append_attempt(ledger, state, attempt(index < failures, index), {})
    assert state.stop_reason is None
    assert state.error_rate > threshold  # warmup has not settled
    assert state.replacement_samples == state.discarded_samples == failures * 3
    assert state.replacement_debt == 0
    # A resumed run can inherit its oldest attempts from before build capture.
    legacy = tmp_path / "legacy.jsonl"
    with ledger.path.open() as source, legacy.open("w") as dest:
        for line in source:
            entry = json.loads(line)
            entry.pop("identities", None)
            dest.write(json.dumps(entry) + "\n")
    restored, restored_state = open_ledger(
        tmp_path / "second.jsonl", policy, parents=[str(legacy)]
    )
    restored_state = append_attempt(restored, restored_state, attempt(False), {})
    assert restored_state.error_rate == threshold
    assert restored_state.stop_reason is None
    restored_state = append_attempt(
        restored, restored_state, attempt(True), {}
    )  # oldest failure falls out
    assert restored_state.error_rate == threshold
    for _ in range(failures - 1):
        restored_state = append_attempt(restored, restored_state, attempt(True), {})
    assert restored_state.stop_reason is None
    restored_state = append_attempt(restored, restored_state, attempt(True), {})
    assert restored_state.error_rate == (failures + 1) / 100
    assert restored_state.stop_reason == "game_error_rate_exceeded"
    _, final_state = open_ledger(
        tmp_path / "third.jsonl", policy, parents=[str(legacy), str(restored.path)]
    )
    assert final_state == restored_state
    assert final_state.replacement_debt == (failures + 1) * 3
    assert (
        GameErrorState.model_validate_json(final_state.model_dump_json()) == final_state
    )
    with pytest.raises(ValueError, match="warmup"):
        GameErrorPolicy(window=10)


@pytest.mark.parametrize("resource_limit", [False, True])
@pytest.mark.parametrize("seats", ["one", "both"])
def test_quarantine_refills_without_leaking_seats_or_returns(
    tmp_path: Path, seats: Literal["one", "both"], resource_limit: bool
) -> None:
    model = agent()
    policy = GameErrorPolicy(threshold=0.25, recover_capacity=resource_limit)
    ledger, _ = open_ledger(tmp_path / "attempts.jsonl", policy)
    collector = _tolerant_collector(model, ledger, seats=seats)
    scripted = ScriptedFailures(collector, resource_limit=resource_limit)
    collector._env = scripted
    batch = collect(collector, model, 1)
    markers = [scripted.markers[row] for row in batch.observation_selection.inputs]
    assert not any(10 <= marker < 100 for marker in markers)
    assert scripted.steps == [5, 9]
    assert (
        collector.game_error_state.completed == 2
        and collector.game_error_state.crashed == 1
    )
    attempts = [
        GameAttempt.model_validate(json.loads(line)["attempt"])
        for line in ledger.path.read_text().splitlines()
    ]
    (failure,) = [row for row in attempts if row.outcome != "completed"]
    assert failure.outcome == ("resource_limit" if resource_limit else "engine_error")
    assert collector.game_error_state.discarded_samples == (4 if seats == "both" else 2)
    assert collector.stats.learner_transitions == batch.actions.size
    assert int(batch.dones.sum()) == (4 if seats == "both" else 2)
    _, returns = transition_gae(
        torch.from_numpy(batch.rewards),
        torch.zeros_like(torch.from_numpy(batch.values)),
        torch.from_numpy(batch.dones),
        torch.tensor([999.0]),
        1.0,
        1.0,
    )
    assert set(returns.flatten().tolist()) <= {-1, 1}
    assert not any(collector._pending) and not any(collector._streams)
    learner = Learner(model, "cpu", minibatch_rows=collector.num_envs)
    result = update_iteration(
        learner,
        batch,
        Learning(epochs=1, minibatches=1),
        0,
        np.random.default_rng(1),
        iteration=1,
    )
    assert result["rows"] == batch.actions.size
    assert learner.optimizer.state


def test_exact_quota_keeps_learned_rows_and_refills_after_a_capacity_failure(
    tmp_path: Path,
) -> None:
    model = agent()
    policy = GameErrorPolicy(threshold=0.25, recover_capacity=True)
    ledger, _ = open_ledger(tmp_path / "attempts.jsonl", policy)
    collector = _tolerant_collector(model, ledger, seats="one", closure="exact-quota")
    scripted = ScriptedFailures(collector, resource_limit=True)
    collector._env = scripted

    # Stream 1 learns from seat 1: its game pauses at its second decision.
    first = collect(collector, model, 1)
    assert scripted.markers[first.observation_selection.inputs[1]] == 11
    assert not first.next_done[1] and collector.game_error_state.crashed == 0

    # That decision overflows. The learned row stays learned, the pending one goes
    # and the replacement game fills the quota.
    second = collect(collector, model, 1)
    assert second.actions.shape == (1, 2)
    assert scripted.markers[second.observation_selection.inputs[1]] == 111
    assert not second.dones[0, 1]
    failure = GameAttempt.model_validate(
        json.loads(ledger.path.read_text().splitlines()[-1])["attempt"]
    )
    assert failure.outcome == "resource_limit"
    assert (failure.learned_samples, failure.discarded_samples) == (1, 1)
    assert (
        collector.game_error_state.learned_samples,
        collector.game_error_state.discarded_samples,
    ) == (1, 1)
    assert collector.stats.learner_transitions == 4
    assert not any(collector._pending) and not any(collector._streams)
    assert len(collector._game_actions[1]) == 3

    # The replacement game finishes across the boundary with all of its rows valid.
    collect(collector, model, 1)
    attempts = [
        GameAttempt.model_validate(json.loads(line)["attempt"])
        for line in ledger.path.read_text().splitlines()
    ]
    (replacement,) = [
        row for row in attempts if row.stream == 1 and row.outcome == "completed"
    ]
    assert replacement.valid_samples == 2


def test_all_failures_stop_boundedly_and_count_once_per_game(tmp_path: Path) -> None:
    model = agent()
    policy = GameErrorPolicy(window=4, warmup=4)
    ledger, _ = open_ledger(tmp_path / "attempts.jsonl", policy)
    collector = _tolerant_collector(model, ledger)
    scripted = ScriptedFailures(collector, always=True)
    collector._env = scripted
    with pytest.raises(GameErrorLimit):
        collect(collector, model, 1)
    assert (
        collector.game_error_state.attempted == collector.game_error_state.crashed == 4
    )
    assert collector.game_error_state.completed == collector.stats.games == 0
    assert scripted.steps == [8, 8]
    assert not any(collector._pending) and not any(collector._streams)
    assert collector.stats.learner_transitions == 0


@pytest.mark.parametrize("workers", [1, 2])
def test_native_partial_vector_and_replay(workers: int) -> None:
    model = agent()
    collector = open_collector(
        model.observation_space,
        Match(),
        Reward(RewardConfig()),
        num_envs=3,
        opponent_mode="self",
        workers=workers,
        numerics=TorchCollectionSession(device="cpu", seed=0, precision="float32"),
    )
    try:
        _assert_native_failure_replay(collector)
    finally:
        close_collector(collector)


def _assert_native_failure_replay(collector: Collector) -> None:
    collector._env.step_isolated_into_buffers([0, -1, 0], [True] * 3)
    infos = collector._env.get_last_info()
    assert "game_error" not in infos[0] and "game_error" not in infos[2]
    assert infos[1]["game_error_class"] == "AgentError"
    row = GameAttempt(
        stream=1,
        seed=1,
        seat=0,
        matchup=MatchConfig(),
        outcome="engine_error",
        actions=[-1],
        error_class=infos[1]["game_error_class"],
        error=infos[1]["game_error"],
        frame_json=infos[1]["game_error_frame"],
    )
    replay = replay_attempt(row)
    assert replay["status"] == "failed" and replay["at_retained_failure"]
    assert replay["matches_binding"] and replay["matches_error"]
    # Vector execution retains additional post-error native diagnostics. Scalar
    # replay must reproduce the rejection and frame without discarding that evidence.
    assert row.error is not None
    message, separator, diagnostic = row.error.partition("; native_failure=")
    assert replay["error"] == message
    assert separator
    native = json.loads(diagnostic)
    assert native["seed"] == row.seed
    assert native["failed_action_index"] == row.actions[-1]
    assert native["post_error_state"] is not None
    assert replay["frame"] == row.frame_json
    healthy = np.array([0, 2])
    advanced = _retain_obs_rows(collector, healthy)
    collector._env.load_slots_into_buffers([managym.SlotLoad.fresh(1)])
    assert collector._env.current_game_seeds() == [0, 4, 2]
    current = _retain_obs_rows(collector, healthy)
    assert (
        current.inputs[0].batch.handle.tables()
        == advanced.inputs[0].batch.handle.tables()
    )


@pytest.mark.parametrize(
    "variant",
    [
        "matching",
        "wrong_frame",
        "different_error",
        "different_class",
        "suffix",
        "missing",
        "prefix",
    ],
)
def test_original_failure_is_immutable_and_cli_replays(
    tmp_path: Path, variant: str
) -> None:
    policy = GameErrorPolicy()
    ledger, state = open_ledger(tmp_path / "attempts.jsonl", policy)
    row = attempt(True)
    row.actions = [-1]
    env = managym.Env(seed=row.seed, skip_trivial=True)
    env.reset(Match(row.matchup).to_rust())
    row.frame_json = env.semantic_decision_frame_json()
    with pytest.raises(managym.AgentError) as failure:
        env.step(-1)
    row.error_class = type(failure.value).__name__
    row.error = str(failure.value)
    if variant == "wrong_frame":
        row.frame_json = "{}"
    elif variant == "different_error":
        row.error = "another rejection"
    elif variant == "different_class":
        row.error_class = "PanicException"
    elif variant == "suffix":
        row.error += '; native_failure={"post_error_state":"retained"}'
    elif variant == "missing":
        row.frame_json = row.error_class = row.error = None
    elif variant == "prefix":
        row.actions.append(0)
    state = append_attempt(ledger, state, row, {})
    allowance = state.model_dump()
    replay = replay_receipt(ledger.path)
    assert replay["original_outcome"] == row.outcome
    assert replay["status"] == (
        "binding_mismatch" if variant == "wrong_frame" else "failed"
    )
    assert replay["at_retained_failure"] == (variant not in {"wrong_frame", "prefix"})
    assert replay["matches_binding"] is (
        None if variant in {"missing", "prefix"} else variant != "wrong_frame"
    )
    assert replay["matches_error"] is (
        None
        if variant in {"missing", "wrong_frame"}
        else variant not in {"different_error", "different_class"}
    )
    assert state.model_dump() == allowance
    _, inherited_state = open_ledger(
        tmp_path / "child.jsonl", policy, parents=[str(ledger.path)]
    )
    assert inherited_state.model_dump() == allowance


@pytest.mark.parametrize("resource_limit", [False, True])
def test_later_crash_preserves_previous_complete_games(
    tmp_path: Path, resource_limit: bool
) -> None:
    model = agent()
    ledger, _ = open_ledger(
        tmp_path / "attempts.jsonl", GameErrorPolicy(recover_capacity=resource_limit)
    )
    collector = _tolerant_collector(model, ledger)
    collector._env = ScriptedFailures(
        collector, failure_generation=1, resource_limit=resource_limit
    )
    batch = collect(collector, model, 7)
    markers = {
        collector._env.markers[row] for row in batch.observation_selection.inputs
    }
    assert markers == set(range(5)) | set(range(10, 15)) | set(range(100, 105)) | set(
        range(210, 215)
    )
    assert collector.game_error_state.completed == 4
    assert collector.game_error_state.crashed == 1
    assert batch.actions.size == collector.stats.learner_transitions == 20
    assert int(batch.dones.sum()) == 8


def test_deadline_retains_incomplete_games_without_regather(tmp_path: Path) -> None:
    """MTG-181 seed 18102: the deadline cut off every stream mid-game."""
    model = agent()
    policy = GameErrorPolicy(window=2, warmup=2)
    ledger, _ = open_ledger(tmp_path / "attempts.jsonl", policy)
    collector = _tolerant_collector(model, ledger)
    scripted = ScriptedFailures(collector)
    collector._env = scripted
    checks = 0

    def deadline() -> None:
        nonlocal checks
        checks += 1
        if checks == 3:
            raise TimeoutError("original allocation deadline")

    with pytest.raises(TimeoutError, match="original allocation"):
        collect(collector, model, 1, check=deadline)
    assert (
        collector.game_error_state.completed == collector.game_error_state.crashed == 0
    )
    assert (
        collector.game_error_state.attempted
        == collector.game_error_state.abandoned
        == 2
    )
    assert (
        collector.game_error_state.abandoned_samples == 4
        and collector.game_error_state.discarded_samples == 0
    )
    assert (
        collector.game_error_state.window == []
        and collector.game_error_state.stop_reason is None
    )
    assert scripted.steps == [2, 2] and scripted.generation == [0, 0]
    receipts = [json.loads(line) for line in ledger.path.read_text().splitlines()]
    assert all(row["attempt"]["outcome"] == "deadline" for row in receipts)
    assert not any(collector._pending) and not any(collector._streams)
    _, restored_state = open_ledger(
        tmp_path / "resumed.jsonl", policy, parents=[str(ledger.path)]
    )
    assert restored_state == collector.game_error_state


def test_deadline_after_real_crashes_counts_only_the_crashes(tmp_path: Path) -> None:
    model = agent()
    policy = GameErrorPolicy(window=4, warmup=4)
    ledger, _ = open_ledger(tmp_path / "attempts.jsonl", policy)
    collector = _tolerant_collector(model, ledger)
    scripted = ScriptedFailures(collector, always=True)
    collector._env = scripted
    checks = 0

    def deadline() -> None:
        nonlocal checks
        checks += 1
        if checks == 7:
            raise TimeoutError("collector exceeded training deadline")

    # Each stream crashes at its fourth step; the deadline lands two steps
    # into both replacement games, before the window reaches its warmup.
    with pytest.raises(TimeoutError):
        collect(collector, model, 1, check=deadline)
    assert scripted.steps == [6, 6]
    assert (
        collector.game_error_state.crashed == 2
        and collector.game_error_state.abandoned == 2
    )
    assert collector.game_error_state.window == [True, True]
    assert collector.game_error_state.stop_reason is None
    outcomes = [
        json.loads(line)["attempt"]["outcome"]
        for line in ledger.path.read_text().splitlines()
    ]
    assert outcomes == ["engine_error", "engine_error", "deadline", "deadline"]
    # Two further real crashes complete warmup and exceed the threshold.
    state = collector.game_error_state
    state = append_attempt(ledger, state, attempt(True), {})
    state = append_attempt(ledger, state, attempt(True), {})
    assert state.stop_reason == "game_error_rate_exceeded"


def test_cancellation_settles_games_as_abandoned(tmp_path: Path) -> None:
    model = agent()
    ledger, _ = open_ledger(
        tmp_path / "attempts.jsonl", GameErrorPolicy(window=2, warmup=2)
    )
    collector = _tolerant_collector(model, ledger)
    collector._env = ScriptedFailures(collector)
    checks = 0

    def cancel() -> None:
        nonlocal checks
        checks += 1
        if checks == 3:
            raise RuntimeError("training cancelled by launcher")

    with pytest.raises(RuntimeError, match="cancelled"):
        collect(collector, model, 1, check=cancel)
    assert (
        collector.game_error_state.abandoned == 2
        and collector.game_error_state.crashed == 0
    )
    assert collector.game_error_state.stop_reason is None
    assert all(
        json.loads(line)["attempt"]["outcome"] == "abandoned"
        for line in ledger.path.read_text().splitlines()
    )


def test_action_limit_is_a_failed_attempt_and_bounded(tmp_path: Path) -> None:
    model = agent()
    policy = GameErrorPolicy(window=2, warmup=2, max_game_actions=2)
    ledger, _ = open_ledger(tmp_path / "attempts.jsonl", policy)
    collector = _tolerant_collector(model, ledger)
    collector._env = ScriptedFailures(collector)
    with pytest.raises(GameErrorLimit):
        collect(collector, model, 1)
    assert (
        collector.game_error_state.completed == 0
        and collector.game_error_state.crashed == 2
    )
    assert all(
        json.loads(line)["attempt"]["outcome"] == "action_limit"
        for line in ledger.path.read_text().splitlines()
    )


def test_truncation_is_not_a_completed_game_or_a_second_reset(tmp_path: Path) -> None:
    class TruncatedGames(ScriptedFailures):
        def step_isolated_into_buffers(
            self, actions: list[int], active: list[bool]
        ) -> None:
            super().step_isolated_into_buffers(actions, active)
            if "game_error" in self.infos[1]:
                self.infos[1] = {}
                self.buffers["truncated"][1] = 1

    model = agent()
    ledger, _ = open_ledger(tmp_path / "attempts.jsonl", GameErrorPolicy())
    collector = _tolerant_collector(model, ledger)
    scripted = TruncatedGames(collector)
    collector._env = scripted
    batch = collect(collector, model, 1)
    assert collector.game_error_state.completed == collector.stats.games == 2
    assert collector.game_error_state.crashed == collector.stats.truncations == 1
    assert scripted.generation == [0, 1]
    assert batch.actions.size == 10 and int(batch.dones.sum()) == 4


def test_open_ledger_ignores_unterminated_eof_tail_and_rejects_newline_corruption(
    tmp_path: Path,
) -> None:
    policy = GameErrorPolicy(window=4, warmup=4)
    first, state = open_ledger(tmp_path / "0000.jsonl", policy)
    state = append_attempt(first, state, attempt(False, 0), {})
    state = append_attempt(first, state, attempt(True, 1), {})
    with first.path.open("a") as stream:
        stream.write('{"attempt": {"outcome": "completed", "secon')
    _, restored = open_ledger(
        tmp_path / "0001.jsonl", policy, parents=[str(first.path)]
    )
    assert restored == state

    corrupted = tmp_path / "corrupted.jsonl"
    corrupted.write_text(first.path.read_text() + "\n")
    with pytest.raises(json.JSONDecodeError):
        open_ledger(tmp_path / "0002.jsonl", policy, parents=[str(corrupted)])
