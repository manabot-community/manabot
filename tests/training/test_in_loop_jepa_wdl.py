"""Unit and smoke tests for in-loop Action-Effect JEPA and 3-bin WDL (actor_critic)."""

from __future__ import annotations

from decimal import Decimal
from pathlib import Path

from etude.checkpoints import CheckpointRecord
from etude.jobs import Checkpoints, ExperimentState, TrainingRunSummary
from etude.records import ArtifactRef
from etude.train.tracking import track
import numpy as np
import pytest
import torch

from experiments import in_loop_jepa_wdl as exp
from manabot.backends.torch import rl, runtime
from manabot.backends.torch.checkpoint import load_policy, save_policy
from manabot.backends.torch.policy import Policy
from manabot.eval.value_lens import (
    RootRolloutResult,
    ValueLensRoot,
    summarize_value_lens,
)
from manabot.infra.config import MatchConfig
from manabot.policy.checkpoint import read_metadata, read_policy_checkpoint
from manabot.policy.config import PolicyConfig
from manabot.policy.rows import PolicySpace
from manabot.policy.value_head import (
    SCALAR_VALUE_HEAD,
    WDL_VALUE_HEAD,
    ValueHeadConfig,
    adapt_scalar_parameters_to_wdl,
    value_head_of,
)
from manabot.training.in_loop_jepa import (
    ActionEffectJepaConfig,
    ActionEffectJepaRunner,
    action_effect_jepa_loss,
)
from manabot.training.loops.self_play import CLOCKS, self_play


def test_value_head_metadata_and_scalar_to_wdl_projection(tmp_path: Path) -> None:
    assert ValueHeadConfig.from_metadata({"kind": "scalar"}) == SCALAR_VALUE_HEAD
    assert (
        ValueHeadConfig.from_metadata({"kind": "categorical_wdl"}) == WDL_VALUE_HEAD
    )

    cfg = PolicyConfig(
        width=16,
        heads=2,
        depth=1,
        encoder="transformer",
        card_frames=False,
        program_depth=2,
        backbone="rmsnorm_swiglu",
    )
    space = PolicySpace()
    scalar_policy = Policy.from_config(cfg, space=space).eval()
    ckpt_path = tmp_path / "scalar.safetensors"
    save_policy(scalar_policy, space, ckpt_path, player_configs=None)

    meta = read_metadata(ckpt_path)
    assert "value_head" not in meta["architecture"]
    ckpt = read_policy_checkpoint(ckpt_path, meta)
    assert ckpt.value_head == SCALAR_VALUE_HEAD

    # Strict load into WDL fails without explicit adaptation.
    with pytest.raises(ValueError, match="value_head"):
        runtime.create_policy(
            space, cfg, pretrained=ckpt, value_head=WDL_VALUE_HEAD
        )

    # Value-preserving adaptation preserves ordering and bounded value near step 0.
    wdl_policy = runtime.create_policy(
        space,
        cfg,
        pretrained=ckpt,
        value_head=WDL_VALUE_HEAD,
        adapt_scalar_to_wdl=True,
    ).eval()
    assert value_head_of(wdl_policy) == WDL_VALUE_HEAD
    assert tuple(wdl_policy.value[2].weight.shape) == (3, 16)

    rng = np.random.default_rng(7)
    h = torch.from_numpy(rng.normal(size=(8, 16)).astype(np.float32))
    with torch.no_grad():
        v_scalar = scalar_policy.value[2](h).squeeze(-1)
        v_wdl = rl.expected_outcome(rl.outcome_probabilities(wdl_policy.value[2](h)))
    assert torch.allclose(v_wdl, torch.tanh(1.15 * v_scalar), atol=0.03)

    # Save & reload WDL checkpoint in Torch (and MLX if available on Apple Silicon).
    wdl_path = tmp_path / "wdl.safetensors"
    save_policy(wdl_policy, space, wdl_path, player_configs=None)
    wdl_meta = read_metadata(wdl_path)
    assert wdl_meta["architecture"]["value_head"] == {"kind": "categorical_wdl"}
    reloaded, _ = load_policy(wdl_path)
    assert value_head_of(reloaded) == WDL_VALUE_HEAD
    assert torch.allclose(reloaded.value[2].weight, wdl_policy.value[2].weight)


def test_adapt_scalar_parameters_to_wdl_math() -> None:
    params = {
        "value.2.weight": np.array([[0.5, -0.25]], dtype=np.float32),
        "value.2.bias": np.array([0.2], dtype=np.float32),
    }
    adapted = adapt_scalar_parameters_to_wdl(params, scale=1.0, draw_bias=-4.0)
    assert adapted["value.2.weight"].shape == (3, 2)
    assert adapted["value.2.bias"].shape == (3,)
    np.testing.assert_allclose(adapted["value.2.weight"][0], [-0.5, 0.25])
    np.testing.assert_allclose(adapted["value.2.weight"][1], [0.0, 0.0])
    np.testing.assert_allclose(adapted["value.2.weight"][2], [0.5, -0.25])
    np.testing.assert_allclose(adapted["value.2.bias"], [-0.2, -4.0, 0.2])


