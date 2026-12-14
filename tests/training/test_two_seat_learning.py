"""Both-seat terminal credit, behavior ownership and independent optimizer updates."""

from typing import Literal

import numpy as np
import pytest
import torch

from manabot.backends.torch.arrays import on_device
from manabot.backends.torch.collection import (
    CollectionSession as TorchCollectionSession,
)
from manabot.backends.torch.learner import Learner
from manabot.backends.torch.policy import Policy
from manabot.backends.torch.rl import expected_outcome, transition_gae
from manabot.env.match import Match, Reward
from manabot.infra.config import (
    RewardConfig,
)
from manabot.policy.input import input_columns
from manabot.training.learning import DampedPolicyLearning
from manabot.training.rollout.collection import (
    Collector,
    RolloutBatch,
    close_collector,
    collect,
    collect_pair,
    open_collector,
)
from manabot.training.updates.damped_policy import update_damped_iteration
from tests.fixtures.rollout_inputs import small_agent
from tests.fixtures.scripted_decisions import ScriptedGames


def _agent(kind: Literal["scalar", "categorical_wdl"] = "scalar") -> Policy:
    torch.set_num_threads(1)
    return small_agent(kind=kind)


def _collector(
    agent: Policy,
    *,
    second: Policy | None = None,
    seats: Literal["one", "both"] = "both",
    games: int | None = None,
    scripted: bool = True,
) -> Collector:
    collector = open_collector(
        agent.observation_space,
        Match(),
        Reward(RewardConfig()),
        num_envs=2,
        opponent_mode="learning" if second is not None else "self",
        opponent_agent=second,
        learning_seats=seats,
        games_per_stream=games,
        numerics=TorchCollectionSession(device="cpu", seed=0, precision="float32"),
    )
    if scripted:
        collector._env = ScriptedGames(collector)
    return collector


def _at_update_boundary(collector: Collector) -> None:
    """No pending decision or banked row survives a complete-games batch."""
    assert not any(collector._streams)
    assert all(pending is None for pending in collector._pending)


def _behavior_matches(batch: RolloutBatch, agent: Policy) -> None:
    rows = batch.observations(np.arange(batch.actions.size))
    obs = on_device(agent.prepare(rows.observation), "cpu")
    with torch.no_grad():
        logits, values = agent.forward_distribution(obs)
        if agent.config.value_kind == "categorical_wdl":
            values = expected_outcome(values.softmax(-1))
    np.testing.assert_allclose(batch.values.ravel(), values.numpy().ravel(), atol=1e-6)
    np.testing.assert_allclose(
        rows.log_probabilities,
        logits.masked_fill(~obs.legal, -torch.inf).log_softmax(-1).numpy(),
        atol=1e-6,
    )
    selected = np.take_along_axis(rows.log_probabilities, batch.actions, -1)
    np.testing.assert_allclose(batch.logprobs, selected)


@pytest.mark.parametrize("kind", ["scalar", "categorical_wdl"])
def test_both_seats_keep_their_own_trajectory_and_terminal_credit(
    kind: Literal["scalar", "categorical_wdl"],
) -> None:
    agent = _agent(kind)
    collector = _collector(agent)
    batch = collect(collector, agent, 1)
    assert batch.actions.shape == (8, 1)
    np.testing.assert_array_equal(
        batch.observation_selection.turns,
        [0, 1, 3, 2, 4, 11, 10, 12],
    )
    np.testing.assert_array_equal(batch.rewards[:, 0], [0, 0, -1, 0, 1, -1, 0, 1])
    np.testing.assert_array_equal(batch.dones[:, 0], [0, 0, 1, 0, 1, 1, 0, 1])
    _, returns = transition_gae(
        torch.from_numpy(batch.rewards),
        torch.zeros_like(torch.from_numpy(batch.values)),
        torch.from_numpy(batch.dones),
        torch.tensor([100.0]),
        1.0,
        1.0,
    )
    np.testing.assert_array_equal(returns[:, 0], [-1, -1, -1, 1, 1, -1, 1, 1])
    _behavior_matches(batch, agent)
    if kind == "categorical_wdl":
        assert batch.outcome_probabilities is not None
        np.testing.assert_allclose(
            batch.values,
            batch.outcome_probabilities[..., 2] - batch.outcome_probabilities[..., 0],
            atol=1e-6,
        )
    assert collector.stats.learner_transitions == collector.stats.micro_steps == 8
    assert collector.stats.opponent_decisions == 0
    assert collector.stats.games == 2
    assert collector._env.steps == [5, 3]
    _at_update_boundary(collector)
    with torch.no_grad():
        agent.value[-1].bias.add_(4)
    second = collect(collector, agent, 7)
    _behavior_matches(second, agent)
    assert (
        second.actions.size == 19
    )  # 2 x five-decision games, 3 x three-decision games
    _at_update_boundary(collector)


