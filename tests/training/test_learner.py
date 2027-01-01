"""Admitted checkpoints become trainable on the shared optimizer path."""

from dataclasses import replace
from pathlib import Path
from typing import Literal

import numpy as np
import pytest
import torch

from manabot.backends.torch.arrays import from_numpy, to_numpy
from manabot.backends.torch.checkpoint import (
    load_policy,
    restore_policy,
    save_policy,
)
from manabot.backends.torch.learner import Learner
from manabot.backends.torch.policy import Policy
from manabot.backends.torch.precision import validate_precision
from manabot.backends.torch.rl import NumericalError
from manabot.backends.torch.state import adam_state, load_adam
from manabot.env.match import Match
from manabot.infra.config import (
    MatchConfig,
    cuda_bf16_model_supported,
)
from manabot.policy.checkpoint import PolicyCheckpoint
from manabot.policy.config import PolicyConfig
from manabot.policy.rows import PolicySpace
from manabot.training.learning import (
    DampedPolicyLearning,
    recommended_training_precision,
)
from manabot.training.rollout.collection import RolloutBatch
from manabot.training.updates.damped_policy import update_damped_iteration
from manabot.training.updates.objective import damped_policy_loss
from manabot.training.updates.selection import UpdateDiagnostics
from tests.fixtures.self_play import captured_rollout


def test_decoupled_decay_keeps_zero_gradient_moments_at_zero() -> None:
    model = torch.nn.Linear(1, 1, bias=False)
    model.weight.data.fill_(1.0)
    learner = Learner(model, "cpu", minibatch_rows=1, adamw_weight_decay=0.1)
    learner.set_learning_rate(0.25)
    model.weight.grad = torch.zeros_like(model.weight)
    learner.optimizer.step()
    assert model.weight.item() == pytest.approx(0.975)
    assert learner.optimizer.state[model.weight]["exp_avg"].item() == 0.0


def test_checkpoint_admission_restores_training_mode(tmp_path: Path) -> None:
    space = PolicySpace()
    path = tmp_path / "policy.safetensors"
    save_policy(
        Policy(8, 2, depth=1, space=space),
        space,
        path,
        player_configs=Match(MatchConfig()).to_rust(),
    )
    admitted, _ = load_policy(str(path))
    assert not admitted.training
    learner = Learner(admitted, "cpu", minibatch_rows=2)
    assert all(module.training for module in learner.agent.modules())
    assert all(group["eps"] == 1e-5 for group in learner.optimizer.param_groups)
    assert isinstance(learner.optimizer, torch.optim.Adam)


@pytest.mark.parametrize(
    ("device", "model", "expected"),
    [
        # CUDA torch requires width >= 160, and 8-aligned heads.
        (
            "cuda",
            PolicyConfig(depth=1, width=160, heads=5),
            "bf16",
        ),
        (
            "cuda",
            PolicyConfig(depth=1, width=192, heads=8),
            "bf16",
        ),
        (
            "cuda",
            PolicyConfig(depth=1, width=256, heads=8),
            "bf16",
        ),
        (
            "cuda",
            PolicyConfig(depth=1, width=160, heads=8),
            "float32",
        ),
        (
            "cuda",
            PolicyConfig(depth=1, width=128, heads=4),
            "float32",
        ),
        # Torch MPS and CPU stay float32.
        (
            "mps",
            PolicyConfig(depth=1, width=256, heads=8),
            "float32",
        ),
        (
            "cpu",
            PolicyConfig(depth=1, width=256, heads=8),
            "float32",
        ),
    ],
)
def test_recommended_training_precision(
    device: Literal["cpu", "mps", "cuda"],
    model: PolicyConfig,
    expected: str,
) -> None:
    assert recommended_training_precision(device, model) == expected
    if device == "cuda":
        assert cuda_bf16_model_supported(model) == (expected == "bf16")