def test_jepa_loss_gradients_and_state_roundtrip(tmp_path: Path) -> None:
    cfg = ActionEffectJepaConfig(loss_weight=0.25, predictor_lr_mult=10.0)
    runner = ActionEffectJepaRunner(cfg, width=16, device="cpu", fused_adam=False)
    z_t = torch.randn(4, 48, requires_grad=True)
    a_t = torch.randn(4, 64, requires_grad=True)
    target = torch.randn(4, 48, requires_grad=True)

    pred = runner.predictor(z_t, a_t)
    per_row, diag = action_effect_jepa_loss(pred, target, width=16, beta=1.0)
    loss = per_row.mean()
    loss.backward()

    assert z_t.grad is not None and torch.isfinite(z_t.grad).all()
    assert a_t.grad is not None and torch.isfinite(a_t.grad).all()
    # Target must be stop-grad inside action_effect_jepa_loss.
    assert target.grad is None
    assert -1.0 <= float(diag["jepa_cosine_sim"]) <= 1.0

    grad_norm = runner.step_predictor(3e-5)
    assert grad_norm > 0.0
    assert runner.step_count == 1

    # Save and restore predictor weights + Adam state.
    runner.save_state(tmp_path)
    restored = ActionEffectJepaRunner(cfg, width=16, device="cpu", fused_adam=False)
    restored.restore_state(tmp_path)
    assert restored.step_count == 1
    for (k1, p1), (k2, p2) in zip(
        runner.predictor.named_parameters(),
        restored.predictor.named_parameters(),
        strict=True,
    ):
        assert k1 == k2
        assert torch.equal(p1, p2)


