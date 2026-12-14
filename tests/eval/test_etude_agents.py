"""Evaluation workers own verified checkpoints and synchronous policy logits."""

from pathlib import Path

from etude.checkpoints import CheckpointRef
from etude.records import ArtifactRef
import numpy as np
import pytest
import torch

from manabot.backends import inference
from manabot.backends.torch.checkpoint import save_policy
from manabot.backends.torch.scene_policy import ScenePolicy
from manabot.eval import agent_loader
from manabot.eval.agent_loader import EvalTarget, load_with_precision, select_device
from manabot.infra.config import ModelConfig
from manabot.infra.identity import file_sha256
from manabot.policy.rows import PolicyRows
from manabot.sim.registration import (
    ETUDE_COMPUTE_CLASS,
    EvalPrecision,
    etude_compute_class,
)
from manabot.verify.text_observation import priority_root


def policy_ref(tmp_path: Path) -> CheckpointRef:
    model = ScenePolicy(16, 2, depth=1)
    with torch.no_grad():
        model.value[-1].weight.zero_()
        model.value[-1].bias.fill_(2.0)
    path = tmp_path / "policy.safetensors"
    save_policy(model, model.observation_space, path, player_configs=None)
    return CheckpointRef(
        address="fixture/policy",
        artifact=ArtifactRef(
            uri=path.as_uri(), sha256=file_sha256(path), size_bytes=path.stat().st_size
        ),
    )


def test_loader_batches_live_decisions_and_clips_signed_critic(tmp_path: Path) -> None:
    ref = policy_ref(tmp_path)
    evaluator = inference.load_evaluator(ref.path, device="cpu")
    space = evaluator.policy.observation_space
    rows = [
        space.encode(priority_root(hand, ("Mountain",)))
        for hand in [("Lightning Bolt",), ("Lightning Bolt", "Command the Stage")]
    ]
    batch = evaluator.prepare(PolicyRows.concatenate(rows))
    logits, values = evaluator.forward(batch)
    assert logits.shape == batch.legal.shape and logits.dtype == np.float32
    assert np.isneginf(logits[~batch.legal]).all()
    np.testing.assert_array_equal(values, np.ones(2))
    for i, row in enumerate(rows):
        single = evaluator(evaluator.prepare(row))
        np.testing.assert_allclose(logits[i], single[0], atol=1e-5, rtol=1e-5)


