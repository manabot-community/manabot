"""Distributional critic heads: math, checkpoints, Torch/MLX parity, and self-play."""

from pathlib import Path

from etude.train.tracking import track
import numpy as np
import pytest
import torch

from manabot.backends.inference import load_evaluator
from manabot.backends.torch import rl, runtime
from manabot.backends.torch.checkpoint import load_policy, save_policy
from manabot.eval.agent_loader import mlx_available
from manabot.eval.value_lens import LensCapture, capture_root_pack, score_root_pack
from manabot.infra.identity import file_sha256
from manabot.policy.checkpoint import (
    policy_architecture,
    read_policy_checkpoint,
    training_input,
)
from manabot.policy.config import PolicyConfig
from manabot.policy.input import program_vocabulary
from manabot.policy.rows import PolicySpace
from manabot.policy.value_head import (
    SCALAR_VALUE_HEAD,
    WDL_VALUE_HEAD,
    ValueHeadConfig,
    hl_gauss_value_head,
    value_head_of,
)
from manabot.recipes.builders import gray_ogre_self_play
from manabot.training.learning import DampedPolicyLearning, LearnerDecisionSchedule
from manabot.training.loops.self_play import CLOCKS, self_play
from manabot.training.state.policy_sources import learner_digest
import managym
from tests.fixtures.input_nodes import enable_messages, reordered_opt_rows


def test_value_head_config_validation_and_scalar_metadata_compatibility() -> None:
    model = PolicyConfig(32, 4, 2, program_depth=2, backbone="rmsnorm_swiglu")
    vocab = program_vocabulary(model.card_frames)

    assert policy_architecture(model, SCALAR_VALUE_HEAD) == policy_architecture(model)
    assert "value_head" not in policy_architecture(model, SCALAR_VALUE_HEAD)
    assert training_input(model, vocab, SCALAR_VALUE_HEAD) == training_input(
        model, vocab
    )

    wdl_arch = policy_architecture(model, WDL_VALUE_HEAD)
    assert wdl_arch["value_head"] == {"kind": "categorical_wdl"}
    assert training_input(model, vocab, WDL_VALUE_HEAD) != training_input(model, vocab)

    hl = hl_gauss_value_head()
    assert hl.output_dim == 21
    assert hl.bin_width == pytest.approx(0.1)
    assert hl.sigma == pytest.approx(0.075)
    centers = hl.hl_gauss_centers()
    assert centers.shape == (21,)
    assert centers[0] == pytest.approx(-1.0)
    assert centers[10] == pytest.approx(0.0)
    assert centers[-1] == pytest.approx(1.0)
    assert ValueHeadConfig.from_metadata(hl.to_metadata()) == hl

    with pytest.raises(ValueError, match="bins >= 3"):
        ValueHeadConfig(kind="hl_gauss", bins=2, sigma_ratio=0.75)
    with pytest.raises(ValueError, match="does not accept"):
        ValueHeadConfig(kind="categorical_wdl", bins=3)


def test_hl_gauss_targets_expectation_and_loss_gradients() -> None:
    head = hl_gauss_value_head(bins=21, sigma_ratio=0.75)
    edges = torch.from_numpy(head.hl_gauss_edges())
    centers = torch.from_numpy(head.hl_gauss_centers())

    targets = torch.tensor([-1.0, -0.5, 0.0, 0.5, 1.0], dtype=torch.float32)
    probs = rl.hl_gauss_probabilities(targets, edges, head.sigma)
    assert probs.shape == (5, 21)
    assert torch.all(probs >= 0)
    torch.testing.assert_close(probs.sum(-1), torch.ones(5), atol=1e-6, rtol=0)
    # Interior targets recover exact expectation; boundary targets stay bounded in [-1, 1].
    means = (probs * centers).sum(-1)
    torch.testing.assert_close(means[1:4], targets[1:4], atol=1e-3, rtol=0)
    assert -1.0 <= float(means[0]) < -0.95
    assert 0.95 < float(means[-1]) <= 1.0
    torch.testing.assert_close(probs[0], probs[-1].flip(0), atol=1e-6, rtol=0)

    # Minimum cross-entropy occurs at log(probs) with zero gradient; perturbed logits step down.
    logits = torch.zeros((5, 21), dtype=torch.float32, requires_grad=True)
    loss = rl.hl_gauss_value_loss(logits, targets, edges=edges, sigma=head.sigma)
    assert loss.shape == (5,)
    assert torch.isfinite(loss).all()
    loss.mean().backward()
    assert logits.grad is not None and torch.isfinite(logits.grad).all()
    assert logits.grad.abs().max() > 0


