"""The learner splits large boards into chunks without changing the update."""

from collections.abc import Iterator
from contextlib import contextmanager
from copy import deepcopy
from dataclasses import replace
from typing import Literal

import numpy as np
import pytest
import torch

from manabot.backends.torch.arrays import on_device
from manabot.backends.torch.checkpoint import TorchBackend
from manabot.backends.torch.collection import CollectionSession
from manabot.backends.torch.learner import Learner, execution_spans
from manabot.backends.torch.policy import (
    BoardBlock,
    Edges,
    Policy,
    _index_add,
)
from manabot.backends.torch.rl import NumericalError
from manabot.backends.torch.rollout import AdmittedRollout
from manabot.env.match import Match, Reward
from manabot.infra.config import RewardConfig
from manabot.policy.config import PolicyConfig
from manabot.policy.rows import PolicyRows, PolicySpace
from manabot.training.learning import BatchClosure, DampedPolicyLearning
from manabot.training.rollout.collection import (
    RolloutBatch,
    close_collector,
    collect,
    open_collector,
)
from manabot.training.updates.damped_policy import (
    update_damped_iteration,
)
from manabot.training.updates.search_target import (
    ReplayTarget,
    SearchAuxBatch,
    SearchTarget,
    SearchTargetBuffer,
    SearchTargetLearning,
    accumulate_search_aux_loss,
    assess_target,
    distillation_policy,
    frozen_trunk,
    search_target_loss,
)
from manabot.training.updates.targets import compute_batch_targets


@pytest.fixture(autouse=True)
def float32_cpu() -> Iterator[None]:
    with TorchBackend().runtime.scoped(1, "float32", "cpu"):
        yield


def rollout_batch(
    streams: int, horizon: int, *, closure: BatchClosure = "complete-games"
) -> tuple[Policy, RolloutBatch]:
    torch.manual_seed(609)
    space = PolicySpace()
    agent = Policy(16, 2, depth=2, space=space)
    collector = open_collector(
        space,
        Match(),
        Reward(RewardConfig()),
        num_envs=streams,
        batch_closure=closure,
        seed=609,
        opponent_mode="self",
        numerics=CollectionSession(device="cpu", seed=609),
    )
    try:
        return agent, collect(collector, agent, horizon)
    finally:
        close_collector(collector)


def replay_roots(batch: RolloutBatch) -> list[SearchTarget]:
    return [
        SearchTarget(
            observation=row,
            prior=np.array([0.99, 0.01] + [0.0] * (row.action_count - 2)),
            actions=[0, 1],
            values=np.array([[0.0, 0.4], [0.1, 0.5]]) + i / 100,
            raw_value=0.0,
            played_action=1,
            decision_index=i,
            outcome=1,
        )
        for i, row in enumerate(batch.observation_selection.inputs)
        if row.action_count >= 2
    ]


def test_replay_retains_only_recent_decisions_without_pinning_the_wave() -> None:
    _, batch = rollout_batch(4, 4, closure="exact-quota")
    roots = replay_roots(batch)
    buffer = SearchTargetBuffer(
        SearchTargetLearning(outcome_blend=0.25),
        weight=0.05,
        capacity=3,
        max_age_updates=3,
    )
    rng = np.random.default_rng(7)
    assert buffer.sample(2, update=1, rng=rng) is None
    labels = [assess_target(t, buffer.learning) for t in roots[:4]]
    buffer.push(labels[:2], update=1)
    buffer.push(labels[2:4], update=3)
    sample = buffer.sample(4, update=4, rng=rng)
    assert sample is not None
    np.testing.assert_allclose(
        sorted(t.q.tolist() for t in sample.targets),
        [t.values.mean(0) for t in roots[1:4]],
    )
    np.testing.assert_allclose(
        sorted(t.value for t in sample.targets),
        sorted(0.25 + 0.75 * label.value for label in labels[1:]),
    )
    assert any(len(t.observation.batch.inputs) > 1 for t in roots)
    assert all(len(t.observation.batch.inputs) == 1 for t in sample.targets)
    assert buffer.size(5) == 2
    assert buffer.sample(1, update=7, rng=rng) is None


