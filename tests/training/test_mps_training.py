"""MPS admission, unchanged CPU arithmetic, and one production self-play update."""

from dataclasses import replace
import math
import time

import numpy as np
import pytest
import torch

from manabot.backends.torch.collection import (
    CollectionSession as TorchCollectionSession,
)
from manabot.backends.torch.learner import Learner
from manabot.backends.torch.policy import Policy
from manabot.backends.torch.rl import clipped_surrogate, float64_operand
from manabot.env.match import Match, Reward
from manabot.infra.config import RewardConfig
from manabot.training.learning import DampedPolicyLearning, Learning
from manabot.training.rollout.collection import (
    close_collector,
    collect,
    open_collector,
)
from manabot.training.updates import damped_policy, ppo
from manabot.training.updates.objective import damped_policy_loss


def test_float64_operand_keeps_cpu_tensor_ops_and_gradients_identical() -> None:
    logs = torch.tensor([-2.0, 0.0, 2.0, 90.0], requires_grad=True)
    advantages = torch.tensor([0.5, -0.5, 1.0, 1.0])
    assert float64_operand(logs) is logs
    assert float64_operand(advantages) is advantages
    ratio = logs.double().exp()
    expected = -torch.minimum(
        ratio * advantages.detach(), ratio.clamp(0.8, 1.2) * advantages.detach()
    )
    actual = clipped_surrogate(logs, advantages, 0.2)
    assert actual.device == logs.device and actual.dtype == torch.float64
    assert torch.equal(actual, expected)
    actual_grad = torch.autograd.grad(actual.sum(), logs)[0]
    expected_grad = torch.autograd.grad(expected.sum(), logs)[0]
    assert torch.equal(actual_grad, expected_grad)


@pytest.mark.skipif(not torch.backends.mps.is_available(), reason="requires Apple MPS")
def test_damped_loss_preserves_extended_ratios_and_mps_gradients() -> None:
    # The ratio exceeds float32 range. The adverse advantage keeps this branch
    # unclipped, and scales its derivative back into the MPS gradient range.
    logits = torch.zeros((1, 2), device="mps", requires_grad=True)
    loss = damped_policy_loss(
        logits,
        torch.tensor([1], device="mps"),
        torch.tensor([-1e-12], device="mps"),
        torch.tensor([[0.0, -100.0]], device="mps"),
        torch.full_like(logits, 0.5),
        torch.ones_like(logits, dtype=torch.bool),
        clip=0.2,
        collection_kl=0.1,
        tau=0.05,
        reference_forward_kl=0.002,
        logit_z_loss=1e-4,
    )
    expected = math.exp(100) * 0.5e-12
    assert loss.item() == pytest.approx(expected, rel=1e-5)
    loss.sum().backward()
    assert logits.grad is not None
    torch.testing.assert_close(
        logits.grad.cpu(),
        torch.tensor([[-expected / 2, expected / 2]]),
        rtol=1e-5,
        atol=0,
    )


def _assert_finite(value: object) -> None:
    if isinstance(value, float):
        assert math.isfinite(value)
    elif isinstance(value, dict):
        for item in value.values():
            _assert_finite(item)
    elif isinstance(value, (list, tuple)):
        for item in value:
            _assert_finite(item)


@pytest.mark.skipif(not torch.backends.mps.is_available(), reason="requires Apple MPS")
def test_mps_w64_single_selected_row() -> None:
    """Two real decisions, one selected update row, then a critic-only step."""
    torch.set_num_threads(1)
    torch.manual_seed(197)
    learning = DampedPolicyLearning(gradient="damped_policy")
    agent = Policy(64, 4, depth=2).to("mps")
    collector = open_collector(
        agent.observation_space,
        Match(),
        Reward(RewardConfig()),
        num_envs=2,
        seed=197,
        opponent_mode="self",
        learning_seats="one",
        batch_closure="exact-quota",
        workers=1,
        numerics=TorchCollectionSession(device="mps", seed=197, precision="float32"),
    )
    try:
        batch = collect(
            collector, agent, 1, deadline_monotonic=time.perf_counter() + 40
        )
    finally:
        close_collector(collector)
    assert batch.actions.shape == (1, 2)
    learner = Learner(agent, "mps", minibatch_rows=256)
    first_row = replace(batch, sample_weight=np.array([[1, 0]], np.float32))
    result = damped_policy.update_damped_iteration(
        learner,
        first_row,
        learning.model_copy(update={"min_advantage": 0}),
        1,
    )
    assert result["retained"] == result["optimizer_exposures"] == 1
    assert result["numerical"]["optimizer_steps"] == 1
    _assert_finite(result)
    assert all(torch.isfinite(parameter).all() for parameter in agent.parameters())

    # PPO shares the catalog owner; an empty actor filter still trains its critic.
    result = ppo.update_iteration(
        learner,
        batch,
        Learning(epochs=1, minibatches=1, filter_scope="actor", min_advantage=1e6),
        0,
        np.random.default_rng(197),
        iteration=1,
    )
    assert result["actor_exposures"] == 0
    assert result["critic_exposures"] == result["optimizer_exposures"] == 2
    assert result["numerical"]["optimizer_steps"] == 1
    assert result["numerical"]["gradient_norm_critic_readout"] > 0
    _assert_finite(result)
