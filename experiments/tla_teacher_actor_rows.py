"""Paired TLA kickstart training and held-out evaluation for MTG-575.

Read the two frozen runs at matched clocks. Reproducing training requires
the pinned source trees and their v11 kickstart teacher.
"""

from __future__ import annotations

from dataclasses import dataclass
from decimal import Decimal
import math
import os
from pathlib import Path
from typing import Literal

from etude.checkpoints import CheckpointRecord
from etude.eval.records import (
    Benchmark,
    CheckpointPlayer,
    Code,
    Environment,
    Seating,
    checkpoint_player,
)
from etude.eval.source import digest_files
from etude.jobs import EvalJob, ExperimentState, TrainingRunSummary
from etude.report import Crosstable, Matches, Report, Score
from etude.spec import Input
from etude.train.read import read

from experiments import tla_trophies as trophies
from manabot.data import load_manifest
from manabot.eval.tla_control import DEALS, held_out_deal, play_batch, trophy_heuristic
from manabot.experiment.setup import machine_setup
from manabot.recipes.tla_trophy_cohort import LARGE_40902
from manabot.sim.heuristic import HEURISTIC_VERSION
from manabot.training.panels import ML, PERF

type Arm = Literal["dense", "actor"]
type Opponents = tuple[CheckpointPlayer, CheckpointPlayer | Code]
SEEDS = (40901, 40902)
UPDATES = 40
CHECKPOINT_EVERY = 4
WALL_METRIC = "trial/checkpoint_wall_seconds"
BENCHMARK = "tla-teacher-actor-rows-agents-v1"
UPDATE_MODULE = "manabot/training/updates/damped_policy.py"
UPDATE_MODULE_DIGEST: dict[Arm, str] = {
    "dense": "7fd0fe3ec611ce0e7f557362a5c19844d7ae90c5559f0dcebc7b4bf13d49c75c",
    "actor": "ee1d257bd6cd4ffc4698b35bf81bf383b298ec771d27c67dfb9bb2c5858b72e7",
}


def inputs() -> tuple[Input, Input]:
    pools = trophies.corpus_input()
    manifest = load_manifest()
    pool_source = manifest.stored(manifest.files[trophies.POOLS])
    teacher = LARGE_40902.player(2000).checkpoint.artifact
    local = os.environ.get("MTG575_INPUTS")
    if local is not None:
        # Etude still verifies both files against the pinned digests.
        directory = Path(local).resolve()
        pool_uri = (directory / "pools.json").as_uri()
        teacher_uri = (directory / "teacher.safetensors").as_uri()
    else:
        pool_uri = pool_source.uri
        teacher_uri = teacher.uri
    return pools.model_copy(update={"uri": pool_uri}), Input(
        name="teacher.safetensors",
        key=f"sha256/{teacher.sha256}",
        sha256=teacher.sha256,
        size_bytes=teacher.size_bytes,
        uri=teacher_uri,
    )


@dataclass(frozen=True)
class TimedCheckpoint:
    record: CheckpointRecord
    seconds: float


def checkpoint_times(run: TrainingRunSummary) -> dict[int, TimedCheckpoint]:
    stored = run.stored
    if stored is None:
        raise ValueError(f"{run.address} needs stored checkpoint timings")
    points = stored.points(WALL_METRIC, clock="updates")
    if not len(points.x) and stored.blocks:
        # Etude's experiment discovery retains metric block locations and clocks.
        stored = read(stored.blocks[0].storage, stored.experiment, stored.name)
        points = stored.points(WALL_METRIC, clock="updates")
    seconds = dict(zip(points.x.tolist(), points.y.tolist(), strict=True))
    updates = tuple(range(CHECKPOINT_EVERY, UPDATES + 1, CHECKPOINT_EVERY))
    checkpoints = run.checkpoints.at("updates", *updates)
    times = [seconds.get(update, math.nan) for update in updates]
    if (
        sorted(checkpoint.at["updates"] for checkpoint in checkpoints) != list(updates)
        or any(
            not (checkpoint.file or "").endswith("-raw.safetensors")
            for checkpoint in checkpoints
        )
        or not all(math.isfinite(t) and t > 0 for t in times)
        or not all(earlier < later for earlier, later in zip(times, times[1:]))
    ):
        raise ValueError(
            f"{run.address} needs one timed raw checkpoint at each milestone"
        )
    return {
        int(record.at["updates"]): TimedCheckpoint(
            record, seconds[int(record.at["updates"])]
        )
        for record in checkpoints
    }


