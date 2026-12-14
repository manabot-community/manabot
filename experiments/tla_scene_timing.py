"""Time the TLA policy and trace the first retained learner minibatch.

Reproduce the pre-R14 and v11 comparison at 5660c4d58a. Its pinned scorers
require the native bindings and preparation code from that revision.
"""

from __future__ import annotations

from collections.abc import Iterator, Sequence
from contextlib import ExitStack, contextmanager
from copy import deepcopy
from dataclasses import dataclass
from decimal import Decimal
from hashlib import sha256
import json
from pathlib import Path
import socket
from statistics import median
from typing import TYPE_CHECKING, Any, Literal, TypedDict
from unittest.mock import patch

from etude.eval.source import source_commit
from etude.jobs import TrainingJob
from etude.train.tracking import track
import numpy as np
from pydantic import BaseModel

from experiments import tla_frontier as frontier
from experiments.gpu_packing_bench import probe_hardware
from manabot.experiment.setup import machine_setup
from scripts.bench_training_update import BenchmarkConfig, UpdateRow, measure_run

if TYPE_CHECKING:
    import torch

    from manabot.backends.torch.learner import Learner
    from manabot.backends.torch.policy import Policy
    from manabot.backends.torch.rollout import AdmittedRollout
    from manabot.policy.prepare import Prepared
    from manabot.training.learning import Precision
    from manabot.training.rollout.actions import ActionRows

SEED = 60901
# The arm labels and receipt keys identify the original throughput study.
SCORER = "scene"
PARITY_CHECK = (
    "uv run --no-sync --with pytest==9.0.2 python -m pytest -qs "
    "tests/training/test_policy_self_play.py "
    "-k policy_collection_and_learner_agree_at_training_sizes\n"
)
FORWARD_PHASE = "Learning/Minibatches/Forward and loss"


class TimingConfig(BaseModel):
    device: Literal["cpu", "cuda"] = "cuda"


@dataclass(frozen=True)
class Arm:
    updates: int
    execution_rows: int
    size: frontier.SizeLabel = frontier.SMALL
    minibatch_rows: int | None = None

    @property
    def label(self) -> str:
        return f"{SCORER}-{self.size}-{self.execution_rows}"


def timing_arms(config: TimingConfig) -> Iterator[Arm]:
    if config.device == "cpu":
        yield Arm(1, 16)
        return
    yield Arm(5, 16)
    for rows in (64, 128, 256):
        yield Arm(5, rows, minibatch_rows=256)
    yield Arm(5, 64, frontier.LARGE, minibatch_rows=256)


class Reading(BenchmarkConfig):
    trace_out: Path | None = None


def reading(config: TimingConfig, arm: Arm) -> Reading:
    smoke = config.device == "cpu"
    settings = frontier.settings(
        frontier.FrontierConfig(
            size=arm.size,
            updates=arm.updates,
            device=config.device,
            streams=2 if smoke else 16,
            workers=2 if smoke else 4,
            checkpoint_every=arm.updates,
            checkpoint_weights="raw",
            unreadable_threshold=0.01,
        ),
    )
    settings.collection_rows = arm.execution_rows
    settings.learner_rows = arm.execution_rows
    assert arm.minibatch_rows is None or arm.minibatch_rows >= arm.execution_rows
    settings.learning = settings.learning.model_copy(
        update={"minibatch_rows": arm.minibatch_rows}
    )
    return Reading(settings=settings, updates=arm.updates)


def weight_digest(agent: "Policy") -> str:
    digest = sha256()
    for name, parameter in sorted(agent.state_dict().items()):
        digest.update(name.encode() + b"\0")
        digest.update(parameter.detach().cpu().numpy().tobytes())
    return digest.hexdigest()


