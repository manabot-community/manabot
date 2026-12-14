"""Collected rollout rows survive transport from an independent worker."""

from __future__ import annotations

import copy
from dataclasses import fields, replace
import multiprocessing as mp
from multiprocessing.connection import Connection
from multiprocessing.queues import Queue
import pickle

import numpy as np
import pytest
import torch

from manabot.backends.torch.arrays import array_fields
from manabot.backends.torch.collection import CollectionSession
from manabot.backends.torch.rl import NumericalError
import manabot.backends.torch.rollout as torch_rollout
from manabot.backends.torch.scene_policy import ScenePolicy
from manabot.env.decision_settings import DecisionSettings
from manabot.env.match import Match, Reward
from manabot.infra.config import MatchConfig, RewardConfig
from manabot.policy.returns import transition_gae
from manabot.policy.rows import ACTION_TYPE_DIM, PolicyRows, PolicySpace
from manabot.sim.child import ChildProcess
from manabot.training.rollout.actions import PackedActions
from manabot.training.rollout.collection import (
    RolloutBatch,
    TrajectorySpan,
    close_collector,
    collect,
    collect_pair,
    open_collector,
    trajectory_boundaries,
)
from manabot.training.updates.targets import grouped_roots


def collected_game(paired: bool, seed: int = 17) -> tuple[ScenePolicy, RolloutBatch]:
    torch.set_num_threads(1)
    torch.manual_seed(71)
    space = PolicySpace(DecisionSettings(max_actions=64))
    agent = ScenePolicy(16, 2, depth=1, space=space)
    deck = {"Mountain": 8, "Raging Goblin": 8}
    collector = open_collector(
        space,
        Match(MatchConfig(hero_deck=deck, villain_deck=deck)),
        Reward(RewardConfig()),
        num_envs=1,
        seed=seed,
        games_per_stream=1,
        opponent_mode="learning" if paired else "self",
        opponent_agent=ScenePolicy(16, 2, depth=1, space=space) if paired else None,
        numerics=CollectionSession(device="cpu", seed=seed, precision="float32"),
    )
    try:
        batch = (
            collect_pair(collector, agent, 1)[0]
            if paired
            else collect(collector, agent, 1)
        )
        return agent, batch
    finally:
        close_collector(collector)


def send_game(queue: Queue[RolloutBatch], paired: bool) -> None:
    _, batch = collected_game(paired)
    queue.put(batch)


def receive_worker_game(connection: Connection, paired: bool) -> None:
    # Start the consumer's spawn pool from a clean entry point, independent of pytest's main.
    ctx = mp.get_context("spawn")
    queue = ctx.Queue()
    worker = ctx.Process(target=send_game, args=(queue, paired))
    worker.start()
    try:
        connection.send(queue.get(timeout=90))
        worker.join(10)
        assert worker.exitcode == 0
    finally:
        if worker.is_alive():
            worker.kill()
        worker.join()
        queue.close()
        queue.join_thread()


def assert_same_inputs(
    agent: ScenePolicy, first: PolicyRows, second: PolicyRows
) -> None:
    a = array_fields(agent.prepare(first), np.ndarray)
    b = array_fields(agent.prepare(second), np.ndarray)
    assert a.keys() == b.keys()
    for name in a:
        np.testing.assert_array_equal(a[name], b[name], err_msg=name)