@pytest.mark.parametrize(
    "value_head",
    [
        pytest.param(WDL_VALUE_HEAD, id="wdl"),
        pytest.param(hl_gauss_value_head(), id="hl-gauss-21"),
    ],
)
def test_checkpoint_round_trip_and_torch_mlx_parity(
    tmp_path: Path, value_head: ValueHeadConfig
) -> None:
    config = PolicyConfig(
        32, 4, 2, encoder="transformer", program_depth=2, backbone="rmsnorm_swiglu"
    )
    space = PolicySpace(card_frames=config.card_frames)
    torch.manual_seed(701)
    policy = runtime.create_policy(space, config, value_head=value_head).eval()
    enable_messages(policy)
    assert value_head_of(policy) == value_head
    assert policy.value[-1].out_features == value_head.output_dim

    rows = reordered_opt_rows(card_frames=config.card_frames).select(slice(0, 3))
    prepared = policy.prepare(rows, inference=True)
    ref_logits, ref_values = policy.evaluate(prepared)
    assert ref_values.shape == (len(rows),)
    assert np.all(np.isfinite(ref_values))
    assert np.all((ref_values >= -1.0) & (ref_values <= 1.0))

    path = tmp_path / f"{value_head.kind}.safetensors"
    save_policy(policy, space, path, player_configs=None, extra=None)
    checkpoint = read_policy_checkpoint(path)
    assert checkpoint.value_head == value_head

    reloaded, reloaded_space = load_policy(path)
    assert reloaded_space == space
    assert value_head_of(reloaded) == value_head
    got_logits, got_values = reloaded.evaluate(prepared)
    np.testing.assert_allclose(got_logits, ref_logits, atol=1e-5, rtol=1e-5)
    np.testing.assert_allclose(got_values, ref_values, atol=1e-5, rtol=1e-5)

    torch_eval = load_evaluator(path, "float32", device="cpu")
    eval_logits, eval_values = torch_eval.forward(torch_eval.prepare(rows))
    np.testing.assert_allclose(
        np.where(prepared.legal, eval_logits, -1e8), ref_logits, atol=1e-5, rtol=1e-5
    )
    np.testing.assert_allclose(eval_values, ref_values, atol=1e-5, rtol=1e-5)

    if mlx_available():
        for precision, atol, rtol in (("float32", 1e-4, 1e-4), ("bf16", 3e-3, 3e-2)):
            mlx_eval = load_evaluator(path, precision, device="mlx")
            mlx_logits, mlx_values = mlx_eval.forward(mlx_eval.prepare(rows))
            assert mlx_values.shape == (len(rows),)
            np.testing.assert_allclose(
                np.where(prepared.legal, mlx_logits, -1e8),
                ref_logits,
                atol=atol,
                rtol=rtol,
            )
            np.testing.assert_allclose(mlx_values, ref_values, atol=atol, rtol=rtol)


@pytest.mark.parametrize(
    ("value_head", "filter_scope"),
    [
        pytest.param(SCALAR_VALUE_HEAD, "actor_critic", id="scalar-filtered"),
        pytest.param(WDL_VALUE_HEAD, "actor", id="wdl-all-rows"),
        pytest.param(hl_gauss_value_head(), "actor_critic", id="hl-gauss-filtered"),
        pytest.param(hl_gauss_value_head(), "actor", id="hl-gauss-all-rows"),
    ],
)
def test_self_play_distributional_value_heads_and_value_lens(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    value_head: ValueHeadConfig,
    filter_scope: str,
) -> None:
    monkeypatch.setenv("ETUDE_TRACK_DIR", str(tmp_path / "track"))
    monkeypatch.setenv("ETUDE_EXPERIMENT", "test_value_head")
    monkeypatch.setenv("ETUDE_RUN", f"{value_head.kind}-{filter_scope}@1")
    monkeypatch.setenv("ETUDE_SEED", "1")
    base = gray_ogre_self_play(horizon=2)
    assert base.match is not None
    settings = base.model_copy(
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
            "value_head": value_head,
            "match": base.match.model_copy(update={"decklists": "closed"}),
            "learning": DampedPolicyLearning(
                gradient="damped_policy",
                decision_schedule=LearnerDecisionSchedule(transitions=1024),
                tau_scale=0.1,
                advantage_quantile=0.75,
                min_advantage=0.01,
                minibatch_rows=4,
                epochs=1,
                filter_scope=filter_scope,
                ema=0.99,
                ema_warmup=True,
            ),
            "batch_closure": "exact-quota",
            "transitions": 2,
            "streams": 2,
            "workers": 1,
            "threads": 1,
            "checkpoint_every": 1,
            "checkpoint_weights": "ema",
            "checkpoint_learner": False,
        }
    )
    if value_head.kind == "scalar":
        default_settings = settings.model_copy(update={"value_head": SCALAR_VALUE_HEAD})
        assert learner_digest(settings) == learner_digest(default_settings)
    else:
        scalar_settings = settings.model_copy(update={"value_head": SCALAR_VALUE_HEAD})
        assert learner_digest(settings) != learner_digest(scalar_settings)

    with track(clocks=CLOCKS) as run:
        ckpt = self_play(settings, run, updates=1)
    assert ckpt.name == "00000001-ema.safetensors"
    assert read_policy_checkpoint(ckpt).value_head == value_head

    # Exported EMA checkpoint works cleanly with Value Lens scoring.
    evaluator = load_evaluator(ckpt, "float32", device="cpu")
    ogre = managym.Deck({"Mountain": 8, "Gray Ogre": 8})
    pack, _ = capture_root_pack(
        evaluator,
        file_sha256(ckpt),
        [(ogre, ogre)],
        LensCapture(games=2, roots=2, streams=2, pilot=2, half=2, seed=42),
    )
    reports = score_root_pack(evaluator, pack, streams=2, continuations=("parent",))
    overall = reports["parent"].slices["overall"]
    assert overall.n == 2
    assert np.isfinite(overall.gap_mse)
    assert np.isfinite(overall.brier)
    assert np.isfinite(overall.ece_pp)
    assert overall.brier == pytest.approx(overall.gap_mse + overall.irreducible_var)
