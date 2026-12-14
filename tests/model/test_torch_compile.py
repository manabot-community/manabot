"""CUDA forward compilation gating, state/EMA isolation, and Dynamo recompile hygiene."""

import pytest
import torch
from torch import nn

from manabot.backends.torch import compile as torch_compile
from manabot.backends.torch.packed_gru import packed_gru_schedule
from manabot.policy.prepare import pack


def test_compile_controls_respect_eager_scope_and_env(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.delenv("MANABOT_TORCH_COMPILE", raising=False)
    assert torch_compile.compilation_allowed() is True

    with torch_compile.eager_forward():
        assert torch_compile.compilation_allowed() is False
    assert torch_compile.compilation_allowed() is True

    with pytest.raises(RuntimeError):
        with torch_compile.eager_forward():
            assert torch_compile.compilation_allowed() is False
            raise RuntimeError("boom")
    assert torch_compile.compilation_allowed() is True

    for disabled in ("0", "false", "no", "off", "FALSE"):
        monkeypatch.setenv("MANABOT_TORCH_COMPILE", disabled)
        assert torch_compile.compilation_allowed() is False
    monkeypatch.setenv("MANABOT_TORCH_COMPILE", "1")
    assert torch_compile.compilation_allowed() is True


def test_inductor_thread_cap_respects_env_override(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    import torch._inductor.config as inductor_config

    original = inductor_config.compile_threads
    try:
        monkeypatch.delenv("TORCHINDUCTOR_COMPILE_THREADS", raising=False)
        inductor_config.compile_threads = 32
        torch_compile._configure_inductor_threads()
        assert inductor_config.compile_threads == 4

        monkeypatch.setenv("TORCHINDUCTOR_COMPILE_THREADS", "12")
        inductor_config.compile_threads = 12
        torch_compile._configure_inductor_threads()
        assert inductor_config.compile_threads == 12
    finally:
        inductor_config.compile_threads = original


def test_packed_gru_schedule_avoids_dynamo_recompiles() -> None:
    torch.manual_seed(5)
    gru = nn.GRU(16, 16, batch_first=True)

    def step(tokens: torch.Tensor, schedule) -> torch.Tensor:
        out, hidden = packed_gru_schedule(gru, tokens * 2.0, schedule)
        return out.square().mean() + hidden.square().mean()

    compiled = torch.compile(step, backend="eager", dynamic=True)
    torch._dynamo.reset()
    torch._dynamo.utils.counters.clear()

    schedules = [
        [4, 3, 2],
        [4, 3, 2, 1],
        [5, 4],
        [3, 3, 2, 2, 1],
        [6, 5, 4, 3, 2, 1],
        [2, 2, 2, 2, 2, 2, 2],
        [7, 1],
        [5, 5, 4, 3, 2, 2, 1, 1],
        [9],
        [3, 2, 2, 1, 1, 1, 1, 1, 1],
    ]
    for lengths in schedules:
        sched = pack(lengths)
        sched_t = type(sched)(
            gather=torch.from_numpy(sched.gather),
            sizes=sched.sizes,
            unpack=torch.from_numpy(sched.unpack),
            restore=torch.from_numpy(sched.restore),
            lengths=sched.lengths,
        )
        tokens = torch.randn(sum(lengths), 16, requires_grad=True)
        gru.zero_grad()
        loss = compiled(tokens, sched_t)
        loss.backward()
        assert tokens.grad is not None and torch.isfinite(tokens.grad).all()
        assert all(
            p.grad is not None and torch.isfinite(p.grad).all()
            for p in gru.parameters()
        )

    # Pre-break + post-break frames compile once; no recompile per len(sizes).
    assert torch._dynamo.utils.counters["frames"]["total"] <= 4