@pytest.mark.parametrize("paired", [False, True])
def test_worker_queue_preserves_learner_rows(paired: bool) -> None:
    child = ChildProcess(
        "tests.training.test_rollout_transport:receive_worker_game", (paired,)
    )
    try:
        agent, original = collected_game(paired)
        assert child.connection.poll(120), "worker did not return a rollout"
        received = child.connection.recv()
        child.join(15)
        assert child.exitcode == 0
    finally:
        child.close()
    for other in (received, copy.deepcopy(original)):
        assert isinstance(other, RolloutBatch)
        for f in fields(original):
            value = getattr(original, f.name)
            if isinstance(value, np.ndarray):
                np.testing.assert_array_equal(
                    getattr(other, f.name), value, err_msg=f.name
                )
        np.testing.assert_array_equal(
            other.observation_selection.action_counts,
            original.observation_selection.action_counts,
        )
        assert other.observation_selection.seats == original.observation_selection.seats
        assert other.dones[-1, 0] and not len(other.next_obs)
        if paired:
            assert set(other.observation_selection.seats) == {0}
        for start in range(0, original.actions.size, 8):
            indexes = np.arange(start, min(start + 8, original.actions.size))
            a, b = original.observations(indexes), other.observations(indexes)
            np.testing.assert_array_equal(a.log_probabilities, b.log_probabilities)
            assert_same_inputs(agent, a.observation, b.observation)

    joined = RolloutBatch.concatenate([original, received])
    boundary = original.actions.size
    crossing = joined.observations(np.array([boundary - 1, boundary]))
    expected = original.observations(np.array([boundary - 1, 0]))
    np.testing.assert_array_equal(
        crossing.log_probabilities, expected.log_probabilities
    )
    assert_same_inputs(agent, crossing.observation, expected.observation)
    first, second = original.as_trajectories(), received.as_trajectories()
    unified = RolloutBatch.concatenate([first, second])
    mixed = RolloutBatch.concatenate([original, second])
    assert mixed.trajectory_spans == unified.trajectory_spans
    assert_worker_rows(agent, mixed, (original, second))
    assert unified.trajectories is not None
    assert unified.trajectory_spans[-1].stop == unified.actions.size
    assert unified.observation_selection is not None
    assert joined.observation_selection is not None
    assert unified.observation_selection.inputs == joined.observation_selection.inputs
    assert unified.next_done.size == 0
    assert unified.as_trajectories() is unified


def test_transport_shares_native_tables_and_drops_cached_views() -> None:
    _, game = collected_game(False)
    selected = game.observation_selection.select(np.array([0, 1, 0]))
    assert len(selected.action_metadata) == 3
    first, second = pickle.loads(pickle.dumps((selected, selected.select(slice(0, 1)))))
    assert "action_metadata" not in vars(first)
    assert first.inputs[0].batch is first.inputs[2].batch is second.inputs[0].batch
    assert not first.inputs[0].nodes.flags.writeable
    assert (
        first.inputs[0].batch.handle.tables()
        == selected.inputs[0].batch.handle.tables()
    )


@pytest.fixture(scope="module")
def workers() -> tuple[ScenePolicy, RolloutBatch, RolloutBatch]:
    agent, first = collected_game(True)
    _, second = collected_game(True, seed=19)
    return agent, first, pickle.loads(pickle.dumps(second))


def assert_worker_rows(
    agent: ScenePolicy, merged: RolloutBatch, workers: tuple[RolloutBatch, ...]
) -> None:
    offset = 0
    for worker in workers:
        count = worker.actions.size
        for name in (
            "actions",
            "dones",
            "rewards",
            "logprobs",
            "values",
            "outcome_probabilities",
        ):
            value = getattr(worker, name)
            if value is not None:
                np.testing.assert_array_equal(
                    getattr(merged, name)[offset : offset + count], value
                )
        for start in range(0, count, 16):
            indexes = np.arange(start, min(start + 16, count))
            original = worker.observations(indexes)
            joined = merged.observations(indexes + offset)
            np.testing.assert_array_equal(
                joined.log_probabilities, original.log_probabilities
            )
            assert_same_inputs(agent, joined.observation, original.observation)
        offset += count
    assert merged.actions.shape == (offset, 1)


def test_concatenate_complete_games(
    workers: tuple[ScenePolicy, RolloutBatch, RolloutBatch],
) -> None:
    agent, first, second = workers
    # A paired batch retains only this learner's decisions, in trajectory order.
    selection = first.observation_selection
    assert len(selection.inputs) == first.actions.size
    assert RolloutBatch.concatenate([first]) is first
    merged = RolloutBatch.concatenate([first, second])
    assert isinstance(merged.observation_selection, PolicyRows)
    assert (
        merged.observation_selection.inputs
        == first.observation_selection.inputs + second.observation_selection.inputs
    )
    assert not len(merged.next_obs) and not len(merged.next_done)
    assert len(merged.trajectory_spans) == len(first.trajectory_spans) + len(
        second.trajectory_spans
    )
    assert_worker_rows(agent, merged, (first, second))


