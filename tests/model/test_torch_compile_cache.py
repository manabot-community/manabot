"""Two-tier portable Inductor cache: invalidation contract, local persistence, and R2 sync."""

from collections import defaultdict
from dataclasses import dataclass
import json
import os
from pathlib import Path
import subprocess
import sys
from time import perf_counter
from typing import Literal
from unittest.mock import patch

import pytest
import torch

from manabot.backends.torch import compile_cache
from manabot.backends.torch.policy import Inference, Policy
from manabot.policy.input import JaggedPrograms
from manabot.policy.prepare import Prepared
from tests.fixtures.input_nodes import reordered_opt_rows


@dataclass
class FakeCacheInfo:
    artifacts: dict[str, list[str]]


class FakeRemoteStorage:
    """In-memory stand-in for R2 `etude.storage.Storage`."""

    def __init__(self, *, fail_get: bool = False, fail_put: bool = False) -> None:
        self.objects: dict[str, bytes] = {}
        self.gets: list[str] = []
        self.puts: list[str] = []
        self.fail_get = fail_get
        self.fail_put = fail_put

    def get(self, key: str) -> bytes:
        self.gets.append(key)
        if self.fail_get:
            raise RuntimeError("simulated remote read failure")
        if key not in self.objects:
            raise FileNotFoundError(key)
        return self.objects[key]

    def put(self, key: str, data: bytes) -> None:
        self.puts.append(key)
        if self.fail_put:
            raise RuntimeError("simulated remote write failure")
        self.objects[key] = data


def test_cache_key_tracks_gpu_and_forward_source() -> None:
    cpu = torch.device("cpu")
    policy = Policy(16, 2, depth=1)

    def key(gpu, digest):
        with (
            patch.object(compile_cache, "_gpu_identity", return_value=gpu),
            patch.object(
                compile_cache, "_installed_source_sha256", return_value=digest
            ),
        ):
            return compile_cache.cache_key(policy, cpu).digest

    l4 = ([8, 9], "L4")
    assert len({key(l4, "a"), key(l4, "b"), key(([8, 9], "L40S"), "a")}) == 3


def test_envelope_verifies_integrity_and_rejects_corruption() -> None:
    agent = Policy(8, 2, depth=1)
    key = compile_cache.cache_key(agent, torch.device("cpu"))
    payload = b"inductor-megacache-payload-bytes"
    packed = compile_cache.pack_envelope(key, payload, artifact_count=3)

    header, got = compile_cache.unpack_envelope(packed, key.digest)
    assert got == payload
    assert header["artifact_count"] == 3

    with pytest.raises(ValueError, match="magic"):
        compile_cache.unpack_envelope(b"BADMAGIC" + packed[8:], key.digest)
    with pytest.raises(ValueError, match="key mismatch"):
        compile_cache.unpack_envelope(packed, "0" * 64)
    corrupted = packed[:-1] + bytes([packed[-1] ^ 0xFF])
    with pytest.raises(ValueError, match="sha256 mismatch"):
        compile_cache.unpack_envelope(corrupted, key.digest)


