"""Failure coordinates select whole decisions without retaining neighboring games."""

from collections.abc import Iterator
from functools import partial

import numpy as np
import pytest
import torch

from manabot.backends.torch.collection import CollectionError, CollectionSession
from manabot.backends.torch.learner import Learner
from manabot.backends.torch.rl import NumericalError
from manabot.backends.torch.rollout import check_packed
from manabot.backends.torch.scene_policy import ScenePolicy
from manabot.backends.torch.state import IncidentCapture, capture_incident
from manabot.env.match import Match, Reward
from manabot.infra.config import RewardConfig
from manabot.policy.rows import PackedInputs, PolicyRows
from manabot.training.rollout.actions import PackedActions
from manabot.training.rollout.collection import (
    Collector,
    RolloutBatch,
    close_collector,
    open_collector,
)
from manabot.training.state.incidents import EVIDENCE_BYTES
from manabot.verify.text_observation import priority_root
from managym._managym import _policy_input


@pytest.fixture
def capture() -> Iterator[partial[IncidentCapture]]:
    agent = ScenePolicy(16, 2, depth=1)
    collector: Collector = open_collector(
        agent.observation_space,
        Match(),
        Reward(RewardConfig()),
        num_envs=2,
        learning_seats="one",
        batch_closure="exact-quota",
        opponent_mode="self",
        numerics=CollectionSession(device="cpu", seed=9),
    )
    try:
        yield partial(
            capture_incident,
            learner=Learner(agent, "cpu", minibatch_rows=4),
            collector=collector,
            ema=None,
            rng=np.random.default_rng(9),
            max_rows=1,
            evidence_bytes=EVIDENCE_BYTES,
        )
    finally:
        close_collector(collector)


