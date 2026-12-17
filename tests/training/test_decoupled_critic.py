"""Tests for decoupled long-horizon and asymmetric privileged critic training."""

from pathlib import Path

from etude.train.tracking import track
import numpy as np
import pytest
import torch

from manabot.backends.torch.arrays import on_device
from manabot.backends.torch.checkpoint import load_policy
from manabot.backends.torch.decoupled_critic import (
    PrivilegedValueHead,
    create_decoupled_critic,
    forward_with_value_features,
    frozen_parameters,
    restore_trainer_state,
    save_trainer_state,
)
from manabot.backends.torch.policy import Policy
from manabot.policy.config import PolicyConfig
from manabot.recipes.builders import gray_ogre_self_play
from manabot.training.decoupled_critic import DecoupledCriticConfig
from manabot.training.learning import DampedPolicyLearning, LearnerDecisionSchedule
from manabot.training.loops.self_play import CLOCKS, SelfPlay, self_play
from manabot.training.state.game_errors import GameErrorPolicy


def _tiny_settings(decoupled: DecoupledCriticConfig | None) -> SelfPlay:
    base = gray_ogre_self_play(horizon=2)
    assert base.match is not None
    return base.model_copy(
        update={
            "policy": PolicyConfig(
                width=32,
                heads=2,
                depth=1,
                encoder="transformer",
                card_frames=False,
                program_depth=2,
                mlp_mult=2,
                backbone="rmsnorm_swiglu",
            ),
            "match": base.match.model_copy(update={"decklists": "closed"}),
            "learning": DampedPolicyLearning(
                gradient="damped_policy",
                decision_schedule=LearnerDecisionSchedule(transitions=128),
                advantage_quantile=0.5,
                min_advantage=0.0,
                minibatch_rows=4,
                epochs=1,
                ema=0.9,
                ema_warmup=True,
            ),
            "decoupled_critic": decoupled,
            "batch_closure": "exact-quota",
            "transitions": 2,
            "streams": 2,
            "workers": 1,
            "threads": 1,
            "checkpoint_every": 1,
            "checkpoint_weights": "ema",
            "checkpoint_learner": False,
            "game_errors": GameErrorPolicy(recover_capacity=True),
        }
    )


def test_forward_with_value_features_matches_policy_forward(tmp_path: Path) -> None:
    cfg = _tiny_settings(None)
    policy = Policy.from_config(cfg.policy, space=cfg.policy_space)
    policy.eval()

    from contextlib import closing

    from manabot.env.failures import RecordedVectorEnv, vector_rows
    from manabot.policy.rows import step_buffers
    import managym

    setup = managym.GameSetup(
        [
            managym.PlayerConfig("a", {"Mountain": 8, "Gray Ogre": 8}),
            managym.PlayerConfig("b", {"Mountain": 8, "Gray Ogre": 8}),
        ]
    )
    buffers = step_buffers(1)
    with closing(RecordedVectorEnv(num_envs=1, seed=7, threads=1)) as env:
        env.set_step_outcomes(buffers, cfg.policy_space.settings)
        env.reset_all_into_buffers(setup)
        rows = vector_rows(cfg.policy_space, env, np.array([0], dtype=np.intp))
    prepared = on_device(policy.prepare(rows, inference=False), torch.device("cpu"))

    with torch.no_grad():
        logits_ref, value_ref = policy.forward_distribution(prepared)
        logits_got, value_got, features = forward_with_value_features(policy, prepared)

    assert torch.allclose(logits_got, logits_ref, atol=1e-6)
    assert torch.allclose(value_got, value_ref, atol=1e-6)
    assert features.shape == (1, 3 * cfg.policy.width)

    # Zero-initialized residual branch makes PrivilegedValueHead equal parent value at step 0.
    priv = PrivilegedValueHead(cfg.policy.width, uses_swiglu=cfg.policy.uses_swiglu)
    priv.base.load_state_dict(policy.value.state_dict())
    noise_opp = torch.randn_like(features)
    with torch.no_grad():
        assert torch.allclose(priv(features, noise_opp), value_ref, atol=1e-6)


def test_frozen_parameters_propagates_input_gradients_without_weight_grads() -> None:
    head = torch.nn.Sequential(
        torch.nn.Linear(6, 4), torch.nn.SiLU(), torch.nn.Linear(4, 1)
    )
    x = torch.randn(3, 6, requires_grad=True)
    with frozen_parameters(head):
        out = head(x)
        out.sum().backward()
    assert x.grad is not None and x.grad.abs().sum().item() > 0.0
    assert all(p.grad is None for p in head.parameters())
    assert all(p.requires_grad for p in head.parameters())


def _bind_track_env(
    monkeypatch: pytest.MonkeyPatch, root: Path, *, experiment: str, run: str, seed: int
) -> None:
    monkeypatch.setenv("ETUDE_HOME", str(root / "etude"))
    monkeypatch.setenv("ETUDE_OUT", str(root / "out"))
    monkeypatch.setenv("ETUDE_EXPERIMENT", experiment)
    monkeypatch.setenv("ETUDE_RUN", run)
    monkeypatch.setenv("ETUDE_SEED", str(seed))


