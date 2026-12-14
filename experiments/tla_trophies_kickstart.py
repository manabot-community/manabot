"""Exploratory TLA trophy kickstarting trial: decaying forward-KL teacher loss.

Tests whether distilling from a frozen trained w64 teacher (`tla_trophies_floor/
tau-x2@40902` update 800, 0.824 vs heuristic) with a linearly decaying forward-KL
loss (`fade_updates=200`, exact zero on updates 201..400) accelerates fresh
self-play for:
- Same-architecture w64 students (`w64-ks-0.2-f200`, `w64-ks-0.5-f200`, seeds
  40901 & 40902) compared against retained R2 `tla_trophies_floor/tau-x2`
  checkpoints (no redundant fresh w64 baseline is trained).
- Cross-architecture transfer to a 17x larger fresh w160l8 student
  (`w160l8-ks-0.2-f200` vs fresh `w160l8-fresh`, seed 40902).

All arms share the `tla_trophies` + `tau_scale=0.1` recipe (7,859 train / 873
held-out TLA trophy pools, closed decklists, policy input v11, `focus_film=True`,
`stream_norm=True`, `streams=256`, `transitions=64`, `rows=512`, `workers=4`,
`threads=2`, float32 CUDA, bucketed shapes, live tokens, raw checkpoints every
50 updates).
"""

from __future__ import annotations

from collections.abc import Sequence
from dataclasses import dataclass

from etude.checkpoints import CheckpointRecord
from etude.eval.records import (
    Aligned,
    CheckpointPlayer,
    Fraction,
    Seating,
    checkpoint_player,
)
from etude.jobs import (
    EvalJob,
    ExperimentState,
    TrainingRunSummary,
)
from etude.records import ArtifactRef
from etude.report import Curve, Matches, Report, Score

from experiments import tla_frontier_snapshots as snapshots, tla_trophies as trophies
from experiments.tla_frontier import SizeLabel
from experiments.tla_trophies_floor import final_environment
from manabot.eval.card_metrics import CARD_ROLLUPS
from manabot.training.panels import ML, PERF
from manabot.training.report import behaviour_curves, head_to_head

UPDATES = 400
W64_SEEDS: tuple[int, ...] = (40901, 40902)
LARGE_SEEDS: tuple[int, ...] = (40902,)

# Frozen w64 teacher: `tla_trophies_floor/tau-x2@40902` update 800 (0.824 vs heuristic).
TEACHER_FILE = "out/policies/00000800-raw.safetensors"
TEACHER = CheckpointRecord(
    experiment="tla_trophies_floor",
    run="tau-x2@40902",
    ordinal=9,
    at={"updates": 800},
    file=TEACHER_FILE,
    artifact=ArtifactRef(
        uri=f"r2://manabot/jobs/tla_trophies_floor/tau-x2@40902/{TEACHER_FILE}",
        sha256="3456250f4fb6fe9ee8ef4fb0d2700b1196cceb97a44eac394b012a9c91a2e26f",
        size_bytes=5_671_658,
    ),
)
TEACHER_PLAYER: CheckpointPlayer = snapshots.WARM_BASELINE_TAU_X2[400]


@dataclass(frozen=True)
class Arm:
    name: str
    label: str
    size: SizeLabel
    seeds: tuple[int, ...]
    uses_teacher: bool = False


ARMS: tuple[Arm, ...] = (
    Arm(
        name="w64-ks-0.2-f200",
        label="w64 kickstart 0.2 (fade 200)",
        size="w64",
        seeds=W64_SEEDS,
        uses_teacher=True,
    ),
    Arm(
        name="w64-ks-0.5-f200",
        label="w64 kickstart 0.5 (fade 200)",
        size="w64",
        seeds=W64_SEEDS,
        uses_teacher=True,
    ),
    Arm(
        name="w160l8-fresh",
        label="w160l8 fresh (control)",
        size="w160l8",
        seeds=LARGE_SEEDS,
    ),
    Arm(
        name="w160l8-ks-0.2-f200",
        label="w160l8 kickstart 0.2 from w64 (fade 200)",
        size="w160l8",
        seeds=LARGE_SEEDS,
        uses_teacher=True,
    ),
)
ARMS_BY_NAME: dict[str, Arm] = {arm.name: arm for arm in ARMS}

