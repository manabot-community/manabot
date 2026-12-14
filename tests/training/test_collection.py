"""Tests for the seat-routed net-opponent training path (exp-11 / C8)."""

from collections.abc import Mapping
from unittest.mock import Mock

import numpy as np
import pytest
import torch

from manabot.backends.torch import policy as torch_policy
from manabot.backends.torch.collection import (
    CollectionSession as TorchCollectionSession,
)
from manabot.backends.torch.rollout import AdmittedRollout
from manabot.backends.torch.scene_policy import ScenePolicy
from manabot.env import target_practice
from manabot.env.env import Env
from manabot.env.match import Match, Reward
from manabot.infra.config import (
    MatchConfig,
    RewardConfig,
)
from manabot.infra.profiler import Profiler
from manabot.policy.prepare import Prepared
from manabot.policy.rows import PolicyRows, PolicySpace
from manabot.training.rollout.collection import (
    Collector,
    RolloutBatch,
    _retain_obs_rows,
    close_collector,
    collect,
    collect_pair,
    open_collector,
)
from manabot.verify.games import INTERACTIVE_DECK
import managym


def live_observations(collector: Collector) -> PolicyRows:
    return _retain_obs_rows(collector, np.arange(collector.num_envs))


def _make_collector(
    opponent_mode: str,
    opponent_agent: ScenePolicy | None = None,
    num_envs: int = 4,
    seed: int = 7,
) -> Collector:
    obs_space = PolicySpace()
    match = Match(
        MatchConfig(
            hero="hero",
            villain="villain",
            hero_deck=INTERACTIVE_DECK,
            villain_deck=INTERACTIVE_DECK,
        )
    )
    reward = Reward(RewardConfig())
    return open_collector(
        obs_space,
        match,
        reward,
        num_envs=num_envs,
        seed=seed,
        opponent_mode=opponent_mode,
        learning_seats="one",
        batch_closure="exact-quota",
        opponent_agent=opponent_agent,
        numerics=TorchCollectionSession(device="cpu", seed=seed, precision="float32"),
    )


def _make_agent():
    return ScenePolicy(16, 2, depth=1)


