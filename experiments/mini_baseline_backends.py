"""Read retained mini-heart baseline measurements offline with report --out DIR."""

from __future__ import annotations

import argparse
from collections.abc import Iterable, Iterator
from dataclasses import asdict, dataclass
from itertools import pairwise
import json
import math
from pathlib import Path
from typing import Any, Literal, NamedTuple

from manabot.infra.identity import file_sha256

WIDTHS = (64, 256, 384)
SEED = 25201
THREADS = 4
EXPERIMENT = "mini-baseline-backends"


@dataclass(frozen=True)
class Arm:
    backend: Literal["torch", "mlx"]
    device: Literal["cpu", "mps"]
    precision: Literal["float32", "bf16"]

    @property
    def dtype(self) -> str:
        return "bfloat16" if self.precision == "bf16" else "float32"

    @property
    def name(self) -> str:
        device = "gpu" if self.backend == "mlx" else self.device
        return f"{self.backend}-{device}-{'f32' if self.precision == 'float32' else 'bf16'}"


ARMS = (
    Arm("torch", "cpu", "float32"),
    Arm("torch", "mps", "float32"),
    Arm("torch", "mps", "bf16"),
    Arm("mlx", "mps", "float32"),
    Arm("mlx", "mps", "bf16"),
)


@dataclass(frozen=True)
class Cell:
    width: int
    order: int
    layout: str
    arm: Arm


def cells(width: int) -> Iterator[Cell]:
    """Rotate the five arms for each width and layout, keeping the recorded order."""
    for index, layout in enumerate(("padded", "bucketed")):
        offset = (2 * WIDTHS.index(width) + index) % len(ARMS)
        arms = ARMS[offset:] + ARMS[:offset]
        for order, arm in enumerate(arms, start=index * len(arms) + 1):
            yield Cell(width, order, layout, arm)


def record(path: Path) -> dict[str, Any]:
    value = json.loads(path.read_text())
    if not isinstance(value, dict):
        raise ValueError(f"expected an object in {path}")
    return value


def finite(value: object) -> bool:
    if isinstance(value, dict):
        return all(finite(item) for item in value.values())
    if isinstance(value, list):
        return all(finite(item) for item in value)
    return not isinstance(value, float) or math.isfinite(value)


def verdict(directory: Path, layout: str, arm: Arm, digest: str) -> tuple[str, str]:
    attempt_record = record(directory / "parity-attempt.json")
    path = directory / "parity.json"
    if attempt_record["status"] not in {"completed", "exit 1"} or not path.exists():
        return "rejected", attempt_record.get("detail", "missing parity output")
    proof = record(path)[arm.backend]
    failures = proof["failures"]
    if proof["execution_error"]:
        return "rejected", proof["execution_error"]
    if not (
        proof["checkpoint_sha256"] == digest
        and proof["backend"] == arm.backend
        and proof["actual_device"] == proof["requested_device"] == arm.device
        and proof["precision"] == proof["observed_forward_dtype"] == arm.dtype
        and proof["bucketed_shapes"] is (layout == "bucketed")
        and proof["requested_bucketed_shapes"] is proof["bucketed_shapes"]
        and proof["threads"] == THREADS
        and proof["step_checked"]
        and [row["index"] for row in proof["minibatches"]]
        == proof["minibatch_indices"]
        == list(range(8))
        and len(proof["collection_indices"])
        == len(set(proof["collection_indices"]))
        == 8
        and finite(proof)
        and attempt_record["status"] == ("exit 1" if failures else "completed")
    ):
        return "rejected", "incomplete or mismatched parity evidence"
    if not failures:
        return "admitted", ""
    approximate = arm.precision == "bf16" and set(failures) <= {
        "forward logits",
        "forward values",
        "collection logits",
        "collection values",
        "learner loss",
        "full gradient",
    }
    worst = max(proof["minibatches"], key=lambda batch: batch["loss_relative"])
    loss = (
        f"learner loss {worst['loss_relative']:.2%} on batch {worst['index']}"
        f" ({worst['loss_torch']:.8g} vs {worst['loss_backend']:.8g})"
    )
    detail = ", ".join(loss if f == "learner loss" else f for f in failures)
    return ("approximate" if approximate else "rejected"), detail