HELD_OUT = "tla-kickstart-held-out-32"
HALF_TRAINING = "tla-kickstart-half-training-32"
HALF_TRAINING_SEATINGS = tuple(
    f"Kickstart half-training deal {i + 1}" for i in range(32)
)
VS_TAU_X2 = "tla-kickstart-vs-tau-x2-32"
VS_TAU_X2_TAG = "vs-tau-x2"
VS_FRESH_LARGE = "tla-kickstart-w160l8-vs-fresh-32"
VS_FRESH_LARGE_SEATINGS = tuple(
    f"Kickstart w160l8 vs fresh deal {i + 1}" for i in range(32)
)
VS_TEACHER = "tla-kickstart-vs-teacher-32"
VS_TEACHER_TAG = "vs-teacher"
H2H_UPDATES: tuple[int, ...] = (100, 200, 300, 400)


def _arm_evaluations(
    runs: Sequence[TrainingRunSummary], arm: Arm, has_fresh_large: bool
) -> list[EvalJob]:
    held_out = trophies.held_out_jobs(runs)
    if not held_out:
        return []
    (shared,) = held_out
    benchmark = shared.tournament
    env = final_environment()
    one_seed = len(arm.seeds) == 1

    def against(
        name: str,
        checkpoints: Sequence[CheckpointRecord],
        seating_names: tuple[str, ...] | None = None,
        opponent: Fraction | Aligned | None = None,
    ) -> EvalJob:
        names = seating_names or tuple(s.name for s in benchmark.seatings)
        seatings = tuple(
            seating.model_copy(
                update={
                    "name": label,
                    "games": 1 if one_seed else seating.games,
                    **({"seeds": "one"} if one_seed else {}),
                    **(
                        {}
                        if opponent is None
                        else {"players": (seating.players[0], opponent)}
                    ),
                }
            )
            for seating, label in zip(benchmark.seatings, names, strict=True)
        )
        return shared.model_copy(
            update={
                "name": name,
                "tournament": benchmark.model_copy(
                    update={
                        "name": name,
                        "environment": env,
                        "seatings": seatings,
                        "rollups": CARD_ROLLUPS,
                    }
                ),
                "checkpoints": checkpoints,
            }
        )

    half = Fraction(clock="updates", value=0.5, trained=True)
    jobs = [
        against(f"{HELD_OUT}-{arm.name}", shared.checkpoints),
        against(
            f"{HALF_TRAINING}-{arm.name}",
            shared.checkpoints,
            HALF_TRAINING_SEATINGS,
            half,
        ),
    ]

    # w64 kickstarted arms vs retained R2 tau-x2 at matched updates 100..400.
    if arm.size == "w64":
        fixed_tau: list[Seating] = []
        for run in runs:
            by_update = {
                int(c.at["updates"]): c for c in run.checkpoints if "updates" in c.at
            }
            for update in H2H_UPDATES:
                candidate = by_update.get(update)
                if candidate is None:
                    continue
                for base_seed, opponent in snapshots.BASELINE_TAU_X2[update]:
                    fixed_tau.extend(
                        seating.model_copy(
                            update={
                                "name": (
                                    f"{run.name} u{update} vs tau-x2@{base_seed} "
                                    f"deal {i + 1}"
                                ),
                                "players": (
                                    checkpoint_player(candidate.ref),
                                    opponent,
                                ),
                                "games": 1,
                                "seeds": "one",
                                "tags": (VS_TAU_X2_TAG, arm.name, f"u{update}"),
                            }
                        )
                        for i, seating in enumerate(benchmark.seatings)
                    )
        if fixed_tau:
            jobs.append(
                shared.model_copy(
                    update={
                        "name": f"{VS_TAU_X2}-{arm.name}",
                        "tournament": benchmark.model_copy(
                            update={
                                "name": f"{VS_TAU_X2}-{arm.name}",
                                "environment": env,
                                "seatings": tuple(fixed_tau),
                                "rollups": CARD_ROLLUPS,
                            }
                        ),
                        "checkpoints": (),
                    }
                )
            )

    # w160l8 kickstarted vs w160l8 fresh at matched updates 100..400.
    if arm.name == "w160l8-ks-0.2-f200" and has_fresh_large:
        matched = [c for c in shared.checkpoints if c.at.get("updates") in H2H_UPDATES]
        if matched:
            jobs.append(
                against(
                    VS_FRESH_LARGE,
                    matched,
                    VS_FRESH_LARGE_SEATINGS,
                    Aligned(clock="updates", job="w160l8-fresh"),
                )
            )

    # Endpoint vs the frozen w64 teacher (tau-x2@40902 u800).
    if arm.uses_teacher:
        teacher_seatings: list[Seating] = []
        for run in runs:
            by_update = {
                int(c.at["updates"]): c for c in run.checkpoints if "updates" in c.at
            }
            final = by_update.get(UPDATES)
            if final is None:
                continue
            teacher_seatings.extend(
                seating.model_copy(
                    update={
                        "name": f"{run.name} u{UPDATES} vs teacher deal {i + 1}",
                        "players": (checkpoint_player(final.ref), TEACHER_PLAYER),
                        "games": 1,
                        "seeds": "one",
                        "tags": (VS_TEACHER_TAG, arm.name),
                    }
                )
                for i, seating in enumerate(benchmark.seatings)
            )
        if teacher_seatings:
            jobs.append(
                shared.model_copy(
                    update={
                        "name": f"{VS_TEACHER}-{arm.name}",
                        "tournament": benchmark.model_copy(
                            update={
                                "name": f"{VS_TEACHER}-{arm.name}",
                                "environment": env,
                                "seatings": tuple(teacher_seatings),
                                "rollups": CARD_ROLLUPS,
                            }
                        ),
                        "checkpoints": (),
                    }
                )
            )
    return jobs