@pytest.mark.parametrize("freeze,chunk", [(False, 2), (True, 16)])
def test_joint_step_matches_the_gradient_of_the_weighted_loss(
    freeze: bool, chunk: int, monkeypatch: pytest.MonkeyPatch
) -> None:
    agent, batch = rollout_batch(4, 4, closure="exact-quota")
    learning = DampedPolicyLearning(
        gradient="damped_policy",
        advantage_quantile=0,
        min_advantage=0,
        max_grad_norm=1e4,
    )
    roots = replay_roots(batch)[:3]
    aux = SearchTargetLearning(tau=0, freeze_trunk=freeze, target_alpha=0.01)
    weight = 0.075
    assert len(roots) == 3
    expected = Learner(deepcopy(agent), "cpu", minibatch_rows=16)
    actual = Learner(agent, "cpu", minibatch_rows=16, execution_rows=chunk)
    step = expected.step

    def combined(loss, *args, **kwargs):
        # Reference: one graph and a single backward on the sum of both means.
        with frozen_trunk(expected.agent, enabled=freeze):
            rows = PolicyRows(
                tuple(t.observation for t in roots),
                batch.observation_selection.action_capacity,
            )
            inputs = on_device(expected.agent.prepare(rows), expected.device)
            logits, values = expected.agent.forward_distribution(inputs)
            labels = torch.zeros_like(logits)
            for i, target in enumerate(roots):
                n = target.observation.action_count
                prior = logits[i, :n].detach().double().softmax(0).numpy()
                labels[i, :n] = torch.from_numpy(
                    distillation_policy(
                        prior,
                        target.actions,
                        target.values.mean(0),
                        alpha=aux.target_alpha,
                        beta=aux.target_beta,
                    )
                )
            extra, _, _ = search_target_loss(
                logits,
                values[:, 0],
                inputs.legal,
                labels,
                torch.ones(3),
                None,
                aux,
            )
        return step(loss + weight * extra, *args, **kwargs)

    monkeypatch.setattr(expected, "step", combined)
    update_damped_iteration(expected, batch, learning, 2)
    buffer = SearchTargetBuffer(aux, weight=weight, capacity=3, max_age_updates=2)
    buffer.push([assess_target(t, aux) for t in roots], update=1)
    rng = np.random.default_rng(29)
    metrics = update_damped_iteration(
        actual,
        batch,
        learning,
        2,
        search_aux=lambda n: buffer.sample(n, update=2, rng=rng),
    )
    assert metrics["aux_buffer"]["exposures"] == 3
    assert metrics["numerical"]["optimizer_steps"] == 1
    for name, param in expected.agent.named_parameters():
        torch.testing.assert_close(
            actual.agent.get_parameter(name).grad,
            param.grad,
            atol=2e-6,
            rtol=1e-4,
            msg=lambda message: f"{name}: {message}",
        )


@pytest.mark.parametrize("shaping", ["mirror", "argmax"])
def test_tied_replay_scores_exert_no_pull_to_the_old_prior(shaping) -> None:
    agent, batch = rollout_batch(2, 2, closure="exact-quota")
    learner = Learner(agent, "cpu", minibatch_rows=4)
    root = ReplayTarget(replay_roots(batch)[0].observation, [0, 1], np.zeros(2), None)
    learning = SearchTargetLearning(
        target_shaping=shaping, value_coef=0, tau=0, logit_z_loss=0
    )
    accumulate_search_aux_loss(learner, SearchAuxBatch([root], learning, 1.0))
    norms = [p.grad.abs().max() for p in agent.parameters() if p.grad is not None]
    assert max(norms) < 1e-6


def test_nonfinite_replay_discards_rl_gradients_before_adam() -> None:
    agent, batch = rollout_batch(2, 2, closure="exact-quota")
    learner = Learner(agent, "cpu", minibatch_rows=4)
    root = ReplayTarget(
        replay_roots(batch)[0].observation, [0, 1], np.full(2, np.nan), 1.0
    )
    aux = SearchAuxBatch([root], SearchTargetLearning(), 0.05)
    learning = DampedPolicyLearning(
        gradient="damped_policy", advantage_quantile=0, min_advantage=0
    )
    with pytest.raises(NumericalError, match="nonfinite_objective") as caught:
        update_damped_iteration(learner, batch, learning, 1, search_aux=lambda n: aux)
    assert caught.value.health["rejected_steps"] == 1
    assert not learner.optimizer.state
    assert all(p.grad is None for p in agent.parameters())