@pytest.mark.parametrize("arm", exp.ARMS)
def test_three_arm_fixture_smoke_and_resume(
    arm: exp.Arm, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setenv("ETUDE_TRACK_DIR", str(tmp_path / f"track-{arm}"))
    monkeypatch.setenv("ETUDE_HOME", str(tmp_path / f"home-{arm}"))
    monkeypatch.setenv("ETUDE_OUT", str(tmp_path / f"out-{arm}"))
    monkeypatch.setenv("ETUDE_EXPERIMENT", "in_loop_jepa_wdl")
    monkeypatch.setenv("ETUDE_RUN", f"{arm}@94001")
    monkeypatch.setenv("ETUDE_SEED", "94001")
    cfg = exp.Config(
        arm=arm,
        fixture=True,
        device="cpu",
        updates=1,
        checkpoint_every=1,
        checkpoint_every_seconds=None,
        max_training_seconds=None,
        streams=2,
        workers=1,
        threads=1,
        rows=64,
    )
    value_head, value_loss_weight, adapt, jepa_cfg = exp._arm_auxiliary(cfg)
    resolved = exp.settings(cfg)
    with track(clocks=CLOCKS, config=cfg, strict=True) as run:
        ckpt1 = self_play(
            resolved,
            run,
            updates=1,
            value_head=value_head,
            value_loss_weight=value_loss_weight,
            adapt_scalar_to_wdl=adapt,
            jepa_config=jepa_cfg,
        )
        assert ckpt1.is_file()
    # Verify checkpoint loads cleanly and matches expected value head.
    loaded, _ = load_policy(ckpt1)
    expected_head = WDL_VALUE_HEAD if arm == "wdl-3bin-ac" else SCALAR_VALUE_HEAD
    assert value_head_of(loaded) == expected_head

    # Resume for 1 more update (verifies continuation save/restore including jepa.safetensors).
    monkeypatch.setenv("ETUDE_RESUME", "1")
    monkeypatch.setenv("ETUDE_UNTIL", "updates=2")
    with track(clocks=CLOCKS, config=cfg, strict=True) as run:
        ckpt2 = self_play(
            exp.settings(cfg),
            run,
            updates=2,
            value_head=value_head,
            value_loss_weight=value_loss_weight,
            adapt_scalar_to_wdl=adapt,
            jepa_config=jepa_cfg,
        )
        assert ckpt2.is_file()


def test_wdl_warm_start_from_scalar_checkpoint_end_to_end(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Confirm Arm 3 can warm-start directly from a saved scalar EMA checkpoint."""
    monkeypatch.setenv("ETUDE_HOME", str(tmp_path / "home"))
    monkeypatch.setenv("ETUDE_TRACK_DIR", str(tmp_path / "track-parent"))
    monkeypatch.setenv("ETUDE_OUT", str(tmp_path / "out-parent"))
    monkeypatch.setenv("ETUDE_EXPERIMENT", "in_loop_jepa_wdl")
    monkeypatch.setenv("ETUDE_RUN", "parent@94001")
    monkeypatch.setenv("ETUDE_SEED", "94001")
    parent_cfg = exp.Config(
        arm="control",
        fixture=True,
        device="cpu",
        updates=1,
        checkpoint_every=1,
        checkpoint_every_seconds=None,
        max_training_seconds=None,
        streams=2,
        workers=1,
        threads=1,
        rows=64,
    )
    with track(clocks=CLOCKS, config=parent_cfg, strict=True) as run:
        parent_ckpt = self_play(exp.settings(parent_cfg), run, updates=1)

    monkeypatch.setenv("ETUDE_TRACK_DIR", str(tmp_path / "track-wdl"))
    monkeypatch.setenv("ETUDE_OUT", str(tmp_path / "out-wdl"))
    monkeypatch.setenv("ETUDE_RUN", "wdl-3bin-ac@94001")
    wdl_cfg = parent_cfg.model_copy(update={"arm": "wdl-3bin-ac"})
    wdl_settings = exp.settings(wdl_cfg).model_copy(update={"pretrained": parent_ckpt})
    with track(clocks=CLOCKS, config=wdl_cfg, strict=True) as run:
        wdl_ckpt = self_play(
            wdl_settings,
            run,
            updates=1,
            value_head=WDL_VALUE_HEAD,
            value_loss_weight=exp.DEFAULT_WDL_VALUE_LOSS_WEIGHT,
            adapt_scalar_to_wdl=True,
        )
    loaded, _ = load_policy(wdl_ckpt)
    assert value_head_of(loaded) == WDL_VALUE_HEAD


def test_experiment_declarations_and_budget_invariants() -> None:
    assert "MSH" not in exp.TRAIN_POPULATIONS
    assert "MSH" not in exp.EVAL_POPULATIONS
    assert set(exp.SEEN_EVAL_POPULATIONS).issubset(set(exp.TRAIN_POPULATIONS))
    assert set(exp.UNSEEN_EVAL_POPULATIONS).isdisjoint(set(exp.TRAIN_POPULATIONS))

    jobs = exp.training_jobs()
    assert [j.name for j in jobs] == list(exp.ARMS)
    total_cap = sum(j.max_usd * len(j.seeds) for j in jobs)
    assert total_cap <= Decimal("15.00")
    for job in jobs:
        assert job.max_hours == exp.COLAB_LEASE_HOURS
        assert job.seeds == exp.SEEDS

    # Simulate ended runs across 2h and 4h (with JEPA at 80% transitions to test eqtrans).
    runs = []
    for seed in exp.SEEDS:
        for arm in exp.ARMS:
            scale = 0.80 if arm == "action-effect-jepa" else 1.0
            run_name = f"{arm}@{seed}"
            runs.append(
                TrainingRunSummary(
                    name=run_name,
                    line=run_name,
                    experiment="in_loop_jepa_wdl",
                    launch=arm,
                    job=arm,
                    seed=seed,
                    state="finished",
                    checkpoints=Checkpoints(
                        CheckpointRecord(
                            run=run_name,
                            line=run_name,
                            experiment="in_loop_jepa_wdl",
                            ordinal=hour,
                            file=f"out/policies/{hour * 100:08d}-ema.safetensors",
                            artifact=ArtifactRef(
                                uri=f"r2://manabot/jobs/in_loop_jepa_wdl/{run_name}/{hour}.safetensors",
                                sha256="a" * 64,
                                size_bytes=123,
                            ),
                            at={
                                "updates": float(hour * 100),
                                "training_seconds": float(hour * exp.HOUR + 10),
                                "learner_transitions": float(
                                    int(hour * 2_000_000 * scale)
                                ),
                            },
                        )
                        for hour in range(1, exp.ACTIVE_HOURS + 1)
                    ),
                )
            )
    state = ExperimentState(experiment="in_loop_jepa_wdl", runs=tuple(runs))
    evals = exp.eval_jobs(state)
    shard_names = {job.tournament.name for job in evals}
    assert shard_names == {
        "iljw-0h-parent-native",
        "iljw-2h-native",
        "iljw-4h-native",
        "iljw-4h-h2h",
        "iljw-4h-vs-parent",
        "iljw-eqtrans-h2h",
    }
    assert exp.report().tier == "experiment"


def test_value_lens_brier_and_ece_fields() -> None:
    root = ValueLensRoot(
        replay="{}",
        match=MatchConfig(
            hero_deck={"Mountain": 8, "Gray Ogre": 8},
            villain_deck={"Forest": 8, "Llanowar Elves": 8},
        ),
        seat=0,
        progress=0.5,
        full_turn=4,
        hand=(3, 3),
        creatures=(1, 1),
    )
    results = [
        RootRolloutResult(root=root, pilot=(1.0, 0.0), half_a=(1.0,), half_b=(1.0,)),
        RootRolloutResult(root=root, pilot=(1.0, 0.0), half_a=(0.0,), half_b=(0.0,)),
    ]
    rep = summarize_value_lens(np.array([0.8, 0.2]), results)
    overall = rep.slices["overall"]
    assert overall.brier == pytest.approx(0.04)
    assert overall.ece_pp == pytest.approx(20.0)