def endpoint(checkpoints: dict[int, TimedCheckpoint], seconds: float) -> int:
    return min(
        checkpoints,
        key=lambda update: (abs(checkpoints[update].seconds - seconds), update),
    )


def comparison_seatings(
    seed: int,
    actor: dict[int, TimedCheckpoint],
    dense: dict[int, TimedCheckpoint],
) -> list[Seating]:
    shared = min(actor[UPDATES].seconds, dense[UPDATES].seconds)
    heuristic = trophy_heuristic(HEURISTIC_VERSION)
    seatings: list[Seating] = []
    matchups: dict[tuple[str, str], tuple[str, Opponents, list[str]]] = {}
    for comparison, actor_update, dense_update in (
        ("equal-updates", UPDATES, UPDATES),
        ("equal-time", endpoint(actor, shared), endpoint(dense, shared)),
    ):
        candidate = checkpoint_player(actor[actor_update].record.ref)
        control = checkpoint_player(dense[dense_update].record.ref)
        for label, first, second in (
            ("head-to-head", candidate, control),
            ("actor-heuristic", candidate, heuristic),
            ("dense-heuristic", control, heuristic),
        ):
            key = (
                first.checkpoint.key,
                second.checkpoint.key
                if isinstance(second, CheckpointPlayer)
                else second.name,
            )
            _, _, tags = matchups.setdefault(key, (label, (first, second), []))
            tags.append(f"{comparison}-{seed}")
    for label, players, tags in matchups.values():
        seatings.extend(
            Seating(
                name=f"{tags[0]}-{label}-deal-{deal + 1}",
                players=players,
                config=held_out_deal(deal),
                games=1,
                seeds="one",
                tags=tuple(tags),
            )
            for deal in range(DEALS)
        )
    return seatings


def eval_jobs(state: ExperimentState) -> list[EvalJob]:
    finished = [
        run
        for run in state.runs
        if run.launch in UPDATE_MODULE_DIGEST
        and run.seed in SEEDS
        and run.state == "finished"
    ]
    cohort = {(run.launch, run.seed): run for run in finished}
    if len(cohort) != len(finished):
        raise ValueError(
            "the strength trial requires one finished run per arm and seed"
        )
    if len(cohort) != 2 * len(SEEDS):
        return []
    seatings = tuple(
        seating
        for seed in SEEDS
        for seating in comparison_seatings(
            seed,
            checkpoint_times(cohort["actor", seed]),
            checkpoint_times(cohort["dense", seed]),
        )
    )
    pools, _ = inputs()
    return [
        EvalJob(
            play_batch=play_batch,
            tournament=Benchmark(
                name=BENCHMARK,
                environment=Environment(
                    name=BENCHMARK,
                    files=digest_files(
                        tuple(
                            trophies.ROOT / name
                            for name in (
                                "experiments/tla_teacher_actor_rows.py",
                                "manabot/eval/tla_control.py",
                                "manabot/eval/pairing.py",
                                "manabot/eval/batch_play.py",
                                "manabot/recipes/tla_trophy_pools.py",
                            )
                        )
                    ),
                    config={
                        "pools": pools.sha256,
                        "heuristic_version": HEURISTIC_VERSION,
                    },
                ),
                seatings=seatings,
            ),
            inputs=(pools,),
            setup=machine_setup(" --extra artifacts --extra evaluation"),
            extras=("artifacts", "evaluation"),
            max_hours=3,
            max_usd=Decimal("5"),
            max_attempts=1,
        )
    ]


def report() -> Report:
    return Report(
        baseline="dense",
        score=Score(table="plays", value="score", reference=0.5, unit="games"),
        evals=tuple(
            Crosstable(
                title=f"{comparison} · seed {seed}",
                matches=Matches(tag=f"{comparison}-{seed}"),
            )
            for comparison in ("equal-updates", "equal-time")
            for seed in SEEDS
        ),
        perf=PERF,
        ml=ML,
    )