def test_rectangular_batch_view_preserves_seats_and_bootstrap_credit() -> None:
    torch.set_num_threads(1)
    space = PolicySpace(DecisionSettings(max_actions=64))
    agent = ScenePolicy(16, 2, depth=1, space=space)
    deck = {"Mountain": 8, "Raging Goblin": 8}
    collector = open_collector(
        space,
        Match(MatchConfig(hero_deck=deck, villain_deck=deck)),
        Reward(RewardConfig()),
        num_envs=2,
        seed=17,
        learning_seats="one",
        batch_closure="exact-quota",
        opponent_mode="self",
        numerics=CollectionSession(device="cpu", seed=17, precision="float32"),
    )
    try:
        rectangular = collect(collector, agent, 2)
    finally:
        close_collector(collector)
    assert rectangular.actions.shape == (2, 2)
    assert not rectangular.next_done.any()
    with pytest.raises(ValueError, match=r"as_trajectories\(\)"):
        _ = rectangular.trajectory_spans

    for value in (rectangular, rectangular.action_data):
        assert repr(value)
        assert replace(value) is not value
        assert value == value

    indexes = np.arange(rectangular.actions.size)
    time_major = rectangular.observation_selection
    policy = rectangular.observations(indexes)
    assert isinstance(policy.observation, PolicyRows)
    assert time_major.inputs == policy.observation.inputs
    assert time_major.seats == (0, 1, 0, 1)
    actions = rectangular.actions.ravel()
    assert (actions < time_major.action_counts).all()
    np.testing.assert_array_equal(
        policy.log_probabilities[indexes, actions], rectangular.logprobs.ravel()
    )

    rectangular.check_behavior(torch_rollout)
    action_data = replace(
        rectangular.action_data,
        log_probabilities=rectangular.action_data.log_probabilities.copy(),
    )
    action_data.log_probabilities[0] = -np.inf
    with pytest.raises(NumericalError, match="nonfinite_behavior_logs"):
        replace(rectangular, action_data=action_data).check_behavior(torch_rollout)

    flat = rectangular.as_trajectories()
    assert flat.trajectories == (TrajectorySpan(0, 2, 0, 0), TrajectorySpan(2, 4, 1, 1))
    selection = flat.observation_selection
    assert selection.seats == (0, 0, 1, 1)
    order = np.array([0, 2, 1, 3])
    expected = rectangular.observations(order)
    np.testing.assert_array_equal(
        flat.actions[:, 0], rectangular.actions.ravel()[order]
    )
    expected_types = rectangular.selected_action_types(ACTION_TYPE_DIM)
    np.testing.assert_array_equal(
        flat.selected_action_types(ACTION_TYPE_DIM)[:, 0], expected_types.ravel()[order]
    )
    np.testing.assert_array_equal(
        flat.observations(np.arange(4)).log_probabilities, expected.log_probabilities
    )
    assert_same_inputs(agent, selection, expected.observation)
    tail = np.array([0.4, -0.2], np.float32)
    advantages, _ = transition_gae(
        rectangular.rewards,
        rectangular.values,
        trajectory_boundaries(rectangular),
        tail,
        0.99,
        0.95,
    )
    packed_advantages, _ = transition_gae(
        flat.rewards,
        flat.values,
        trajectory_boundaries(flat),
        tail,
        0.99,
        0.95,
    )
    np.testing.assert_array_equal(packed_advantages[:, 0], advantages.ravel()[order])

    # When column zero ends, the second column's viewer becomes bootstrap zero.
    dones = rectangular.dones.copy()
    dones[-1, 0] = True
    mixed = replace(rectangular, dones=dones, next_done=dones[-1]).as_trajectories()
    assert mixed.trajectory_spans == (
        TrajectorySpan(0, 2, 0),
        TrajectorySpan(2, 4, 1, 0),
    )
    assert_same_inputs(
        agent, mixed.next_obs, rectangular.next_obs.select(np.array([1]))
    )