@pytest.mark.parametrize(
    "mode",
    ["detached_mc", "privileged_distill", "aux_mc_trunk"],
)
def test_decoupled_critic_self_play_and_portable_export(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, mode: str
) -> None:
    _bind_track_env(
        monkeypatch,
        tmp_path / f"run-{mode}",
        experiment=f"test-{mode}",
        run="arm",
        seed=17,
    )
    decoupled = DecoupledCriticConfig(
        mode=mode,  # type: ignore[arg-type]
        mc_lambda=1.0,
        learning_rate=1e-3,
        rows_per_update=8,
        minibatch_rows=4,
        trunk_weight=0.25,
    )
    cfg = _tiny_settings(decoupled)
    with track(clocks=CLOCKS, config={"mode": mode}, strict=True) as run:
        ckpt = self_play(cfg, run, updates=2)
    assert ckpt.is_file()
    loaded, space = load_policy(ckpt)
    assert loaded.config == cfg.policy
    assert space == cfg.policy_space

    # Verify MLX backend also loads the exported checkpoint cleanly on Apple Silicon.
    try:
        from manabot.backends.mlx.checkpoint import MLXBackend
    except ImportError:
        return
    mlx_policy, mlx_space = MLXBackend().load_policy(ckpt)
    assert mlx_space == cfg.policy_space
    assert mlx_policy.config == cfg.policy


def test_detached_mc_leaves_trunk_identical_to_control(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    _bind_track_env(
        monkeypatch,
        tmp_path / "run-control",
        experiment="parity-ctrl",
        run="ctrl",
        seed=41,
    )
    control_cfg = _tiny_settings(None)
    with track(clocks=CLOCKS, config={"arm": "control"}, strict=True) as run_ctrl:
        ctrl_ckpt = self_play(control_cfg, run_ctrl, updates=2)

    _bind_track_env(
        monkeypatch,
        tmp_path / "run-detached",
        experiment="parity-det",
        run="det",
        seed=41,
    )
    detached_cfg = _tiny_settings(
        DecoupledCriticConfig(
            mode="detached_mc",
            mc_lambda=1.0,
            learning_rate=5e-3,
            rows_per_update=8,
            minibatch_rows=4,
        )
    )
    with track(clocks=CLOCKS, config={"arm": "detached"}, strict=True) as run_det:
        det_ckpt = self_play(detached_cfg, run_det, updates=2)

    ctrl_policy, _ = load_policy(ctrl_ckpt)
    det_policy, _ = load_policy(det_ckpt)
    # Every non-`value.*` parameter (trunk + actor) must match control identically.
    for (name_c, p_c), (name_d, p_d) in zip(
        ctrl_policy.named_parameters(), det_policy.named_parameters(), strict=True
    ):
        assert name_c == name_d
        if not name_c.startswith("value."):
            assert torch.allclose(p_c, p_d, atol=1e-6), f"trunk drifted on {name_c}"
    # Exported `value.*` weights must differ because they come from the MC head.
    assert any(
        not torch.allclose(ctrl_policy.state_dict()[k], det_policy.state_dict()[k])
        for k in ctrl_policy.state_dict()
        if k.startswith("value.")
    )


def test_decoupled_critic_resume_roundtrip(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    decoupled = DecoupledCriticConfig(
        mode="privileged_distill",
        mc_lambda=1.0,
        learning_rate=1e-3,
        rows_per_update=8,
        minibatch_rows=4,
    )
    cfg = _tiny_settings(decoupled)
    policy = Policy.from_config(cfg.policy, space=cfg.policy_space)
    trainer = create_decoupled_critic(decoupled, policy, seed=19, device="cpu")

    # Take one optimizer step so Adam moments are populated.
    hv = torch.randn(4, 3 * cfg.policy.width)
    ho = torch.randn(4, 3 * cfg.policy.width)
    assert trainer.priv_head is not None
    loss = (
        trainer.aux_head(hv).square().mean() + trainer.priv_head(hv, ho).square().mean()
    )
    loss.backward()
    trainer.optimizer.step()
    trainer.steps = 1
    trainer.ema_updates = 1

    save_dir = tmp_path / "save"
    save_dir.mkdir()
    save_trainer_state(trainer, save_dir)

    fresh = create_decoupled_critic(decoupled, policy, seed=99, device="cpu")
    restore_trainer_state(fresh, save_dir)
    assert fresh.steps == trainer.steps
    assert fresh.ema_updates == trainer.ema_updates
    for (k1, v1), (k2, v2) in zip(
        trainer.aux_head.state_dict().items(),
        fresh.aux_head.state_dict().items(),
        strict=True,
    ):
        assert k1 == k2 and torch.equal(v1, v2)
    assert fresh.priv_head is not None
    for (k1, v1), (k2, v2) in zip(
        trainer.priv_head.state_dict().items(),
        fresh.priv_head.state_dict().items(),
        strict=True,
    ):
        assert k1 == k2 and torch.equal(v1, v2)


def test_privileged_distill_end_to_end_resume(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    _bind_track_env(
        monkeypatch,
        tmp_path / "run-resume",
        experiment="test-priv-resume",
        run="priv",
        seed=53,
    )
    decoupled = DecoupledCriticConfig(
        mode="privileged_distill",
        mc_lambda=1.0,
        learning_rate=1e-3,
        rows_per_update=8,
        minibatch_rows=4,
    )
    cfg = _tiny_settings(decoupled)
    with track(
        clocks=CLOCKS, config={"mode": "privileged_distill"}, strict=True
    ) as run1:
        ckpt1 = self_play(cfg, run1, updates=1)
    assert ckpt1.name == "00000001-ema.safetensors"

    monkeypatch.setenv("ETUDE_RESUME", "1")
    monkeypatch.setenv("ETUDE_UNTIL_CLOCK", "updates")
    monkeypatch.setenv("ETUDE_UNTIL_VALUE", "2")
    with track(
        clocks=CLOCKS, config={"mode": "privileged_distill"}, strict=True
    ) as run2:
        ckpt2 = self_play(cfg, run2, updates=2)
    assert ckpt2.name == "00000002-ema.safetensors"
    loaded, _ = load_policy(ckpt2)
    assert loaded.config == cfg.policy