def eval_jobs(state: ExperimentState) -> list[EvalJob]:
    has_fresh_large = any(
        run.launch == "w160l8-fresh" and run.checkpoints for run in state.runs
    )
    return [
        job
        for arm in ARMS
        for job in _arm_evaluations(
            [run for run in state.runs if run.launch == arm.name],
            arm,
            has_fresh_large,
        )
    ]


# -- Report -------------------------------------------------------------------


def report() -> Report:
    held_out = tuple(Matches(tournament=f"{HELD_OUT}-{arm.name}") for arm in ARMS)
    return Report(
        clock="updates",
        score=Score(table="plays", value="score", reference=0.5, range=(0.0, 1.0)),
        evals=(
            Curve(title="Score against the heuristic", matches=held_out),
            head_to_head("Against itself at half its updates", HALF_TRAINING_SEATINGS),
            Curve(
                title="w64 kickstarted vs stored tau-x2 (matched u100–u400)",
                matches=tuple(
                    Matches(tournament=f"{VS_TAU_X2}-{arm.name}")
                    for arm in ARMS
                    if arm.size == "w64"
                ),
            ),
            head_to_head(
                "w160l8 kickstarted vs w160l8 fresh (matched u100–u400)",
                VS_FRESH_LARGE_SEATINGS,
            ),
            Curve(
                title="Endpoint (u400) vs frozen w64 teacher (tau-x2 u800)",
                matches=tuple(
                    Matches(tournament=f"{VS_TEACHER}-{arm.name}")
                    for arm in ARMS
                    if arm.uses_teacher
                ),
            ),
            *behaviour_curves(matches=held_out),
        ),
        labels={arm.name: arm.label for arm in ARMS},
        perf=PERF,
        ml=ML,
    )