def rollout(rows: PolicyRows, tail: PolicyRows) -> RolloutBatch:
    counts = rows.action_counts
    legal = np.arange(rows.action_capacity) < counts[:, None]
    logs = np.where(legal, -np.log(counts[:, None]), -np.inf).astype(np.float32)
    shape = (len(rows) // 2, 2)
    return RolloutBatch(
        observation_selection=rows,
        actions=np.zeros(shape, np.int64),
        logprobs=logs[:, 0].reshape(shape),
        rewards=np.zeros(shape, np.float32),
        dones=np.zeros(shape, bool),
        values=np.arange(len(rows), dtype=np.float32).reshape(shape),
        next_obs=tail,
        next_done=np.zeros(2, bool),
        action_data=PackedActions.pack(rows, logs, validator=CollectionSession),
    )


def saved_tables(captured: IncidentCapture, group: str) -> dict[str, bytes]:
    prefix = f"{group}/0/"
    return {
        name.removeprefix(prefix): value.numpy().tobytes()
        for name, value in captured.evidence.items()
        if name.startswith(prefix)
    }


@pytest.mark.parametrize("card_frames", [False, True])
def test_late_behavior_error_keeps_only_referenced_programs(
    capture: partial[IncidentCapture], card_frames: bool
) -> None:
    unused, first, second = [
        _policy_input(priority_root((spell,), (land, land)), card_frames=card_frames)
        for spell, land in (
            ("Gray Ogre", "Mountain"),
            ("Opt", "Island"),
            ("Unsummon", "Island"),
        )
    ]
    owner = PackedInputs.from_inputs([unused, first, second, unused])
    rows = PolicyRows((owner.row(0),) * 35 + (owner.row(2),), 64)
    tail = PolicyRows((owner.row(0), owner.row(1)), 64)
    batch = rollout(rows, tail)
    batch.logprobs[-1, 1] -= 1
    with pytest.raises(NumericalError, match="selected_log_mismatch") as caught:
        check_packed(
            batch.action_data,
            batch.actions,
            batch.logprobs,
            action_counts=rows.action_counts,
        )
    captured = capture(caught.value, batch=batch)
    assert not captured.full_batch_captured
    evidence = captured.evidence
    assert evidence["row_indexes"].tolist() == [3]
    assert evidence["minibatch_indexes"].tolist() == [35]
    assert evidence["batch_row_indexes"].tolist() == [35]
    assert evidence["batch/values"].tolist() == [35]
    assert evidence["next_row_indexes"].tolist() == [1]
    assert evidence["failed"].tolist() == [True]
    assert (
        saved_tables(captured, "observation")
        == PolicyRows.from_input(second, 64).tables()
    )
    assert (
        saved_tables(captured, "next_observation")
        == PolicyRows.from_input(first, 64).tables()
    )
    assert all(t.untyped_storage().nbytes() == t.nbytes for t in evidence.values())

    # One byte short must never leave a fragment that looks like a full input.
    total = sum(t.nbytes for t in evidence.values())
    for budget in (1, total - 1):
        small = capture(caught.value, batch=batch, evidence_bytes=budget)
        assert not small.full_batch_captured
        assert not small.shapes["policy_inputs"]["complete"]
        assert small.shapes["policy_inputs"]["required_bytes"] > 1
        assert small.shapes["batch_layout"]["selected_flat_indexes"] == [35]
        assert not any("observation/" in key for key in small.evidence)
        assert sum(t.nbytes for t in small.evidence.values()) <= budget


def test_shuffled_failure_follows_its_seat_to_the_frozen_cut(
    capture: partial[IncidentCapture],
) -> None:
    item = _policy_input(priority_root(("Opt",), ("Island",)))
    row = PackedInputs.from_inputs([item]).row(0)
    batch = rollout(PolicyRows((row,) * 8, 64), PolicyRows((row,) * 2, 64))
    batch = batch.as_trajectories()
    error = NumericalError(
        "nonfinite_legal_logits",
        {
            "minibatch_indexes": torch.tensor([6, 1, 7]),
            "valid": torch.ones(3, 2, dtype=torch.bool),
            "failed": torch.tensor([[False, False], [False, True], [False, False]]),
        },
    )
    captured = capture(error, batch=batch)
    assert captured.evidence["batch_row_indexes"].tolist() == [1]
    assert captured.evidence["failed"].tolist() == [[False, True]]
    assert captured.evidence["next_row_indexes"].tolist() == [0]
    assert captured.evidence["batch/values"].tolist() == [2]

    bootstrap = NumericalError(
        "nonfinite_bootstrap", {"failed": torch.tensor([[False], [True]])}
    )
    captured = capture(bootstrap, batch=batch)
    assert captured.evidence["batch_row_indexes"].tolist() == [7]
    assert captured.evidence["next_row_indexes"].tolist() == [1]

    late = NumericalError(
        "nonfinite_rewards", {"failed": torch.arange(8).reshape(8, 1) == 7}
    )
    captured = capture(late, batch=batch)
    assert captured.evidence["batch_row_indexes"].tolist() == [7]


def test_full_batch_requires_every_decision_and_bootstrap_table(
    capture: partial[IncidentCapture],
) -> None:
    item = _policy_input(priority_root(("Opt",), ("Island",)))
    row = PackedInputs.from_inputs([item]).row(0)
    pair = PolicyRows((row, row), 64)
    batch = rollout(pair, pair)
    error = NumericalError("nonfinite_objective", {"failed": torch.tensor(True)})
    full = capture(error, batch=batch, max_rows=2)
    assert full.full_batch_captured
    assert full.evidence["batch_row_indexes"].tolist() == [0, 1]
    assert full.evidence["next_row_indexes"].tolist() == [0, 1]
    total = sum(t.nbytes for t in full.evidence.values())
    small = capture(error, batch=batch, max_rows=2, evidence_bytes=total - 1)
    assert not small.full_batch_captured
    assert not small.shapes["policy_inputs"]["complete"]


def test_collection_incident_without_a_rollout(
    capture: partial[IncidentCapture],
) -> None:
    first = _policy_input(priority_root(("Opt",), ("Island",)))
    last = _policy_input(priority_root(("Gray Ogre",), ("Mountain",)))
    owner = PackedInputs.from_inputs([first, last])
    error = NumericalError(
        "nonfinite_collection_values",
        {
            "valid": torch.ones(2, 1, dtype=torch.bool),
            "failed": torch.tensor([[False], [True]]),
        },
    )
    rows = PolicyRows((owner.row(0), owner.row(1)), 64)
    captured = capture(CollectionError(error, rows), batch=None)
    assert not captured.full_batch_captured
    assert captured.evidence["row_indexes"].tolist() == [1]
    assert (
        saved_tables(captured, "observation")
        == PolicyRows.from_input(last, 64).tables()
    )