def trace_minibatch(
    out: Path,
    agent: "Policy",
    admitted: "AdmittedRollout",
    indexes: np.ndarray,
    device: "torch.device",
    precision: "Precision",
    weights: str,
) -> None:
    """Trace a warmed forward/backward without touching learner gradients or Adam."""
    import torch
    from torch.nn import functional as F
    from torch.profiler import ProfilerActivity, profile, record_function

    from manabot.backends.torch.arrays import transfer
    from manabot.backends.torch.learner import forward_precision
    from manabot.backends.torch.rl import policy_logs

    rows = admitted.batch.observations(indexes).observation
    out.mkdir(parents=True, exist_ok=True)

    def score() -> tuple[int, int]:
        with record_function("Prepare observations"):
            host = agent.prepare_admitted(rows)
        with record_function("Transfer observations"):
            prepared, transferred, copies = transfer(host, device)
        with record_function("Learner forward"), forward_precision(precision, device):
            logits, values = agent.forward_distribution(prepared)
        with record_function("Learner backward"):
            logs = policy_logs(logits.float(), prepared.legal)
            legal = logs.masked_fill(~prepared.legal, 0)
            loss = legal.square().mean() + values.float().square().mean()
            torch.autograd.grad(loss, tuple(agent.parameters()), allow_unused=True)
        return transferred, copies

    sdpa_widths: set[int] = set()
    sdpa = F.scaled_dot_product_attention

    def record_width(
        query: torch.Tensor,
        key: torch.Tensor,
        value: torch.Tensor,
        attn_mask: torch.Tensor | None = None,
    ) -> torch.Tensor:
        sdpa_widths.update(part.shape[-1] for part in (query, key, value))
        return sdpa(query, key, value, attn_mask=attn_mask)

    # Capture the actual padded inputs during warmup, outside the timed trace.
    with patch.object(F, "scaled_dot_product_attention", record_width):
        score()
    # Program attention uses the learned width. Board attention pads an
    # extra channel for log multiplicity, which is what the receipt measures.
    width, heads = agent.config.width, agent.config.heads
    (sdpa_head_dim,) = sdpa_widths - {width // heads}
    activities = [ProfilerActivity.CPU]
    if device.type == "cuda":
        torch.cuda.synchronize(device)
        activities.append(ProfilerActivity.CUDA)
    with profile(activities=activities) as trace:
        transferred, copies = score()
        if device.type == "cuda":
            torch.cuda.synchronize(device)
    trace.export_chrome_trace(str(out / "learner.json.gz"))
    events = trace.key_averages()
    receipt = {
        "device": str(device),
        "precision": precision,
        "row_indexes": indexes.tolist(),
        "weights_sha256": weights,
        "width": width,
        "heads": heads,
        "learned_head_dim": width // heads,
        "sdpa_head_dim": sdpa_head_dim,
        "observation_bytes": transferred,
        "observation_copies": copies,
        "attention_ops": {
            event.key: event.count
            for event in events
            if "attention" in event.key or "sdpa" in event.key
        },
        "events": [
            {
                "name": event.key,
                "calls": event.count,
                "cpu_us": event.cpu_time_total,
                "self_cpu_us": event.self_cpu_time_total,
                "device_us": event.device_time_total,
                "self_device_us": event.self_device_time_total,
            }
            for event in events
        ],
    }
    (out / "sdpa_receipt.json").write_text(json.dumps(receipt, indent=2) + "\n")


@contextmanager
def trace_learner(config: Reading) -> Iterator[None]:
    """Profile the first learner execution chunk of the separate diagnostic update."""

    from manabot.backends.torch.policy import Policy
    from manabot.backends.torch.rollout import AdmittedRollout

    out = config.trace_out
    assert out is not None
    original = AdmittedRollout.rows
    traced = False

    def rows(
        self: AdmittedRollout, indexes: np.ndarray, device: torch.device
    ) -> tuple[Prepared[torch.Tensor], ActionRows]:
        nonlocal traced
        if not traced:
            traced = True
            # Keep the diagnostic out of the learner's execution caches.
            assert isinstance(self.agent, Policy)
            current = deepcopy(self.agent)
            trace_minibatch(
                out / SCORER,
                current,
                self,
                indexes,
                device,
                config.settings.precision,
                weight_digest(current),
            )
        return original(self, indexes, device)

    with patch.object(AdmittedRollout, "rows", rows):
        yield
    if not traced:
        raise RuntimeError("diagnostic update never prepared a learner execution chunk")


def run_reading(config: Reading) -> None:
    from manabot.backends.torch.compile import eager_forward
    from manabot.training.loops import self_play as execution

    original_step = execution.step

    def record_step(
        settings: execution.SelfPlay,
        learner: Learner[Policy],
        ema: Policy | None,
        collector: execution.Collector,
        counts: execution.Counts,
        rng: np.random.Generator,
        **options: Any,  # Forward the self-play loop's keyword arguments untouched.
    ) -> dict[str, object]:
        # Read the production profiler's entry count; no new timer or GPU sync.
        node = learner.profiler.node_cache.get(FORWARD_PHASE)
        before = node.count if node else 0
        with ExitStack() as stack:
            if config.trace_out is not None and counts.updates + 1 == config.updates:
                stack.enter_context(trace_learner(config))
            row = original_step(
                settings, learner, ema, collector, counts, rng, **options
            )
        node = learner.profiler.node_cache.get(FORWARD_PHASE)
        row["learner_forwards"] = (node.count if node else 0) - before
        return row

    with (
        eager_forward(),
        patch.object(execution, "step", record_step),
        track(clocks=execution.CLOCKS, config=config) as run,
    ):
        execution.self_play(config.settings, run, updates=config.updates)


class TimingSummary(TypedDict):
    active_ms_per_row: float
    phase_ms_per_row: dict[str, float]
    optimizer_steps: int
    learner_rows_per_forward: float | None
    collected_rows: int
    learner_forwards: int
    optimizer_exposures: int
    peak_allocated_cuda_bytes: int | None


def timing_summary(rows: Sequence[UpdateRow]) -> TimingSummary:
    """Per-update rates over collected rows and independent nested phase medians."""
    active = [
        1000 * (row["time/collection"] + row["time/learning"]) / row["rows"]
        for row in rows
    ]
    forwards = sum(row["learner_forwards"] for row in rows)
    exposures = sum(row["optimizer_exposures"] for row in rows)
    allocations = (
        int(row["memory/peak_allocated_cuda_bytes"])
        for row in rows
        if "memory/peak_allocated_cuda_bytes" in row
    )
    return {
        "active_ms_per_row": median(active),
        "phase_ms_per_row": {
            key: median(1000 * row[key] / row["rows"] for row in rows if key in row)
            for key in sorted(
                {key for row in rows for key in row if key.startswith("time/")}
            )
        },
        "optimizer_steps": sum(int(row["numerical/optimizer_steps"]) for row in rows),
        "learner_rows_per_forward": exposures / forwards if forwards else None,
        "collected_rows": int(sum(row["rows"] for row in rows)),
        "learner_forwards": int(forwards),
        "optimizer_exposures": int(exposures),
        "peak_allocated_cuda_bytes": max(allocations, default=None),
    }


def train_timing(config: TimingConfig) -> None:
    import torch

    hardware = probe_hardware()
    if config.device == "cuda":
        gpu = torch.cuda.get_device_properties(0)
        if gpu.name != "NVIDIA L4":
            raise ValueError(f"this timing job needs an NVIDIA L4, found {gpu.name}")
        hardware["gpu_uuid"] = str(gpu.uuid)
    readings: list[dict[str, object]] = []
    receipt: dict[str, object] = {
        "host": socket.gethostname(),
        "hardware": hardware,
        "source_commit": source_commit([__file__]),
        "mode": "l4" if config.device == "cuda" else "smoke",
        "readings": readings,
    }
    workloads: list[dict[str, object]] = []
    receipt["workloads"] = workloads
    with track(clocks=["readings"], config=config) as run:
        out = run.out / "timing.json"
        for index, arm in enumerate(timing_arms(config), 1):
            result = measure_run(
                reading(config, arm), run_reading, seed=run.seed, timeout=900
            )
            # Each fresh process has its own warmup. The one-update CPU smoke
            # exercises receipt writing without supplying a warm timing point.
            warm = result["rows"][1:]
            summary = timing_summary(warm) if warm else None
            readings.append(
                {
                    "scorer": SCORER,
                    "arm": arm.label,
                    "block": 1,
                    "execution_mode": "eager",
                    "settings": result["recipe_settings"],
                    "seed": run.seed,
                    "rows": result["rows"],
                    "warm": summary,
                }
            )
            if summary is not None:
                workloads.append(
                    {
                        "size": arm.size,
                        "execution_rows": arm.execution_rows,
                        "minibatch_rows": arm.minibatch_rows,
                        "scorers": {SCORER: summary},
                    }
                )
            out.write_text(json.dumps(receipt, indent=2) + "\n")
            metrics = (
                {"active_ms_per_row": summary["active_ms_per_row"]} if summary else {}
            )
            run.log({"arm": arm.label, **metrics}, readings=index)
        updates = 2 if config.device == "cuda" else 1
        diagnostic = reading(config, Arm(updates, 16)).model_copy(
            update={"trace_out": run.out / "profiles"}
        )
        measure_run(diagnostic, run_reading, seed=run.seed, timeout=900)


def timing_job(revision: str) -> TrainingJob[TimingConfig]:
    return TrainingJob(
        name="timing",
        train=train,
        config=TimingConfig(),
        smoke=TimingConfig(device="cpu"),
        seeds=(SEED,),
        repo=str(frontier.ROOT),
        revision=revision,
        setup=machine_setup(" --extra artifacts") + PARITY_CHECK,
        max_hours=1,
        max_usd=Decimal("1.50"),
        max_attempts=1,
    )


def train(config: TimingConfig) -> None:
    # Local Etude attempts load the entry point with runpy. Resolve the child
    # config and function from their importable module for the timing workers.
    from experiments.tla_scene_timing import train_timing

    train_timing(config)
