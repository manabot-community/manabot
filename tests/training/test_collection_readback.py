"""Torch collection admits outputs before committing a sampling group."""

import numpy as np
import pytest
import torch

import manabot.backends.torch.collection as collection
from manabot.backends.torch.collection import CollectionError, CollectionSession
from manabot.backends.torch.scene_policy import ScenePolicy
from manabot.infra.profiler import Profiler
from manabot.policy.prepare import Prepared
from manabot.policy.rows import PolicyRows
from manabot.verify.text_observation import priority_root


def decisions(agent: ScenePolicy) -> PolicyRows:
    env = priority_root(("Plains", "Island", "Swamp", "Mountain"), ())
    rows = agent.observation_space.encode(env)
    return PolicyRows.concatenate([rows] * 3)


@pytest.mark.parametrize(
    "device",
    [
        "cpu",
        pytest.param(
            "cuda",
            marks=pytest.mark.skipif(
                not torch.cuda.is_available(), reason="CUDA required"
            ),
        ),
    ],
)
@pytest.mark.parametrize(
    "failure",
    [
        "empty_legal_support",
        "nonfinite_legal_logits",
        "nonfinite_legal_logs",
        "nonfinite_collection_values",
    ],
)
def test_rejected_chunk_keeps_diagnostics_and_rng(
    device: str, failure: str, monkeypatch: pytest.MonkeyPatch
) -> None:
    agent = ScenePolicy(16, 2, depth=1).to(device)
    rows = decisions(agent)
    widths: list[int] = []
    forward = agent.forward_distribution

    def corrupt_tail(
        obs: Prepared[torch.Tensor], *, inference: collection.Inference
    ) -> tuple[torch.Tensor, torch.Tensor]:
        logits, values = forward(obs, inference=inference)
        widths.append(len(logits))
        if len(logits) == 1:
            if failure == "empty_legal_support":
                obs.legal.fill_(False)
            elif failure == "nonfinite_legal_logits":
                logits[:, 0] = torch.nan
            elif failure == "nonfinite_legal_logs":
                logits[:, 0] = torch.finfo(logits.dtype).max
                logits[:, 1] = -torch.finfo(logits.dtype).max
            elif failure == "nonfinite_collection_values":
                values.fill_(torch.nan)
        return logits, values

    monkeypatch.setattr(agent, "forward_distribution", corrupt_tail)
    session = CollectionSession(device=device, seed=17)
    rng = session.snapshot_rng()
    with (
        session.scope(agent) as scope,
        pytest.raises(CollectionError, match=failure) as caught,
    ):
        scope.sample(rows, Profiler(), execution_rows=2)
    assert widths == [2, 1, 1]
    tensors = caught.value.tensors
    assert tensors["failed"].any() and len(tensors["valid"]) == 1
    assert caught.value.rows == rows.select(slice(2, 3))
    if failure == "nonfinite_collection_values":
        assert tensors["values"].isnan().all()
    else:
        assert len(tensors["logits"]) == 1
    assert torch.equal(session.snapshot_rng(), rng)


@pytest.mark.skipif(not torch.cuda.is_available(), reason="CUDA required")
def test_cuda_collection_defers_sync_until_readback(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    agent = ScenePolicy(16, 2, depth=1).to("cuda")
    rows = decisions(agent)
    session = CollectionSession(device="cuda", seed=17)
    readback = collection.readback
    previous = torch.cuda.get_sync_debug_mode()
    copies = 0

    def allow_readback(*tensors: torch.Tensor) -> tuple[np.ndarray, ...]:
        nonlocal copies
        assert torch.cuda.get_sync_debug_mode() == 2
        copies += 1
        torch.cuda.set_sync_debug_mode(previous)
        return readback(*tensors)

    monkeypatch.setattr(collection, "readback", allow_readback)
    with session.scope(agent) as scope:
        try:
            torch.cuda.set_sync_debug_mode("error")
            sampled = scope.sample(rows, Profiler(), execution_rows=2)
        finally:
            torch.cuda.set_sync_debug_mode(previous)
    assert copies == 1 and sampled.outcomes is None
    assert sampled.actions.dtype == np.int64
    np.testing.assert_array_equal(
        sampled.logprobs, sampled.log_probabilities[np.arange(3), sampled.actions]
    )
    assert np.isfinite(sampled.values).all()