def step_rows(directory: Path, digest: str) -> dict[str, Any]:
    """Read only the four self_play.step rows, after the tracked process exits."""
    from etude.train.read import read

    worker_record = record(directory / "worker.json")
    data = read(directory / "track", EXPERIMENT, worker_record["run"])
    (setup,) = data.read_table("training_run", "updates")
    if setup.rows[0]["parent_sha256"] != digest:
        raise ValueError("Etude parent checkpoint differs from parity")
    rows = []
    for block in data.columns:
        for index in range(block.rows):
            row = block.row(index)
            if "time/collection" not in row.values:
                continue
            metrics = {
                key: value
                for key, value in row.values.items()
                if key.startswith(("time/", "coordinates/", "memory/", "execution/"))
                or key
                in {
                    "rows",
                    "retained",
                    "optimizer_exposures",
                    "numerical/optimizer_steps",
                }
            }
            rows.append({"update": row.clocks["updates"], **metrics})
    return worker_record | {"checkpoint_sha256": digest, "steps": rows}


def cell_receipt(
    directory: Path, cell: Cell, host: dict[str, object], digest: str
) -> dict[str, object]:
    gate, reason = verdict(directory, cell.layout, cell.arm, digest)
    return (
        host
        | asdict(cell.arm)
        | {
            "order": cell.order,
            "layout": cell.layout,
            "checkpoint_sha256": digest,
            "gate": gate,
            "reason": reason,
        }
    )


@dataclass(frozen=True)
class Rates:
    collection: float
    policy: float
    engine_share: float
    learner: float
    exposures: float
    active: float
    wall: float
    active_range: tuple[float, float]
    collection_range: tuple[float, float]
    retained_fraction: float
    optimizer_steps: int
    targets_seconds: float
    minibatch_seconds: float


def rates(steps: list[dict[str, Any]], wall: float, arm: Arm) -> Rates:
    if [s["update"] for s in steps] != [1, 2, 3, 4] or not finite(steps):
        raise ValueError("live measurement needs four finite updates")
    if not math.isfinite(wall) or wall <= 0:
        raise ValueError("live measurement needs positive finite wall seconds")
    count = 0
    for step in steps:
        if (
            step["execution/backend"],
            step["execution/device"],
            step["execution/precision"],
        ) != (arm.backend, arm.device, arm.precision):
            raise ValueError("live execution differs from parity")
        count += step["rows"]
        if count != step["coordinates/learner_transitions"]:
            raise ValueError("update workload differs from learner transitions")
    measured = steps[1:]

    def total(key: str) -> float:
        return sum(s[key] for s in measured)

    rows = total("rows")
    collection = total("time/collection")
    learning = total("time/learning")
    policy = total("time/collection/observation_preparation") + total(
        "time/collection/policy_inference_and_action_selection"
    )
    active = [s["rows"] / (s["time/collection"] + s["time/learning"]) for s in measured]
    collected = [s["rows"] / s["time/collection"] for s in measured]
    return Rates(
        collection=rows / collection,
        policy=rows / policy,
        engine_share=total("time/collection/environment_step_and_encoding")
        / collection,
        learner=rows / learning,
        exposures=total("optimizer_exposures") / learning,
        active=rows / (collection + learning),
        wall=count / wall,
        active_range=(min(active), max(active)),
        collection_range=(min(collected), max(collected)),
        retained_fraction=total("retained") / rows,
        optimizer_steps=int(total("numerical/optimizer_steps")),
        targets_seconds=total("time/learning/targets"),
        minibatch_seconds=total("time/learning/minibatches"),
    )


def verify_live_run(
    directory: Path, live: dict[str, Any], width: int, layout: str, arm: Arm
) -> None:
    """Join the timing to the worker and Etude's recorded warm-start settings."""
    worker_record = record(directory / "worker.json")
    if live["run"] != worker_record["run"]:
        raise ValueError(f"timing belongs to another run in {directory}")
    declaration = record(directory / "track" / EXPERIMENT / live["run"] / "run.json")
    settings = json.loads(declaration["config"])
    if (
        declaration["id"] != f"{EXPERIMENT}/{live['run']}"
        or declaration["seed"] != SEED
        or settings["threads"] != THREADS
        or settings["model"]["hidden_dim"] != width
        or settings["bucketed_shapes"] is not (layout == "bucketed")
        or settings["precision"] != arm.precision
        or settings["device"] != arm.device
    ):
        raise ValueError(
            f"Etude run settings differ from the parity target in {directory}"
        )


class TableRows(NamedTuple):
    throughput: str
    workload: str | None = None