def test_select_device_order_and_override(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.delenv("MANABOT_EVAL_DEVICE", raising=False)
    monkeypatch.delenv("ETUDE_EVAL_DEVICE", raising=False)
    monkeypatch.setattr(inference.platform, "system", lambda: "Linux")
    monkeypatch.setattr(torch.cuda, "is_available", lambda: True)
    monkeypatch.setattr(torch.backends.mps, "is_available", lambda: True)
    monkeypatch.setattr(inference, "mlx_available", lambda: True)
    assert select_device() == "cuda"

    monkeypatch.setattr(torch.cuda, "is_available", lambda: False)
    assert select_device() == "mlx"

    monkeypatch.setattr(inference, "mlx_available", lambda: False)
    assert select_device() == "mps"

    monkeypatch.setattr(torch.backends.mps, "is_available", lambda: False)
    assert select_device() == "cpu"

    monkeypatch.setenv("MANABOT_EVAL_DEVICE", "cpu")
    monkeypatch.setattr(torch.cuda, "is_available", lambda: True)
    monkeypatch.setattr(torch.backends.mps, "is_available", lambda: True)
    assert select_device() == "cpu"

    monkeypatch.setenv("MANABOT_EVAL_DEVICE", "mlx")
    monkeypatch.setattr(inference, "mlx_available", lambda: True)
    assert select_device() == "mlx"
    monkeypatch.setattr(inference, "mlx_available", lambda: False)
    with pytest.raises(ValueError, match=r"MLX is unavailable.*uv sync --extra mlx"):
        select_device()

    monkeypatch.setattr(inference, "mlx_available", lambda: True)
    monkeypatch.setenv("MANABOT_EVAL_DEVICE", "mps")
    assert select_device() == "mps"
    monkeypatch.setattr(torch.backends.mps, "is_available", lambda: False)
    with pytest.raises(ValueError, match="MPS is unavailable"):
        select_device()

    monkeypatch.setenv("MANABOT_EVAL_DEVICE", "cuda")
    monkeypatch.setattr(torch.cuda, "is_available", lambda: False)
    with pytest.raises(ValueError, match="CUDA is unavailable"):
        select_device()

    monkeypatch.setenv("MANABOT_EVAL_DEVICE", "tpu")
    assert select_device("cpu") == "cpu"
    with pytest.raises(ValueError, match=r"--device.*CUDA is unavailable"):
        select_device("cuda")
    with pytest.raises(ValueError, match=r"cuda, mlx, mps, cpu"):
        select_device()


def test_apple_mlx_selection_does_not_import_torch(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    from builtins import __import__ as real_import

    def import_module(name: str, *args: object, **kwargs: object) -> object:
        assert name != "torch"
        return real_import(name, *args, **kwargs)  # type: ignore[arg-type]

    monkeypatch.delenv("MANABOT_EVAL_DEVICE", raising=False)
    monkeypatch.setattr(inference.platform, "system", lambda: "Darwin")
    monkeypatch.setattr(inference, "mlx_available", lambda: True)
    monkeypatch.setenv("ETUDE_EVAL_DEVICE", "metal")
    monkeypatch.setattr("builtins.__import__", import_module)
    assert select_device() == "mlx"


def test_missing_mlx_extra_falls_back_to_mps(monkeypatch: pytest.MonkeyPatch) -> None:
    def missing_extra(name: str) -> None:
        assert name == "mlx"
        raise ImportError("mlx extra is unavailable")

    monkeypatch.delenv("MANABOT_EVAL_DEVICE", raising=False)
    monkeypatch.setattr(inference.platform, "system", lambda: "Darwin")
    monkeypatch.setattr(inference.platform, "machine", lambda: "arm64")
    monkeypatch.setenv("ETUDE_EVAL_DEVICE", "metal")
    monkeypatch.setattr(inference, "resolve", missing_extra)
    monkeypatch.setattr(torch.cuda, "is_available", lambda: False)
    monkeypatch.setattr(torch.backends.mps, "is_available", lambda: True)
    assert select_device() == "mps"


@pytest.mark.parametrize("target", ["cpu", "cuda"])
def test_etude_device_is_overridden_only_by_manabot_or_explicit_device(
    monkeypatch: pytest.MonkeyPatch, target: EvalTarget
) -> None:
    monkeypatch.delenv("MANABOT_EVAL_DEVICE", raising=False)
    monkeypatch.setattr(inference, "device_available", lambda _: True)
    monkeypatch.setenv("ETUDE_EVAL_DEVICE", target)
    assert select_device() == target
    monkeypatch.setenv("ETUDE_EVAL_DEVICE", "tpu")
    with pytest.raises(ValueError, match="unknown ETUDE_EVAL_DEVICE"):
        select_device()
    monkeypatch.setenv("MANABOT_EVAL_DEVICE", "mps")
    assert select_device() == "mps"
    assert select_device("mlx") == "mlx"


@pytest.mark.parametrize(
    ("device", "width", "heads", "attention", "expected"),
    [
        ("cuda", 152, 19, True, "float32"),
        ("cuda", 160, 8, True, "float32"),
        ("cuda", 160, 4, True, "bf16"),
        ("cuda", 288, 8, True, "float32"),
        ("cuda", 384, 8, True, "bf16"),
        ("cuda", 384, 8, False, "float32"),
        ("mlx", 152, 19, True, "float32"),
        ("mlx", 160, 8, True, "bf16"),
        ("mlx", 384, 8, True, "bf16"),
        ("mps", 384, 8, True, "float32"),
        ("cpu", 384, 8, True, "float32"),
    ],
)
def test_recommended_evaluation_precision(
    device: agent_loader.EvalTarget,
    width: int,
    heads: int,
    attention: bool,
    expected: EvalPrecision,
) -> None:
    model = ModelConfig(
        hidden_dim=width, num_attention_heads=heads, attention_on=attention
    )
    assert agent_loader.recommended_eval_precision(device, model) == expected


@pytest.mark.parametrize(
    ("device", "width", "expected"),
    [("mlx", 152, "float32"), ("mlx", 160, "bf16"), ("cuda", 160, "float32")],
)
def test_recommended_scene_precision(
    device: EvalTarget, width: int, expected: EvalPrecision
) -> None:
    from manabot.policy.config import PolicyConfig

    assert (
        agent_loader.recommended_eval_precision(
            device, PolicyConfig(width, heads=4, depth=1)
        )
        == expected
    )


@pytest.mark.parametrize("device", ["cuda", "mlx"])
def test_auto_evaluation_precision_requires_bf16_support(
    monkeypatch: pytest.MonkeyPatch, device: agent_loader.EvalTarget
) -> None:
    model = ModelConfig(hidden_dim=384, num_attention_heads=8)
    monkeypatch.setattr(inference, "bf16_supported", lambda _: False)
    assert agent_loader.resolve_eval_precision(device, model) == "float32"
    monkeypatch.setattr(inference, "bf16_supported", lambda _: True)
    assert agent_loader.resolve_eval_precision(device, model) == "bf16"


def test_mlx_rejects_unknown_precision_before_loading(tmp_path: Path) -> None:
    with pytest.raises(ValueError, match="unsupported eval precision 'fp16'"):
        inference.load_evaluator(
            tmp_path / "missing.safetensors",
            "fp16",  # type: ignore[arg-type]
            device="mlx",
        )


def test_mps_bf16_checks_availability_before_macos(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    def check_macos(major: int, minor: int) -> bool:
        assert torch.backends.mps.is_available()
        assert (major, minor) == (14, 0)
        return False

    monkeypatch.setattr(torch.backends.mps, "is_macos_or_newer", check_macos)
    monkeypatch.setattr(torch.backends.mps, "is_available", lambda: False)
    with pytest.raises(ValueError, match="requires an available MPS device"):
        agent_loader.validate_eval_precision("mps", "bf16")

    monkeypatch.setattr(torch.backends.mps, "is_available", lambda: True)
    with pytest.raises(ValueError, match="requires macOS 14.0 or newer"):
        agent_loader.validate_eval_precision("mps", "bf16")


def test_declared_precision_compute_classes_and_loader_guards(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    assert etude_compute_class() == ETUDE_COMPUTE_CLASS == "etude-policy-f32-auto-v1"
    assert etude_compute_class("tf32") == "etude-policy-tf32-auto-v1"
    assert etude_compute_class("bf16") == "etude-policy-bf16-auto-v1"
    with pytest.raises(ValueError, match="unsupported eval precision"):
        etude_compute_class("fp16")  # type: ignore[arg-type]

    ref = policy_ref(tmp_path)
    monkeypatch.setenv("MANABOT_EVAL_DEVICE", "cpu")
    with pytest.raises(ValueError, match="precision tf32 requires CUDA"):
        load_with_precision(ref, "tf32")
    with pytest.raises(ValueError, match="precision bf16 requires CUDA, MLX, or MPS"):
        load_with_precision(ref, "bf16")

    monkeypatch.setenv("MANABOT_EVAL_DEVICE", "tpu")
    assert callable(load_with_precision(ref, "float32", device="cpu"))


@pytest.mark.parametrize("device", ["mps", "mlx"])
def test_loader_apple_gpu_matches_cpu_logits_and_supports_bf16(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    device: str,
) -> None:
    if device == "mlx" and not agent_loader.mlx_available():
        pytest.skip("requires Apple Silicon and the MLX extra")
    if device == "mps" and not torch.backends.mps.is_available():
        pytest.skip("requires Apple MPS")
    torch.set_num_threads(1)
    torch.manual_seed(74)
    ref = policy_ref(tmp_path)
    cpu_forward = inference.load_evaluator(ref.path, device="cpu")
    space = cpu_forward.policy.observation_space
    combined = cpu_forward.prepare(
        space.encode(priority_root(("Lightning Bolt",), ("Mountain",)))
    )
    cpu_logits = cpu_forward(combined)

    monkeypatch.setenv("MANABOT_EVAL_DEVICE", device)
    forward = load_with_precision(ref, "float32")
    logits = forward(combined)
    assert logits.shape == combined.legal.shape and logits.dtype == np.float32
    assert np.isneginf(logits[~combined.legal]).all()
    np.testing.assert_allclose(
        logits[combined.legal], cpu_logits[combined.legal], atol=1e-4, rtol=1e-4
    )

    with pytest.raises(ValueError, match="precision tf32 requires CUDA"):
        load_with_precision(ref, "tf32")

    if device == "mlx" or torch.backends.mps.is_macos_or_newer(14, 0):
        bf16_forward = load_with_precision(ref, "bf16")
        bf16_logits = bf16_forward(combined)
        assert (
            bf16_logits.shape == combined.legal.shape
            and bf16_logits.dtype == np.float32
        )
        assert np.isfinite(bf16_logits[combined.legal]).all()
        assert np.isneginf(bf16_logits[~combined.legal]).all()