def test_collection_borrows_whole_groups_and_chunk_views(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    agent = _make_agent()
    collector = _make_collector("self", num_envs=3)
    try:
        group = live_observations(collector)
    finally:
        close_collector(collector)
    session = TorchCollectionSession(device="cpu", seed=7)
    with session.scope(agent) as scope:
        prepare = scope._prepare
        widths = []

        def check_borrow(rows: PolicyRows) -> Prepared[torch.Tensor]:
            # Chunks reference the group's native rows; nothing is copied.
            assert set(rows.inputs) <= set(group.inputs)
            widths.append(len(rows.inputs))
            if widths[-1] == 3:
                assert rows is group
            return prepare(rows)

        monkeypatch.setattr(scope, "_prepare", check_borrow)
        scope.sample(group, Profiler())
        scope.sample(group, Profiler(), execution_rows=2)
    assert widths == [3, 2, 1]


def _check_batch(batch: RolloutBatch, num_steps: int, num_envs: int) -> None:
    obs = batch.observation_selection
    assert len(obs) == num_steps * num_envs
    assert len(batch.next_obs) == num_envs
    assert obs.seats == tuple(i % 2 for i in range(num_envs)) * num_steps
    assert batch.actions.shape == (num_steps, num_envs)
    assert batch.logprobs.shape == (num_steps, num_envs)
    assert batch.rewards.shape == (num_steps, num_envs)
    assert batch.dones.shape == (num_steps, num_envs)
    assert batch.values.shape == (num_steps, num_envs)
    assert batch.next_done.shape == (num_envs,)
    # Terminal-only reward: nonzero rewards only on done transitions, and
    # every nonzero reward is +/- 1.
    nonzero = batch.rewards != 0.0
    assert not np.any(nonzero & ~batch.dones)
    assert set(np.unique(batch.rewards[nonzero])).issubset({1.0, -1.0})

    assert np.all(
        (batch.actions.ravel() >= 0) & (batch.actions.ravel() < obs.action_counts)
    )
    batch.check_behavior(TorchCollectionSession(device="cpu", seed=0))


@pytest.mark.parametrize("mode", ["random", "self"])
def test_collector_batch_shapes_and_reward_semantics(mode):
    collector = _make_collector(mode)
    agent = _make_agent()
    batch = collect(collector, agent, num_steps=32)
    _check_batch(batch, 32, 4)
    # Seat balance: streams alternate learner seats.
    assert list(collector.learner_seat) == [0, 1, 0, 1]


def test_collector_frozen_opponent_and_streaming_continuity():
    opponent = ScenePolicy(16, 2, depth=1, card_frames=True)
    collector = _make_collector("frozen", opponent_agent=opponent)
    agent = _make_agent()
    first = collect(collector, agent, num_steps=16)
    second = collect(collector, agent, num_steps=16)
    _check_batch(first, 16, 4)
    _check_batch(second, 16, 4)
    assert collector.stats.opponent_decisions > 0
    assert collector.stats.learner_transitions >= 2 * 16 * 4
    # The frozen opponent produced a fingerprint histogram.
    assert sum(collector.stats.opponent_action_types.values()) == (
        collector.stats.opponent_decisions
    )


def test_paired_learners_retain_their_own_frames_and_seats() -> None:
    learner = _make_agent()
    opponent = ScenePolicy(16, 2, depth=1, card_frames=True)
    collector = open_collector(
        learner.observation_space,
        Match(),
        Reward(RewardConfig()),
        num_envs=1,
        seed=3,
        games_per_stream=1,
        opponent_mode="learning",
        opponent_agent=opponent,
        numerics=TorchCollectionSession(device="cpu", seed=3),
    )
    try:
        batches = collect_pair(collector, learner, 1)
        for seat, batch in enumerate(batches):
            assert set(batch.observation_selection.seats) == {seat}
            assert {row.card_frames for row in batch.observation_selection.inputs} == {
                bool(seat)
            }
            assert batch.trajectory_spans[-1].bootstrap_index is None
    finally:
        close_collector(collector)


def test_collector_requires_opponent_agent_for_frozen():
    with pytest.raises(ValueError):
        _make_collector("frozen", opponent_agent=None)


def test_terminal_credit_and_bootstrap():
    from manabot.backends.torch.rl import transition_gae

    rewards = torch.tensor([[0.0], [1.0], [-1.0], [0.0]])
    advantages, returns = transition_gae(
        rewards,
        torch.zeros_like(rewards),
        torch.tensor([[False], [True], [True], [False]]),
        torch.tensor([0.4]),
        1.0,
        1.0,
    )
    torch.testing.assert_close(returns[:, 0], torch.tensor([1.0, 1.0, -1.0, 0.4]))


def test_update_boundary_has_no_banked_or_sampled_actions() -> None:
    collector = _make_collector("self")
    agent = _make_agent()
    first = collect(collector, agent, 7)
    assert collector.stats.learner_transitions == 28
    assert not any(collector._streams)
    assert all(pending is None for pending in collector._pending)
    live = live_observations(collector)
    assert first.next_obs.seats == live.seats
    np.testing.assert_array_equal(first.next_obs.action_counts, live.action_counts)
    collect(collector, agent, 7)
    assert collector.stats.learner_transitions == 56


def test_paused_buffer_rows_are_unchanged_and_clear_step_flags() -> None:
    collector = _make_collector("self", num_envs=2)
    before = _retain_obs_rows(collector, np.array([0])).tables()
    collector._buffers["terminated"][0] = 1
    collector._buffers["rewards"][0] = 7
    collector._env.step_into_buffers([-999, 0], [False, True])
    for key in ("terminated", "truncated", "rewards"):
        assert collector._buffers[key][0] == 0
    assert _retain_obs_rows(collector, np.array([0])).tables() == before


def test_collection_logs_and_bootstrap_survive_weight_change(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    forward = Mock(wraps=torch_policy.forward_inference)
    monkeypatch.setattr(torch_policy, "forward_inference", forward)
    collector = _make_collector("self")
    agent = _make_agent()
    first = collect(collector, agent, 7)
    indexes = np.arange(first.actions.size)
    first_logs = first.observations(indexes).log_probabilities.copy()
    with torch.no_grad():
        agent.score[-1].weight.mul_(-5)
        agent.value[-1].bias.add_(3.0)
    second = collect(collector, agent, 7)
    assert forward.call_count > 0
    rows = second.observations(indexes)
    for column in np.flatnonzero(~first.next_done):
        before = first.next_obs.inputs[column]
        after = rows.observation.inputs[column]
        assert before.viewer == after.viewer
        np.testing.assert_array_equal(before.action_metadata, after.action_metadata)
        np.testing.assert_array_equal(before.nodes, after.nodes)
    admitted = AdmittedRollout(agent, second)
    admitted.admit_rows(indexes, 4)
    prepared, _ = admitted.rows(indexes, torch.device("cpu"))
    with torch.no_grad():
        logits, values = agent.forward_distribution(prepared)
    np.testing.assert_allclose(
        second.values.flatten(), values.numpy().flatten(), atol=1e-5
    )
    np.testing.assert_allclose(
        rows.log_probabilities,
        logits.masked_fill(~prepared.legal, -torch.inf).log_softmax(-1).numpy(),
        atol=1e-6,
    )
    selected = rows.log_probabilities[indexes, second.actions.ravel()]
    np.testing.assert_allclose(second.logprobs.ravel(), selected, atol=1e-6)
    np.testing.assert_array_equal(
        first.observations(indexes).log_probabilities, first_logs
    )
    assert collector.stats.learner_transitions == 56


def test_repeated_rollout_indexes_preserve_offers_behavior_and_native_owners() -> None:
    model = _make_agent()
    collector = _make_collector("self", num_envs=3, seed=24)
    try:
        rollout = collect(collector, model, 5)
        indexes = np.array([9, 0, 7, 9])
        rows = rollout.observations(indexes)
        selection = rows.observation
        assert isinstance(selection, PolicyRows)
        assert not isinstance(selection, Mapping)
        assert selection.inputs == tuple(
            rollout.observation_selection.inputs[i] for i in indexes
        )
        legal = np.arange(selection.action_capacity) < selection.action_counts[:, None]
        np.testing.assert_array_equal(legal > 0, np.isfinite(rows.log_probabilities))
        actions = rollout.actions.ravel()[indexes]
        np.testing.assert_allclose(
            rows.log_probabilities[np.arange(4), actions],
            rollout.logprobs.ravel()[indexes],
        )
        assert not selection.inputs[0].action_metadata.flags.writeable
        admitted = AdmittedRollout(model, rollout)
        admitted.admit_rows(indexes, 2)
        prepared, _ = admitted.rows(indexes, torch.device("cpu"))
        with torch.no_grad():
            logits, values = model.forward_distribution(prepared)
        torch.testing.assert_close(logits[0], logits[-1])
        torch.testing.assert_close(values[0], values[-1])
    finally:
        close_collector(collector)


def test_target_practice_constructs_only_requested_games(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    seeds: list[int] = []
    fail_seed: int | None = None
    construct = target_practice.target_root

    def root(match: Match, space: PolicySpace, seed: int, seat: int) -> Env:
        seeds.append(seed)
        if seed == fail_seed:
            raise ValueError("target unavailable")
        return construct(match, space, seed, seat)

    monkeypatch.setattr(target_practice, "target_root", root)
    space = PolicySpace()
    match = Match(
        MatchConfig(
            hero_deck={"Mountain": 12, "Igneous Inspiration": 1},
            villain_deck={"Island": 12},
        )
    )
    agent = _make_agent()
    collector = open_collector(
        space,
        match,
        Reward(RewardConfig()),
        num_envs=2,
        seed=10,
        opponent_mode="self",
        root="lethal-target-v1",
        games_per_stream=1,
        numerics=TorchCollectionSession(device="cpu", seed=10),
    )

    try:
        for batch_index in range(2):
            batch = collect(collector, agent, 1)
            assert batch.actions.size == 2 and batch.dones.all()
            assert seeds == list(range(10, 12 + 2 * batch_index))
            assert collector._env.current_agent_indices() == [-1, -1]
            assert batch.observation_selection.action_counts.tolist() == [2, 2]
            assert not len(batch.next_obs)
        with pytest.raises(RuntimeError, match="parked"):
            collector._env.step_into_buffers([0, 0], [False, True])
        with pytest.raises(ValueError, match="configured match"):
            collector._env.load_slots_into_buffers(
                [managym.SlotLoad.fresh(0), managym.SlotLoad.fresh(1, match.to_rust())]
            )
        assert seeds == [10, 11, 12, 13]
        fail_seed = 15
        with pytest.raises(ValueError, match="target unavailable"):
            collector._env.load_slots_into_buffers(
                [managym.SlotLoad.fresh(i) for i in (0, 1)]
            )
        assert collector._env.current_agent_indices() == [-1, -1]
        with pytest.raises(RuntimeError, match="parked"):
            live_observations(collector)
        collector._env.load_slots_into_buffers([managym.SlotLoad.fresh(0)])
        assert seeds[-3:] == [14, 15, 14]
        assert collector._env.current_agent_indices() == [0, -1]
    finally:
        close_collector(collector)


def test_snapshot_horizon_keeps_only_the_contributing_viewer() -> None:
    from manabot.training.rollout.snapshot_vector import SnapshotBranch

    agent = _make_agent()
    collector = open_collector(
        agent.observation_space,
        Match(),
        Reward(RewardConfig()),
        num_envs=1,
        seed=7,
        games_per_stream=1,
        snapshots=True,
        opponent_mode="self",
        numerics=TorchCollectionSession(device="cpu", seed=7),
    )
    try:
        (root,) = collector._env.capture_slots([0])
        branch = SnapshotBranch(1, root.recipe, horizon=1, hot_handle=root.hot_handle)
        batch = collect(collector, agent, 1, snapshot_starts=[branch])
        (span,) = batch.trajectory_spans
        assert span.bootstrap_index == 0 and span.seat == root.root_chooser
        assert batch.next_obs.seats == (root.root_chooser,)
        assert not batch.dones.any()
        assert (
            AdmittedRollout(agent, batch).next_observation(torch.device("cpu"))
            is not None
        )
    finally:
        close_collector(collector)