def test_two_tier_r2_to_local_and_cross_process_reuse(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """First machine compiles & uploads to R2; fresh machine pulls from R2 and caches locally;
    subsequent process on that machine hits local disk even with R2 disabled."""
    compile_cache.reset_cache_state()
    remote = FakeRemoteStorage()
    agent = Policy(8, 2, depth=1)
    key = compile_cache.cache_key(agent, torch.device("cpu"))
    machine_a_dir = tmp_path / "machine_a"
    machine_b_dir = tmp_path / "machine_b"

    # Machine A: cold miss -> compile -> persist locally + publish to R2.
    monkeypatch.setenv("MANABOT_COMPILE_CACHE", "1")
    monkeypatch.setenv("MANABOT_COMPILE_CACHE_DIR", str(machine_a_dir))
    monkeypatch.setenv("MANABOT_COMPILE_CACHE_URI", "r2://manabot/cache/torch-compile")
    monkeypatch.setenv("MANABOT_COMPILE_CACHE_REMOTE", "1")

    with (
        patch.object(compile_cache, "_remote_storage", return_value=remote),
        patch.object(
            torch.compiler,
            "save_cache_artifacts",
            return_value=(b"megacache-v1", FakeCacheInfo({"inductor": ["a", "b"]})),
        ),
    ):
        assert compile_cache.load_cache(key) == 0
        assert remote.gets == [key.filename]
        compile_cache.flush_compile_caches()
        assert (machine_a_dir / key.filename).is_file()
        assert remote.puts == [key.filename]

    # Machine B (fresh local dir): pulls from R2, writes locally, hot-loads into Torch.
    compile_cache.reset_cache_state()
    monkeypatch.setenv("MANABOT_COMPILE_CACHE_DIR", str(machine_b_dir))
    loaded_blobs: list[bytes] = []

    def fake_load(blob: bytes) -> FakeCacheInfo:
        loaded_blobs.append(blob)
        return FakeCacheInfo({"inductor": ["a", "b"]})

    with (
        patch.object(compile_cache, "_remote_storage", return_value=remote),
        patch.object(torch.compiler, "load_cache_artifacts", side_effect=fake_load),
    ):
        assert compile_cache.load_cache(key) == 2
        assert loaded_blobs == [b"megacache-v1"]
        assert (machine_b_dir / key.filename).is_file()

    # Machine B, second process (different entry point, R2 offline): instant local hit!
    compile_cache.reset_cache_state()
    loaded_blobs.clear()
    remote_gets_before = len(remote.gets)
    monkeypatch.setenv("MANABOT_COMPILE_CACHE_REMOTE", "0")

    with (
        patch.object(compile_cache, "_remote_storage", return_value=remote),
        patch.object(torch.compiler, "load_cache_artifacts", side_effect=fake_load),
    ):
        assert compile_cache.load_cache(key) == 2
        assert loaded_blobs == [b"megacache-v1"]
        assert len(remote.gets) == remote_gets_before

    # Monotonic guard: a smaller compile (1 artifact) does NOT clobber the 2-artifact file,
    # while a richer compile (4 artifacts) updates local + R2.
    monkeypatch.setenv("MANABOT_COMPILE_CACHE_REMOTE", "1")
    with (
        patch.object(compile_cache, "_remote_storage", return_value=remote),
        patch.object(
            torch.compiler,
            "save_cache_artifacts",
            return_value=(b"smaller", FakeCacheInfo({"inductor": ["a"]})),
        ),
    ):
        compile_cache.flush_compile_caches()
        assert (machine_b_dir / key.filename).read_bytes() == remote.objects[
            key.filename
        ]
        assert len(remote.puts) == 1

    with (
        patch.object(compile_cache, "_remote_storage", return_value=remote),
        patch.object(
            torch.compiler,
            "save_cache_artifacts",
            return_value=(
                b"richer-v2",
                FakeCacheInfo({"inductor": ["a", "b", "c"], "aot_autograd": ["d"]}),
            ),
        ),
    ):
        compile_cache.flush_compile_caches()
        header, payload = compile_cache.unpack_envelope(
            (machine_b_dir / key.filename).read_bytes(), key.digest
        )
        assert payload == b"richer-v2"
        assert header["artifact_count"] == 4
        assert len(remote.puts) == 2


def test_corrupt_local_file_self_heals_and_remote_errors_are_nonfatal(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    compile_cache.reset_cache_state()
    agent = Policy(8, 2, depth=1)
    key = compile_cache.cache_key(agent, torch.device("cpu"))
    cache_dir = tmp_path / "cache"
    cache_dir.mkdir()
    bad_file = cache_dir / key.filename
    bad_file.write_bytes(b"corrupt-partial-bytes")

    monkeypatch.setenv("MANABOT_COMPILE_CACHE", "1")
    monkeypatch.setenv("MANABOT_COMPILE_CACHE_DIR", str(cache_dir))
    monkeypatch.setenv("MANABOT_COMPILE_CACHE_URI", "r2://manabot/cache/torch-compile")
    failing_remote = FakeRemoteStorage(fail_get=True, fail_put=True)

    with (
        patch.object(compile_cache, "_remote_storage", return_value=failing_remote),
        patch.object(
            torch.compiler,
            "save_cache_artifacts",
            return_value=(
                b"fresh-blob",
                FakeCacheInfo(defaultdict(list, inductor=["x"])),
            ),
        ),
    ):
        # Bad local file is evicted; remote read failure degrades cleanly to miss.
        assert compile_cache.load_cache(key) == 0
        assert not bad_file.exists()
        # Local save still succeeds even when remote upload fails.
        compile_cache.flush_compile_caches()
        assert bad_file.is_file()


def test_cache_env_disables_local_and_remote(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    compile_cache.reset_cache_state()
    monkeypatch.setenv("MANABOT_COMPILE_CACHE", "0")
    monkeypatch.setenv("MANABOT_COMPILE_CACHE_DIR", str(tmp_path))
    agent = Policy(8, 2, depth=1)
    key = compile_cache.cache_key(agent, torch.device("cpu"))
    assert compile_cache.load_cache(key) == 0
    with patch.object(torch.compiler, "save_cache_artifacts") as save:
        compile_cache.flush_compile_caches()
    save.assert_not_called()
    assert list(tmp_path.iterdir()) == []


def test_flush_serializes_once_for_all_used_keys(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    compile_cache.reset_cache_state()
    monkeypatch.setenv("MANABOT_COMPILE_CACHE", "1")
    monkeypatch.setenv("MANABOT_COMPILE_CACHE_DIR", str(tmp_path))
    monkeypatch.setenv("MANABOT_COMPILE_CACHE_REMOTE", "0")
    agent = Policy(8, 2, depth=1)
    device = torch.device("cpu")
    keys = [
        compile_cache.cache_key(agent, device),
        compile_cache.cache_key(Policy(16, 2, depth=1), device),
    ]
    for key in keys:
        assert compile_cache.load_cache(key) == 0
    with patch.object(
        torch.compiler,
        "save_cache_artifacts",
        return_value=(b"whole-process", FakeCacheInfo({"inductor": ["a", "b"]})),
    ) as save:
        compile_cache.flush_compile_caches()
    save.assert_called_once_with()
    for key in keys:
        header, payload = compile_cache.unpack_envelope(
            (tmp_path / key.filename).read_bytes(), key.digest
        )
        assert header["artifact_count"] == 2
        assert payload == b"whole-process"
    compile_cache.reset_cache_state()


def test_load_reports_installed_artifacts_not_header_count(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    compile_cache.reset_cache_state()
    monkeypatch.setenv("MANABOT_COMPILE_CACHE", "1")
    monkeypatch.setenv("MANABOT_COMPILE_CACHE_DIR", str(tmp_path))
    key = compile_cache.cache_key(Policy(16, 2, depth=1), torch.device("cpu"))
    (tmp_path / key.filename).write_bytes(
        compile_cache.pack_envelope(key, b"partial", artifact_count=5)
    )
    with patch.object(
        torch.compiler,
        "load_cache_artifacts",
        return_value=FakeCacheInfo({"inductor": ["one"]}),
    ) as load:
        assert compile_cache.load_cache(key) == 1
        assert compile_cache.load_cache(key) == 1
    load.assert_called_once_with(b"partial")
    assert "loaded only 1 of 5 compile cache artifacts" in caplog.text
    compile_cache.reset_cache_state()


def _policy_replay() -> None:
    """Child process uses real Inductor and exits normally to publish MegaCache."""
    from torch._dynamo.utils import counters

    from manabot.backends.torch.arrays import on_device
    from tests.model.test_policy_compile import _cpu_packed_attention

    torch.manual_seed(609)
    torch.set_num_threads(1)
    model = Policy(16, 2, depth=1, program_depth=1)
    rows = reordered_opt_rows()
    readings = {}
    with patch("manabot.backends.torch.policy.attend_jagged", _cpu_packed_attention):
        inference = Inference(model, compiled=True)
        for size in (1, 2):
            obs = on_device(model.prepare_admitted(rows.select(slice(0, size))), "cpu")
            assert isinstance(obs, Prepared)
            table = obs.programs
            assert isinstance(table.schedule, JaggedPrograms)
            with torch.no_grad():
                counters["inductor"].clear()
                tokens = model._run_compiled_program_tokens(table, table.schedule)
                if size == 1:
                    readings["collection_programs"] = dict(counters["inductor"])
                programs = model._pool_programs(table, tokens)
                counters["inductor"].clear()
                inference.score_board(obs.graph, programs, max(obs.graph.node_lengths))
                readings[f"board_{size}"] = dict(counters["inductor"])
            if size == 1:
                counters["inductor"].clear()
                model._run_compiled_program_tokens(
                    table, table.schedule
                ).sum().backward()
                readings["learner_programs"] = dict(counters["inductor"])
    print(json.dumps(readings))


def _policy_cuda_replay() -> None:
    """Exercise real collection and learner dispatch on the same fixed rows."""
    from torch._dynamo import config
    from torch._dynamo.utils import counters

    from manabot.backends.torch.arrays import on_device
    from manabot.backends.torch.collection import CollectionSession
    from manabot.backends.torch.learner import Learner
    from manabot.infra.profiler import Profiler

    torch.manual_seed(609)
    torch.set_num_threads(1)
    model = Policy(64, 4, depth=1, program_depth=1, card_frames=True)
    learner = Learner(model, "cuda", minibatch_rows=4, precision="bf16")
    session = CollectionSession(device="cuda", precision="bf16", seed=609)
    rows = reordered_opt_rows(card_frames=True)
    program_calls = 0
    program_graphs = 0
    original = model._run_compiled_program_tokens

    def count_programs(table, schedule):
        nonlocal program_calls, program_graphs
        before = counters["stats"]["unique_graphs"]
        result = original(table, schedule)
        program_calls += 1
        program_graphs += counters["stats"]["unique_graphs"] - before
        return result

    readings = {}
    with (
        config.patch(fail_on_recompile_limit_hit=True),
        patch.object(model, "_run_compiled_program_tokens", count_programs),
    ):
        for update, sizes in enumerate(((1, 2), (3, 4)), 1):
            for path in ("collection", "learner"):
                counters["inductor"].clear()
                counters["stats"].clear()
                program_calls = program_graphs = 0
                start = perf_counter()
                if path == "collection":
                    with session.scope(model) as collection:
                        inference = collection.inference
                        assert isinstance(inference, Inference)
                        assert inference.compiled and not inference.card_vectors
                        for size in sizes:
                            collection.sample(
                                rows.select(slice(size % 2, size % 2 + size)),
                                Profiler(),
                            )
                        assert inference.card_vectors
                else:
                    for size in sizes:
                        obs = on_device(
                            model.prepare_admitted(
                                rows.select(slice(size % 2, size % 2 + size))
                            ),
                            "cuda",
                        )
                        assert isinstance(obs, Prepared)
                        assert obs.programs.card_batch is not None
                        assert isinstance(
                            obs.programs.card_batch.programs.schedule, JaggedPrograms
                        )
                        with learner.forward_precision():
                            logits, value = model.forward_distribution(obs)
                        learner.accumulate(
                            logits.float().square().mean() + value.square().mean(),
                            first=True,
                        )
                        grad = model.transformer[0].qkv.weight.grad
                        assert (
                            grad is not None
                            and grad.isfinite().all()
                            and grad.count_nonzero()
                        )
                torch.cuda.synchronize()
                readings[f"u{update}_{path}"] = {
                    **counters["inductor"],
                    "program_calls": program_calls,
                    "program_graphs": program_graphs,
                    "graphs": counters["stats"]["unique_graphs"],
                    "seconds": perf_counter() - start,
                }
    assert not counters["graph_break"], counters["graph_break"]
    print(json.dumps(readings))


@pytest.mark.parametrize(
    "device",
    [
        "cpu",
        pytest.param(
            "cuda",
            marks=pytest.mark.skipif(
                not torch.cuda.is_available() or not torch.cuda.is_bf16_supported(),
                reason="CUDA BF16 required",
            ),
        ),
    ],
)
def test_policy_megacache_replays_all_bodies_in_a_fresh_process(
    tmp_path: Path, device: Literal["cpu", "cuda"]
) -> None:
    def run(phase: str):
        entry = "_policy_cuda_replay" if device == "cuda" else "_policy_replay"
        child = subprocess.run(
            [
                sys.executable,
                "-c",
                f"from tests.model.test_torch_compile_cache import {entry}; {entry}()",
            ],
            env={
                **os.environ,
                "MANABOT_TORCH_COMPILE": "1",
                "MANABOT_COMPILE_CACHE": "1",
                "MANABOT_COMPILE_CACHE_REMOTE": "0",
                "MANABOT_COMPILE_CACHE_DIR": str(tmp_path / "mega"),
                "TORCHINDUCTOR_CACHE_DIR": str(tmp_path / phase / "inductor"),
                "TRITON_CACHE_DIR": str(tmp_path / phase / "triton"),
                "TORCHINDUCTOR_FX_GRAPH_CACHE": "1",
                "TORCHINDUCTOR_FX_GRAPH_REMOTE_CACHE": "0",
                "TORCHINDUCTOR_AUTOGRAD_REMOTE_CACHE": "0",
                "TORCHINDUCTOR_COMPILE_THREADS": "2" if device == "cuda" else "1",
            },
            text=True,
            capture_output=True,
            timeout=240 if device == "cuda" else 180,
        )
        assert child.returncode == 0, child.stdout + child.stderr
        return json.loads(child.stdout.splitlines()[-1])

    cold, warm = run("cold"), run("warm")
    assert len(list((tmp_path / "mega").glob("*.megacache"))) == 1
    if device == "cuda":
        print(json.dumps({"cold": cold, "warm": warm}, sort_keys=True))
        for path, bound, calls in (("collection", 4, 3), ("learner", 2, 4)):
            assert cold[f"u1_{path}"].get("fxgraph_cache_miss", 0) > 0
            assert warm[f"u1_{path}"].get("fxgraph_cache_hit", 0) > 0
            for phase in (cold, warm):
                first, later = phase[f"u1_{path}"], phase[f"u2_{path}"]
                assert first["program_calls"] >= calls
                assert later["program_calls"] >= calls
                assert 0 < first["program_graphs"] <= bound
                assert later["graphs"] == 0, later
            assert warm[f"u1_{path}"].get("fxgraph_cache_miss", 0) == 0
            assert warm[f"u1_{path}"].get("fxgraph_cache_bypass", 0) == 0
        return
    for body in ("collection_programs", "board_1", "board_2", "learner_programs"):
        assert cold[body].get("fxgraph_cache_miss", 0) > 0, (body, cold)
        assert warm[body].get("fxgraph_cache_hit", 0) > 0, (body, warm)
        assert warm[body].get("fxgraph_cache_miss", 0) == 0, (body, warm)