def snapshot_part(batch: RolloutBatch, snapshot: int, cut: bool) -> RolloutBatch:
    # Two sibling roots and one fresh trajectory. Retain real collected input,
    # action support for each decision and for the frozen viewer.
    indexes = np.arange(3)
    shape = (3, 1)
    return RolloutBatch(
        observation_selection=batch.observation_selection.select(indexes),
        actions=batch.actions[indexes],
        logprobs=batch.logprobs[indexes],
        rewards=batch.rewards[indexes],
        values=batch.values[indexes],
        dones=np.array([[True], [not cut], [True]]),
        action_data=PackedActions.concatenate(
            [batch.action_data.row(i) for i in indexes]
        ),
        next_obs=batch.observation_selection.select(indexes[1:2])
        if cut
        else batch.observation_selection.select(slice(0, 0)),
        next_done=np.zeros(int(cut), bool),
        trajectories=(
            TrajectorySpan(0, 1, 0),
            TrajectorySpan(1, 2, 0, 0 if cut else None),
            TrajectorySpan(2, 3, 1),
        ),
        branch_group_id=np.array([[4], [4], [-1]], np.int64),
        snapshot_id=np.array([[snapshot], [snapshot], [-1]], np.int64),
        episode_source=np.array([[1], [1], [0]], np.int8),
        is_root_decision=np.array([[True], [True], [False]]),
        sample_weight=np.ones(shape, np.float32),
    )


def test_concatenate_snapshot_trajectories(
    workers: tuple[ScenePolicy, RolloutBatch, RolloutBatch],
) -> None:
    agent, first, second = workers
    a, ended, b = (
        snapshot_part(first, 21, True),
        snapshot_part(second, 22, False),
        snapshot_part(second, 23, True),
    )
    parts = (a, ended, b)
    merged = RolloutBatch.concatenate(parts)
    assert_worker_rows(agent, merged, parts)
    np.testing.assert_array_equal(merged.next_done, [False, False])
    assert isinstance(merged.next_obs, PolicyRows)
    for i, worker in enumerate((a, b)):
        assert_same_inputs(
            agent, merged.next_obs.select(np.array([i])), worker.next_obs
        )
    assert merged.bootstrap_indexes().ravel().tolist() == [
        -1,
        0,
        -1,
        -1,
        -1,
        -1,
        -1,
        1,
        -1,
    ]
    assert grouped_roots(merged) == [
        [0, 1],
        [3, 4],
        [6, 7],
    ]
    assert merged.branch_group_id.ravel().tolist() == [4, 4, -1, 9, 9, -1, 14, 14, -1]
    assert b.branch_group_id.ravel().tolist() == [4, 4, -1]
    terminal = RolloutBatch.concatenate([ended, ended])
    assert not len(terminal.next_done) and not terminal.next_obs.inputs


def test_incompatible_worker_batches(
    workers: tuple[ScenePolicy, RolloutBatch, RolloutBatch],
) -> None:
    _, a, b = workers
    for concatenate in (
        PackedActions.concatenate,
        PolicyRows.concatenate,
        RolloutBatch.concatenate,
    ):
        with pytest.raises(ValueError, match="empty"):
            concatenate([])
    with pytest.raises(ValueError, match="observation_selection"):
        replace(a, actions=np.tile(a.actions, (1, 2)), dones=np.tile(a.dones, (1, 2)))
    with pytest.raises(ValueError, match="terminal"):
        replace(a, dones=np.zeros_like(a.dones))
    with pytest.raises(ValueError, match="bootstrap"):
        replace(a, next_done=np.array([False]))
    with pytest.raises(ValueError, match="sample_weight"):
        RolloutBatch.concatenate([a, replace(b, sample_weight=np.ones_like(b.values))])
    selection = a.observation_selection
    with pytest.raises(ValueError, match="action capacities"):
        PolicyRows.concatenate([selection, replace(selection, action_capacity=1)])
    with pytest.raises(ValueError, match="incompatible"):
        PackedActions.concatenate(
            [a.action_data, replace(a.action_data, capacity=a.action_data.capacity + 1)]
        )