@pytest.mark.parametrize(
    ("rows", "max_nodes", "max_edges", "expected"),
    [
        (5, 100, 1000, [(0, 5)]),
        (5, 8, 1000, [(0, 2), (2, 3), (3, 5)]),
        (5, 100, 90, [(0, 3), (3, 5)]),
        (2, 100, 90, [(0, 2), (2, 4), (4, 5)]),
        # Row 3 exceeds the node limit by itself and runs alone.
        (5, 6, 1000, [(0, 1), (1, 2), (2, 3), (3, 4), (4, 5)]),
    ],
)
def test_execution_spans_respect_every_limit(
    rows: int, max_nodes: int, max_edges: int, expected: list[tuple[int, int]]
) -> None:
    nodes = np.array([4, 4, 4, 7, 1]), max_nodes
    edges = np.array([30, 30, 30, 50, 10]), max_edges
    assert execution_spans(5, rows, nodes, edges) == expected


@pytest.mark.parametrize("count", [0, 1, 7, 8])
def test_rows_without_graphs_keep_fixed_row_chunks(count: int) -> None:
    assert execution_spans(count, 4) == [
        (start, min(start + 4, count)) for start in range(0, count, 4)
    ]


@pytest.mark.parametrize("limit", ["execution_nodes", "execution_edges"])
def test_learner_rejects_empty_graph_limits(limit: str) -> None:
    with pytest.raises(ValueError, match="graph limits"):
        Learner(Policy(16, 2, depth=1), "cpu", minibatch_rows=1, **{limit: 0})