def test_matched_games_control_keeps_only_designated_seats() -> None:
    agent = _agent()
    one = _collector(agent, seats="one", games=2)
    both = _collector(agent, games=2)
    a, b = collect(one, agent, 999), collect(both, agent, 999)
    assert one.stats.games == both.stats.games == 4
    assert one.stats.micro_steps == both.stats.micro_steps == 16
    assert a.actions.size == 10 and b.actions.size == 16
    assert one.stats.opponent_decisions == 6
    assert both.stats.opponent_decisions == 0


def test_pair_routes_own_behavior() -> None:
    first, second = _agent(), _agent()
    with torch.no_grad():
        first.value[-1].bias.fill_(0.3)
        second.value[-1].bias.fill_(-0.7)
    collector = _collector(first, second=second, games=1)
    a, b = collect_pair(collector, first, 1)
    _behavior_matches(a, first)
    _behavior_matches(b, second)
    np.testing.assert_array_equal(a.observation_selection.turns, [0, 1, 3, 10, 12])
    np.testing.assert_array_equal(b.observation_selection.turns, [2, 4, 11])


def test_two_seat_real_native_games() -> None:
    agent = _agent()
    collector = _collector(agent, games=1, scripted=False)
    batch = collect(collector, agent, 1)
    assert batch.actions.size == collector.stats.micro_steps
    assert collector.stats.games == 2
    # These decks alternate turns. Check every retained seat decision against
    # the public turn number and active player, including the nonstarting seat.
    rows = batch.observation_selection
    turns = rows.turns
    graph = agent.prepare(rows).graph
    kind, column = next(
        (i, j)
        for i, (_, fields) in enumerate(input_columns(False))
        for j, (name, *_) in enumerate(fields)
        if name == "active"
    )
    players = graph.node_values[kind]
    active = players[
        np.searchsorted(graph.value_nodes[kind], graph.viewer_players), column
    ].astype(int)
    clocks = batch.clock_readings
    assert clocks is not None
    assert clocks.shape == (*batch.actions.shape, 3)
    assert clocks.dtype == np.int64
    np.testing.assert_array_equal(clocks[:, 0, 0], (turns + active) // 2)
    np.testing.assert_array_equal(clocks[:, 0, 2], turns)
    for span in batch.trajectory_spans:
        assert (np.diff(clocks[span.start : span.stop, 0, 1]) >= 0).all()
    assert (clocks[:, 0, 1] > clocks[:, 0, 2]).any()
    assert int(batch.dones.sum()) == 4
    assert float(batch.rewards.sum()) == 0
    _at_update_boundary(collector)
    close_collector(collector)


@pytest.mark.parametrize("mode", ["random", "frozen"])
def test_off_policy_opponents_cannot_train_both_seats(mode: str) -> None:
    agent = _agent()
    with pytest.raises(ValueError, match="both learning seats"):
        open_collector(
            agent.observation_space,
            Match(),
            Reward(RewardConfig()),
            num_envs=2,
            opponent_mode=mode,
            opponent_agent=agent,
            learning_seats="both",
            numerics=TorchCollectionSession(device="cpu", seed=0, precision="float32"),
        )


@pytest.mark.parametrize("kind", ["scalar", "categorical_wdl"])
def test_move_learning_consumes_complete_seat_trajectories(
    kind: Literal["scalar", "categorical_wdl"],
) -> None:
    agent = _agent(kind)
    collector = _collector(agent)
    batch = collect(collector, agent, 1)
    trainer = Learner(agent, "cpu", minibatch_rows=collector.num_envs)
    result = update_damped_iteration(
        trainer,
        batch,
        DampedPolicyLearning(
            gradient="damped_policy", advantage_quantile=0, min_advantage=0
        ),
        1,
    )
    assert result["rows"] == 8
    assert result["optimizer_exposures"] == result["retained"]
    assert result["bootstrapped_tail_fraction"] == 0
    assert trainer.optimizer.state
    # Adam advances at most once per two native streams, not once per packed row.
    steps = {int(state["step"]) for state in trainer.optimizer.state.values()}
    assert max(steps) <= 4


def test_collector_defaults_follow_policy_ownership() -> None:
    agent = _agent()
    for mode, seats in (
        ("self", "both"),
        ("learning", "both"),
        ("random", "one"),
        ("frozen", "one"),
    ):
        collector = open_collector(
            agent.observation_space,
            Match(),
            Reward(RewardConfig()),
            num_envs=2,
            opponent_mode=mode,
            opponent_agent=_agent(),
            numerics=TorchCollectionSession(device="cpu", seed=0, precision="float32"),
        )
        assert collector.learning_seats == seats
        close_collector(collector)