def test_validate_precision_checks_cuda_bf16_support(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setattr(torch.cuda, "is_bf16_supported", lambda: False)
    with pytest.raises(ValueError, match="not supported on this CUDA device"):
        validate_precision("bf16", torch.device("cuda"))
    monkeypatch.setattr(torch.cuda, "is_bf16_supported", lambda: True)
    validate_precision("bf16", torch.device("cuda"))


@pytest.mark.parametrize("fused", [False, True])
def test_load_adam_restores_and_steps_unfused_and_fused_optimizers(
    fused: bool,
) -> None:
    space = PolicySpace()
    model = PolicyConfig(depth=1, width=8, heads=2)
    source = Learner(Policy.from_config(model, space=space), "cpu", minibatch_rows=2)
    source_params = list(source.agent.parameters())
    loss = sum(p.square().sum() for p in source_params)
    loss.backward()
    source.optimizer.step()
    source.optimizer.zero_grad(set_to_none=True)
    saved = adam_state(source, step=1)

    target = Learner(Policy.from_config(model, space=space), "cpu", minibatch_rows=2)
    target_params = list(target.agent.parameters())
    target.optimizer = torch.optim.Adam(target_params, lr=2.5e-4, eps=1e-5, fused=fused)
    load_adam(target, saved)

    for param in target_params:
        entry = target.optimizer.state[param]
        assert entry["step"].device == (param.device if fused else torch.device("cpu"))
        assert float(entry["step"].item()) == 1.0

    # Stepping after restore succeeds without device mismatch for both unfused & fused.
    step_loss = sum(p.square().sum() for p in target_params)
    step_loss.backward()
    target.optimizer.step()
    assert all(
        float(target.optimizer.state[p]["step"].item()) == 2.0 for p in target_params
    )


def test_load_adam_places_step_per_parameter_group() -> None:
    space = PolicySpace()
    model = PolicyConfig(depth=1, width=8, heads=2)
    source = Learner(Policy.from_config(model, space=space), "cpu", minibatch_rows=2)
    loss = sum(p.square().sum() for p in source.agent.parameters())
    loss.backward()
    source.optimizer.step()
    saved = adam_state(source, step=1)

    device = "mps" if torch.backends.mps.is_available() else "cpu"
    target = Learner(Policy.from_config(model, space=space), device, minibatch_rows=2)
    params = list(target.agent.parameters())
    first_group = params[: len(params) // 2]
    second_group = params[len(params) // 2 :]
    # Mixed optimizer: only the first group requests device-resident step tensors.
    target.optimizer = torch.optim.Adam(
        [
            {"params": first_group, "fused": True},
            {"params": second_group, "fused": False},
        ],
        lr=2.5e-4,
        eps=1e-5,
    )
    load_adam(target, saved)
    for param in first_group:
        assert target.optimizer.state[param]["step"].device == param.device
    for param in second_group:
        assert target.optimizer.state[param]["step"].device == torch.device("cpu")
    step_loss = sum(p.square().sum() for p in params)
    step_loss.backward()
    target.optimizer.step()
    assert all(float(target.optimizer.state[p]["step"].item()) == 2.0 for p in params)


def test_learner_defaults_fused_adam_by_device() -> None:
    space = PolicySpace()
    model = PolicyConfig(depth=1, width=8, heads=2)
    cpu_learner = Learner(
        Policy.from_config(model, space=space), "cpu", minibatch_rows=2
    )
    assert cpu_learner.optimizer.param_groups[0]["fused"] is False

    if not torch.backends.mps.is_available():
        pytest.skip("MPS not available")

    mps_learner = Learner(
        Policy.from_config(model, space=space), "mps", minibatch_rows=2
    )
    assert mps_learner.optimizer.param_groups[0]["fused"] is True
    loss = sum(p.square().sum() for p in mps_learner.agent.parameters())
    loss.backward()
    mps_learner.optimizer.step()
    saved = adam_state(mps_learner, step=1)
    reloaded = Learner(Policy.from_config(model, space=space), "mps", minibatch_rows=2)
    load_adam(reloaded, saved)
    step_loss = sum(p.square().sum() for p in reloaded.agent.parameters())
    step_loss.backward()
    reloaded.optimizer.step()
    assert all(
        float(reloaded.optimizer.state[p]["step"].item()) == 2.0
        for p in reloaded.agent.parameters()
    )

    unfused = Learner(
        Policy.from_config(model, space=space),
        "mps",
        minibatch_rows=2,
        fused_adam=False,
    )
    assert unfused.optimizer.param_groups[0]["fused"] is False


LEARNING = DampedPolicyLearning(
    gradient="damped_policy",
    advantage_quantile=0.5,
    reference_forward_kl=0.002,
    min_advantage=0,
    max_grad_norm=0.01,
)


@pytest.fixture(scope="module")
def captured() -> tuple[PolicyCheckpoint, RolloutBatch]:
    return captured_rollout()


def test_nonfinite_advantage_keeps_the_failed_rows_and_legal_support() -> None:
    valid = np.array([[True, False], [True, True]])
    behavior = np.array([[0.0, -np.inf], [-np.log(2), -np.log(2)]], np.float32)
    advantages = np.array([0.5, np.nan], np.float32)
    with pytest.raises(NumericalError, match="nonfinite_advantages") as caught:
        damped_policy_loss(
            from_numpy(np.zeros_like(behavior)),
            from_numpy(np.array([0, 1])),
            from_numpy(advantages),
            from_numpy(behavior),
            from_numpy(np.exp(behavior)),
            from_numpy(valid),
            clip=0.2,
            collection_kl=0.1,
            tau=0.05,
        )
    evidence = caught.value.tensors
    for field, expected in {
        "failed": [False, True],
        "valid": valid,
        "advantages": advantages,
    }.items():
        np.testing.assert_array_equal(to_numpy(evidence[field]), expected)


# Amplify the nearly zero forward KL so it is measurable in the float32 loss.
@pytest.mark.parametrize(
    ("term", "penalty_weight"), [("reference_forward_kl", 100.0), ("logit_z_loss", 1.0)]
)
def test_actor_filtered_penalty_matches_its_reported_value(
    term: Literal["reference_forward_kl", "logit_z_loss"],
    penalty_weight: float,
    captured: tuple[PolicyCheckpoint, RolloutBatch],
) -> None:
    weights, batch = captured
    # Fresh policy logits are near uniform. Increase their spread so the
    # comparison exercises a KL penalty above float32 cancellation noise.
    policy_readout = "score.2.weight"
    weights = replace(
        weights,
        parameters={
            **weights.parameters,
            policy_readout: 200 * weights.parameters[policy_readout],
        },
    )
    results: list[UpdateDiagnostics] = []
    for coefficient in (0.0, penalty_weight):
        learning = LEARNING.model_copy(
            update={"filter_scope": "actor", term: coefficient}
        )
        learner = Learner(
            restore_policy(weights),
            "cpu",
            minibatch_rows=batch.actions.size,
            execution_rows=2,
            bootstrap_rows=1,
        )
        results.append(update_damped_iteration(learner, batch, learning, 1))
    control, regularized = results
    assert 0 < regularized["actor_exposures"] < regularized["critic_exposures"]
    assert regularized[term] == control[term] > 0
    assert regularized["policy_loss"] - control["policy_loss"] == pytest.approx(
        penalty_weight * regularized[term], rel=1e-2
    )