@pytest.mark.parametrize("limit", ["execution_nodes", "execution_edges"])
@pytest.mark.parametrize("filter_scope", ["actor", "actor_critic"])
def test_split_update_matches_unsplit_update(
    limit: str,
    filter_scope: Literal["actor", "actor_critic"],
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    agent, batch = rollout_batch(2, 16)
    graphs = batch.observation_selection
    assert isinstance(graphs, PolicyRows)
    count = batch.actions.size
    batch = replace(
        batch,
        sample_weight=np.linspace(0.5, 2, count, dtype=np.float32).reshape(
            batch.actions.shape
        ),
    )
    learning = DampedPolicyLearning(
        gradient="damped_policy",
        filter_scope=filter_scope,
        advantage_quantile=0,
        min_advantage=0,
        epochs=3,
        max_grad_norm=0.01,
    )
    full = Learner(deepcopy(agent), "cpu", minibatch_rows=count)
    sizes = graphs.node_counts if limit == "execution_nodes" else graphs.edge_counts
    budget = int(sizes.sum()) // 4
    split = Learner(deepcopy(agent), "cpu", minibatch_rows=count, **{limit: budget})
    targets = compute_batch_targets(full, AdmittedRollout(full.agent, batch), learning)
    if filter_scope == "actor":
        # The actor trains only on early rows, so later chunks are critic-only.
        targets = replace(targets, retained=np.arange(4))

    expected = update_damped_iteration(full, batch, learning, 1, targets=targets)
    chunks: list[int] = []
    accumulate = split.accumulate

    def counted(loss: torch.Tensor, *, first: bool) -> None:
        chunks.append(int(first))
        accumulate(loss, first=first)

    monkeypatch.setattr(split, "accumulate", counted)
    actual = update_damped_iteration(split, batch, learning, 1, targets=targets)

    assert sum(chunks) == 3 and len(chunks) >= 12
    for name, parameter in full.agent.named_parameters():
        torch.testing.assert_close(
            split.agent.get_parameter(name), parameter, atol=2e-6, rtol=1e-4
        )
    for state in split.optimizer.state.values():
        assert state["step"].item() == 3
    for key in (
        "loss",
        "policy_loss",
        "value_loss",
        "gradient_norm",
        "entropy",
        "collection_kl",
        "reference_kl",
        "reference_forward_kl",
        "logit_z_loss",
    ):
        assert actual[key] == pytest.approx(expected[key], abs=2e-6, rel=1e-4), key
    for key in ("optimizer_exposures", "actor_exposures", "critic_exposures"):
        assert actual[key] == expected[key]


@contextmanager
def saved_activations(learner: Learner[Policy]) -> Iterator[list[int]]:
    """Bytes autograd saves for each backward pass, excluding parameters."""
    parameters = {p.untyped_storage().data_ptr() for p in learner.agent.parameters()}
    passes: list[int] = []
    saved: dict[int, int] = {}

    def pack(tensor: torch.Tensor) -> torch.Tensor:
        # Jagged program attention saves nested tensors, which wrap flat values.
        storage = (tensor.values() if tensor.is_nested else tensor).untyped_storage()
        if storage.data_ptr() not in parameters:
            saved[storage.data_ptr()] = storage.nbytes()
        return tensor

    backward = torch.Tensor.backward

    def measured(tensor: torch.Tensor, *args, **kwargs) -> None:
        passes.append(sum(saved.values()))
        saved.clear()
        backward(tensor, *args, **kwargs)

    with pytest.MonkeyPatch.context() as patch:
        patch.setattr(torch.Tensor, "backward", measured)
        with torch.autograd.graph.saved_tensors_hooks(pack, lambda tensor: tensor):
            yield passes


def test_default_budget_splits_only_large_minibatches() -> None:
    agent, batch = rollout_batch(8, 256)
    graphs = batch.observation_selection
    assert isinstance(graphs, PolicyRows)
    assert graphs.node_counts.sum() > 32_768
    learning = DampedPolicyLearning(
        gradient="damped_policy",
        filter_scope="actor_critic",
        advantage_quantile=0,
        min_advantage=0,
    )

    def peaks(rows: int, **limits: int) -> list[int]:
        learner = Learner(deepcopy(agent), "cpu", minibatch_rows=rows, **limits)
        with saved_activations(learner) as passes:
            result = update_damped_iteration(
                learner,
                batch,
                learning.model_copy(update={"minibatch_rows": rows}),
                1,
            )
        assert result["numerical"]["nonfinite_count"] == 0
        return passes

    # A normal minibatch is one forward and one backward.
    steps = peaks(256)
    assert len(steps) == -(-batch.actions.size // 256)

    whole = peaks(batch.actions.size, execution_nodes=10**9, execution_edges=10**9)
    capped = peaks(batch.actions.size)
    assert len(whole) == 1 and len(capped) > 1
    assert max(capped) < 0.9 * whole[0]
    tight = peaks(batch.actions.size, execution_nodes=8_192)
    assert max(tight) < 0.4 * whole[0]


def test_index_add_matches_native() -> None:
    torch.manual_seed(1)
    target, source = torch.randn(5, 3), torch.randn(11, 3)
    index = torch.randint(5, (11,))
    weight = torch.randn(5, 3)
    results = []
    for add in (lambda t, i, s: t.index_add(0, i, s), _index_add):
        t, s = target.clone().requires_grad_(), source.clone().requires_grad_()
        out = add(t, index, s)
        (out * weight).sum().backward()
        results.append((out.detach(), t.grad, s.grad))
    for native, ours in zip(*results, strict=True):
        assert torch.equal(native, ours)


def test_policy_block_retains_only_compact_edge_activations() -> None:
    torch.manual_seed(1)
    width, nodes, edges = 16, 7, 23
    block = BoardBlock(PolicyConfig(width, 2, depth=1))
    inputs = Edges(
        torch.randint(nodes, (edges,)),
        torch.randint(nodes, (edges,)),
        torch.randn(edges, width, requires_grad=True),
        torch.rand(edges, 1),
        torch.rand(edges, 1),
    )
    saved: dict[int, torch.dtype] = {}

    def pack(tensor: torch.Tensor) -> torch.Tensor:
        if tensor.shape == (edges, width):
            saved[tensor.untyped_storage().data_ptr()] = tensor.dtype
        return tensor

    with torch.autocast("cpu", dtype=torch.bfloat16):
        with torch.autograd.graph.saved_tensors_hooks(pack, lambda tensor: tensor):
            block(
                torch.randn(nodes, width, requires_grad=True),
                inputs,
                torch.tensor([0, nodes]),
                nodes,
                (),
                torch.zeros(nodes),
            )
    # The cast binding input, the GELU input and the message; no fp32 messages.
    assert list(saved.values()) == [torch.bfloat16] * 3