def render_cell(
    root: Path, cell: Cell, host: dict[str, object], digest: str
) -> TableRows:
    """Join one parity receipt to its live timing and workload, when measured."""
    arm = cell.arm
    directory = root / cell.layout / arm.name
    receipt = cell_receipt(directory, cell, host, digest)
    if record(directory / "cell.json") != receipt:
        raise ValueError(f"cell does not match its parity evidence in {directory}")
    gate, reason = receipt["gate"], receipt["reason"]
    live_path = directory / "live.json"
    prefix = f"| {arm.name} | {gate}" + (f" (parity FAIL) {reason}" if reason else "")
    if gate == "rejected":
        if live_path.exists() or (directory / "live-attempt.json").exists():
            raise ValueError(f"timing on rejected cell {directory}")
        return TableRows(prefix + " | — | — | — | — | — | — | — | — |")
    invocation = record(directory / "live-attempt.json")
    if invocation["status"] != "completed":
        if live_path.exists():
            raise ValueError(f"timing on failed attempt {directory}")
        return TableRows(
            prefix
            + f" | — | — | — | — | — | — | — | {invocation['status']} {invocation.get('detail', '')} |"
        )
    live = record(live_path)
    if live["checkpoint_sha256"] != digest:
        raise ValueError(f"timing on different checkpoint {directory}")
    verify_live_run(directory, live, cell.width, cell.layout, arm)
    r = rates(live["steps"], invocation["wall_seconds"], arm)
    throughput = (
        prefix + f" | {r.collection:.1f} | {r.policy:.1f} | {r.engine_share:.1%} "
        f"| {r.learner:.1f} | {r.exposures:.1f} | {r.active:.1f} "
        f"({r.active_range[0]:.1f}–{r.active_range[1]:.1f}) | {r.wall:.1f} | {live['run']} |"
    )
    steps = live["steps"]
    games = ", ".join(
        str(int(after["coordinates/games"] - before["coordinates/games"]))
        for before, after in pairwise(steps)
    )
    decisions = ", ".join(str(int(s["rows"])) for s in steps[1:])
    workload = (
        f"| {cell.layout} | {arm.name} | {games} | {decisions} "
        f"| {r.collection_range[0]:.1f}–{r.collection_range[1]:.1f} "
        f"| {r.retained_fraction:.1%} | {r.optimizer_steps} "
        f"| {r.targets_seconds:.2f} | {r.minibatch_seconds:.2f} "
        f"| {live['peak_rss_bytes'] / (1024**2):.0f} |"
    )
    return TableRows(throughput, workload)


def render_report(out: Path, widths: Iterable[int]) -> str:
    lines = [
        "# Mini baseline backend throughput",
        "",
        "Rates pool updates 2–4. Wall rate includes startup, warmup and shutdown. "
        "Policy rate counts collection preparation and inference. Rates use learner decisions "
        "per second except exp/s, which counts optimizer exposures.",
    ]
    revisions = set()
    for width in widths:
        root = out / f"w{width}l2"
        host = record(root / "machine.json")
        revisions.add(host["revision"])
        source = record(root / "source.json")
        digest = source["checkpoint_sha256"]
        if (
            (host["host"], host["width"], host["seed"], host["threads"])
            != ("mini-heart", width, SEED, THREADS)
            or file_sha256(root / "capture-files.json") != source["capture_sha256"]
            or (record(root / "capture-files.json")["initial.pt"] != digest)
        ):
            raise ValueError(f"invalid capture identity at {root}")
        lines.extend(
            [
                "",
                f"## {root.name} on {host['host']}",
                "",
                f"{host['chip']}, {host['platform']}, Python {host['python']}, "
                f"Torch {host['torch']}, MLX {host['mlx']}. Four threads. "
                f"Revision `{host['revision']}`. Capture run `{source['run']}`, "
                f"checkpoint `{digest}`.",
            ]
        )
        workloads = [
            "",
            "### Measured work",
            "",
            "Games and learner decisions are listed in update order (2, 3, 4). "
            "Targets and minibatches are portions of learning time. "
            "Peak RSS covers the worker's entire lifetime.",
            "",
            "| Layout | Arm | Games | Decisions | Collect range | Retained | Adam steps "
            "| Targets (s) | Minibatches (s) | Peak RSS (MiB) |",
            "|---|---|---:|---:|---:|---:|---:|---:|---:|---:|",
        ]
        layout = None
        for cell in cells(width):
            if cell.layout != layout:
                layout = cell.layout
                lines.extend(
                    [
                        "",
                        f"### {layout.capitalize()}",
                        "",
                        "| Arm | Parity | Collect | Policy | Engine | Learn | exp/s | Active (range) | Wall | Etude run |",
                        "|---|---|---:|---:|---:|---:|---:|---:|---:|---|",
                    ]
                )
            row = render_cell(root, cell, host, digest)
            lines.append(row.throughput)
            if row.workload is not None:
                workloads.append(row.workload)
        lines.extend(workloads)
    if len(revisions) != 1:
        raise ValueError("matrix widths use different revisions")
    return "\n".join(lines)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    command = commands.add_parser("report")
    command.add_argument("--out", type=Path, required=True)
    command.add_argument("--width", type=int, choices=WIDTHS)
    args = parser.parse_args()
    print(render_report(args.out, [args.width] if args.width else WIDTHS))


if __name__ == "__main__":
    main()
