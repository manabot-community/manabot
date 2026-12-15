"""Post-plateau hybrid ExIt vs pure-RL continuation on warm w256l12-p6@u1500-ema.

Tests whether online Expert Iteration (`exit-hybrid`, with the repaired
`search_exit` distillation defaults: `target_alpha=0.0`, 1:1 unsearched
`AnchorTarget` self-KL with `tau_mask=0`, `outcome_blend=1.0`, and true
end-of-turn `flat_mirror` rollouts) beats matched exact-quota pure-RL
continuation (`pure-rl`) when starting from our mature Scene champion
`w256l12-p6.2026-12-10@u1500-ema` (76.8M decisions, 75.31% vs `native-v4`).

Four-stage workflow:
- Stage 0 (`gate`): `$0` local M4 Max MLX search-lift pre-gate on 32 held-out
  open-deck TLA deals (`flat_mirror` 16-world end-of-turn vs raw `u1500-ema`
  and `native-v4`) via `eval_jobs(state)` before spending any GPU compute.
- Stage 1 (`probe`): Exploratory Colab G4 throughput/VRAM probe across
  `(64/512, 128/1024, 192/1024)` search batches on `w256l12-p6@u1500-ema`.
- Stage 2 (`train`): 3 arms (`pure-rl`, `exit-hybrid-1to1`, `exit-hybrid-1to4`)
  x 2 seeds (`91001`, `91002`) = 6 packed runs on Colab G4 (`max_hours=11.9`,
  zero RunPod), 6.0 active hours (`21,600 s`) each, shared decision-indexed
  low-LR plateau (`3.0e-5`) and mature `tau` (`0.00786`), EMA checkpoints.
- Stage 3 (`evaluate`): `$0` local M4 Max MLX bf16 closed-deck scoring vs
  `native-v4` (`64` deals/seed hourly `1h..5h`, `160` deals/seed at `0h` & `6h`)
  and direct paired H2H (`64` deals/seed at `2h/4h`, `160` deals/seed at `6h`
  plus `6h` endpoints vs `0h` `u1500-ema`).

    uv run etude check experiments/post_plateau_exit.py
    uv run etude check experiments/post_plateau_exit.py --stage train
    ETUDE_EVAL_WORKERS=1 MANABOT_EVAL_DEVICE=mlx doppler run -p loopflow -c prd -- \
        uv run etude eval experiments/post_plateau_exit.py --source r2://manabot/jobs
"""

import argparse
from dataclasses import dataclass
from decimal import Decimal
import json
import os
from time import perf_counter
from typing import Literal, get_args

from etude import Resources
from etude.checkpoints import CheckpointRef
from etude.eval.records import (
    Benchmark,
    CheckpointPlayer,
    Code,
    Environment,
    Line,
    Seating,
)
from etude.jobs import EvalJob, ExperimentState, TrainingJob
from etude.records import ArtifactRef
from etude.report import Curve, Matches, Report, Score, Series, markdown_file
from etude.spec import Input, Variable
from etude.stopping import Stopped
from etude.train.tracking import TrainingRun, track
import numpy as np
from pydantic import ConfigDict, Field
import torch

from manabot.backends.torch import runtime
from manabot.eval import search_benchmark, tla_trophy_deals
from manabot.eval.card_metrics import CARD_ROLLUPS
from manabot.experiment.setup import machine_setup
from manabot.infra.config import validate_training_head_width
from manabot.infra.files import atomic_json
from manabot.policy.config import PolicyConfig
from manabot.recipes import tla_trophy
from manabot.recipes.builders import gray_ogre_self_play
from manabot.sim.heuristic import HEURISTIC_VERSION
from manabot.training.learning import (
    DampedPolicyLearning,
    LearnerDecisionSchedule,
    WsdSchedule,
)
from manabot.training.loops.search_exit import (
    SearchExit,
    SearchTeacher,
    search_exit,
    search_exit_step,
)
from manabot.training.loops.self_play import (
    CLOCKS,
    Counts,
    SelfPlay,
    clocks,
    create,
    device_settings,
    game_attempts,
    resource_metrics,
    sample_resources,
    self_play,
)
from manabot.training.panels import ML, PERF
from manabot.training.state.game_errors import GameErrorPolicy, GameErrorState
from manabot.training.updates.search_target import SearchTargetLearning

Stage = Literal["gate", "probe", "train", "evaluate"]
Arm = Literal["pure-rl", "exit-hybrid-1to1", "exit-hybrid-1to4"]
ARMS: tuple[Arm, ...] = get_args(Arm)
SEEDS: tuple[int, ...] = (91001, 91002)
PROBE_SEED = 91001

MODEL = tla_trophy.W256L12_P6
validate_training_head_width(MODEL.width, MODEL.heads)

# Warm post-plateau Scene champion: tla_scene_big_screen / swiglu-w256l12-p6@40903
# update 1500 EMA (76,824,433 learner decisions, 29,125.45 active s, 393,086 games;
# 75.31% +- 1.60% vs native-v4 on 160 held-out TLA deals).
ANCHOR_EXPERIMENT = "tla_scene_big_screen"
ANCHOR_JOB = "swiglu-w256l12-p6"
ANCHOR_SEED = 40903
ANCHOR_UPDATE = 1500
ANCHOR_TRANSITIONS = 76_824_433
ANCHOR_NAME = "out/policies/00001500-ema.safetensors"
ANCHOR_SHA256 = "2bd2fafef222673338866102e8dec5069a5a0ac73143a4226706f8399f75d5c8"
ANCHOR_SIZE_BYTES = 76_535_328
ANCHOR_URI = (
    f"r2://manabot/jobs/{ANCHOR_EXPERIMENT}/{ANCHOR_JOB}@{ANCHOR_SEED}/{ANCHOR_NAME}"
)
ANCHOR_CHECKPOINT = CheckpointRef(
    experiment=ANCHOR_EXPERIMENT,
    job=ANCHOR_JOB,
    seed=ANCHOR_SEED,
    role="policy",
    name=ANCHOR_NAME,
    at={},
    artifact=ArtifactRef(
        uri=ANCHOR_URI,
        sha256=ANCHOR_SHA256,
        size_bytes=ANCHOR_SIZE_BYTES,
    ),
)

# Post-plateau low-LR decision-indexed schedule shared across all arms:
# - LR sits on a flat 3.0e-5 WSD plateau (just below u1500's 4.46e-5 on the
#   standing tla-v4 160M decision curve, matching tla_batch_closure's mature
#   3.09e-5 endpoint) after a 5-minibatch Adam warmup (1,280 transitions).
# - tau stays pinned at u1500's standing tla-v4 value (0.00786) so no arm
#   re-inflates entropy or diverges on an update-indexed clock.
PLATEAU_LR = 3.0e-5
HOUR = 3600
ACTIVE_HOURS = 6
ACTIVE_SECONDS = ACTIVE_HOURS * HOUR

# Locked acting teacher: flat_mirror end-of-turn (48-ply cap), 16 CRN worlds/offer,
# acting beta=0.05, alpha=0.02, prior_floor=0.01, committed mana-payment gate,
# auto rollout mana. Distillation uses the promoted defaults: target_alpha=0.0,
# target_beta=0.10, outcome_blend=1.0, and 1:1 unsearched self-KL anchors.
TEACHER = SearchTeacher(
    worlds=16,
    depth=48,
    turn_horizon=1,
    gate="no_mana_payment",
    alpha=0.02,
    beta=0.05,
    prior_floor=0.01,
    rollout_mana_payment="auto",
)
GATE_SEARCH_ARM = search_benchmark.SearchArm(
    algorithm="flat_mirror",
    params={
        "worlds": TEACHER.worlds,
        "depth": TEACHER.depth,
        "turns": TEACHER.turn_horizon,
        "gate": TEACHER.gate,
        "beta": TEACHER.beta,
        "rollout_mana_payment": TEACHER.rollout_mana_payment,
    },
)

DEFAULT_SEARCH_PROBABILITY = 0.50
DEFAULT_SEARCH_STREAMS = 128
DEFAULT_FORWARD_ROWS = 1024
DEFAULT_BATCH_ROOTS = 2048
DEFAULT_TARGET_BETA = 0.10
DEFAULT_TARGET_ALPHA = 0.0
DEFAULT_OUTCOME_BLEND = 1.0
DEFAULT_UNSEARCHED_ANCHOR_RATIO = 1.0

# Colab G4 only (no RunPod). Keep max_hours=11.9 on all Colab G4 jobs so short
# probes never truncate a scarce G4 lease; updates/max_training_seconds + max_usd
# bound actual runtime and spend ($15.00 total cap: $1.50 probe + 6 x $2.25).
COLAB_LEASE_HOURS = 11.9
COLAB_MAX_ATTEMPTS = 12
PROBE_RESOURCES = Resources(vram_gb=14, ram_gb=16, vcpus=4)
PROBE_MAX_HOURS = COLAB_LEASE_HOURS
PROBE_MAX_USD = Decimal("1.50")

TRAIN_RESOURCES = Resources(vram_gb=11, ram_gb=12, vcpus=2)
TRAIN_MAX_HOURS = COLAB_LEASE_HOURS
TRAIN_MAX_USD = Decimal("2.25")

# Stage 0 (pre-gate) and Stage 3 (evaluate): local M4 Max MLX bf16 ($0).
# Gate deals (208..239) are disjoint from closed-deck training/eval deals (0..159).
GATE_DEALS = range(search_benchmark.CONFIRM.start, search_benchmark.CONFIRM.start + 32)
CURVE_DEALS = range(64)
ENDPOINT_DEALS = range(160)
H2H_HOURS = (2, 4, 6)
EVAL_SHARD_USD = Decimal("0.20")


@dataclass(frozen=True)
class ProbeCell:
    search_streams: int
    forward_rows: int
    rollout_mana_payment: Literal["auto", "manual"] = "auto"


PROBE_CELLS: tuple[ProbeCell, ...] = (
    ProbeCell(64, 512, "auto"),
    ProbeCell(128, 1024, "auto"),
    ProbeCell(192, 1024, "auto"),
)


def anchor_input() -> Input:
    return Input(
        name="anchor.safetensors",
        key=f"sha256/{ANCHOR_SHA256}",
        sha256=ANCHOR_SHA256,
        size_bytes=ANCHOR_SIZE_BYTES,
        uri=ANCHOR_URI,
    )


def hybrid_rl_steps_for(arm: Arm) -> int:
    if arm == "exit-hybrid-1to1":
        return 1
    if arm == "exit-hybrid-1to4":
        return 4
    return 0


class Config(tla_trophy.Config):
    model_config = ConfigDict(validate_by_name=True, serialize_by_alias=True)

    stage: Literal["probe", "train"] = "probe"
    arm: Arm = "exit-hybrid-1to4"
    fixture: bool = False
    policy: PolicyConfig = Field(default=MODEL, alias="scene")
    updates: int = Field(default=10_000, ge=1)
    checkpoint_every: int = Field(default=10_000, ge=1)
    checkpoint_every_seconds: float | None = Field(default=None, gt=0)
    max_training_seconds: float | None = Field(default=None, gt=0, allow_inf_nan=False)
    plateau_lr: float = Field(default=PLATEAU_LR, gt=0, allow_inf_nan=False)
    teacher: SearchTeacher = TEACHER
    rollout_mana_payment: Literal["auto", "manual"] = "auto"
    search_probability: float = Field(default=DEFAULT_SEARCH_PROBABILITY, gt=0, le=1)
    search_streams: int = Field(default=DEFAULT_SEARCH_STREAMS, ge=1)
    forward_rows: int = Field(default=DEFAULT_FORWARD_ROWS, ge=1)
    batch_roots: int = Field(default=DEFAULT_BATCH_ROOTS, ge=1)
    target_beta: float = Field(default=DEFAULT_TARGET_BETA, gt=0, allow_inf_nan=False)
    target_alpha: float = Field(default=DEFAULT_TARGET_ALPHA, ge=0, allow_inf_nan=False)
    outcome_blend: float = Field(
        default=DEFAULT_OUTCOME_BLEND, ge=0, le=1, allow_inf_nan=False
    )
    unsearched_anchor_ratio: float = Field(
        default=DEFAULT_UNSEARCHED_ANCHOR_RATIO, ge=0, allow_inf_nan=False
    )


def _parent_tau(base: SelfPlay) -> float:
    """Read the standing tla-v4 tau at u1500's 76.8M learner decisions."""
    learning = base.learning
    assert isinstance(learning, DampedPolicyLearning)
    _, tau = learning.rates(ANCHOR_UPDATE + 1, learner_transitions=ANCHOR_TRANSITIONS)
    return tau


def settings(config: Config) -> SelfPlay:
    if config.fixture:
        base = gray_ogre_self_play(horizon=2)
        assert base.match is not None
        return base.model_copy(
            update={
                "policy": PolicyConfig(
                    width=32,
                    heads=2,
                    depth=2,
                    encoder="transformer",
                    card_frames=False,
                    program_depth=2,
                    mlp_mult=2,
                    backbone="rmsnorm_swiglu",
                ),
                "match": base.match.model_copy(update={"decklists": "closed"}),
                "learning": DampedPolicyLearning(
                    gradient="damped_policy",
                    decision_schedule=LearnerDecisionSchedule(transitions=1024),
                    wsd_schedule=WsdSchedule(
                        peak_lr=config.plateau_lr, final_lr=config.plateau_lr
                    ),
                    minibatch_rows=4,
                    warmup_transitions=4,
                    tau_scale=0.008,
                    tau_power=0.0,
                    ema=0.99,
                    ema_warmup=True,
                ),
                "batch_closure": "exact-quota",
                "transitions": 2,
                "streams": config.streams,
                "workers": config.workers,
                "threads": config.threads,
                "checkpoint_every": config.checkpoint_every,
                "checkpoint_weights": "ema",
                "checkpoint_learner": False,
                "game_errors": GameErrorPolicy(recover_capacity=True),
                "run_settings": config.run_settings,
            }
        )

    base = tla_trophy.settings(config, policy=config.policy)
    parent_tau = _parent_tau(base)
    learning = base.learning
    assert isinstance(learning, DampedPolicyLearning)
    minibatch_rows = learning.minibatch_rows or 256
    return base.model_copy(
        update={
            "learning": learning.model_copy(
                update={
                    "decision_schedule": LearnerDecisionSchedule(
                        transitions=tla_trophy.DEFAULT_SCHEDULE_TRANSITIONS
                    ),
                    "wsd_schedule": WsdSchedule(
                        peak_lr=config.plateau_lr,
                        final_lr=config.plateau_lr,
                    ),
                    "warmup_transitions": 5 * minibatch_rows,
                    "tau_scale": parent_tau,
                    "tau_power": 0.0,
                    "ema": 0.99,
                    "ema_warmup": True,
                }
            ),
            "batch_closure": "exact-quota",
            "checkpoint_every": config.checkpoint_every,
            "checkpoint_weights": "ema",
            "checkpoint_learner": False,
        }
    )


def _target_learning(config: Config, tau: float) -> SearchTargetLearning:
    return SearchTargetLearning(
        target_beta=config.target_beta,
        target_alpha=config.target_alpha,
        outcome_blend=config.outcome_blend,
        tau=tau,
    )


def _dynamo_unique_graphs() -> int:
    try:
        return int(torch._dynamo.utils.counters["stats"]["unique_graphs"])
    except Exception:
        return 0


def _run_probe(config: Config, run: TrainingRun) -> None:
    """Measure w256l12-p6 end-of-turn ExIt throughput, quality, VRAM, and RSS."""
    base = settings(config)
    if not config.fixture:
        base = base.model_copy(update={"pretrained": run.input("anchor.safetensors")})
    assert isinstance(base.learning, DampedPolicyLearning)

    def check_stop() -> None:
        if run.should_stop:
            raise Stopped()

    cells = PROBE_CELLS[:1] if config.fixture else PROBE_CELLS
    summary_rows: list[dict[str, object]] = []
    log_counts = Counts()

    with (
        device_settings(base),
        game_attempts(base, run, log_counts) as (_, record_attempt, _),
    ):
        # Untimed warmup compiles ExIt collection and learner graphs before timing.
        warm_rng = np.random.default_rng(run.seed)
        warm_learner, warm_ema = create(base, seed=run.seed)
        warm_counts = Counts()
        warm_exit = SearchExit(
            self_play=base,
            teacher=config.teacher.model_copy(
                update={"rollout_mana_payment": config.rollout_mana_payment}
            ),
            search_probability=config.search_probability,
            search_streams=2 if config.fixture else 16,
            forward_rows=16 if config.fixture else 512,
            batch_roots=6 if config.fixture else None,
            target_learning=_target_learning(config, base.learning.tau_scale),
            unsearched_anchor_ratio=config.unsearched_anchor_ratio,
            hybrid_rl_steps=1,
        )
        search_exit_step(
            warm_exit,
            warm_learner,
            warm_ema,
            warm_counts,
            warm_rng,
            seed=run.seed + 2,
            check=check_stop,
            game_errors=GameErrorState(),
            record_attempt=record_attempt,
        )
        del warm_learner, warm_ema
        runtime.synchronize(base.device)

        for idx, cell in enumerate(cells):
            check_stop()
            cell_name = (
                f"exit-s{cell.search_streams}-f{cell.forward_rows}"
                f"-{cell.rollout_mana_payment}"
            )
            learner, ema = create(base, seed=run.seed)
            cell_rng = np.random.default_rng(run.seed + 100 + idx)
            cell_counts = Counts()
            runtime.reset_peak_memory(base.device)
            graphs_before = _dynamo_unique_graphs()

            with sample_resources(base.device) as sampled:
                wall_started = perf_counter()
                exit_cfg = SearchExit(
                    self_play=base,
                    teacher=config.teacher.model_copy(
                        update={"rollout_mana_payment": cell.rollout_mana_payment}
                    ),
                    search_probability=config.search_probability,
                    search_streams=2 if config.fixture else cell.search_streams,
                    forward_rows=16 if config.fixture else cell.forward_rows,
                    batch_roots=config.batch_roots if config.fixture else None,
                    target_learning=_target_learning(config, base.learning.tau_scale),
                    unsearched_anchor_ratio=config.unsearched_anchor_ratio,
                    hybrid_rl_steps=1,
                )
                metrics, _ = search_exit_step(
                    exit_cfg,
                    learner,
                    ema,
                    cell_counts,
                    cell_rng,
                    seed=run.seed + 2000 + idx,
                    check=check_stop,
                    game_errors=GameErrorState(),
                )
                runtime.synchronize(base.device)
                wall_seconds = perf_counter() - wall_started
                res = resource_metrics(base.device)
                phases = {
                    k: float(v)
                    for k, v in metrics.items()
                    if k.startswith("time/") and isinstance(v, (int, float))
                }
                retained = int(metrics.get("exit/roots", 0))
                entry: dict[str, object] = {
                    "cell": cell_name,
                    "search_streams": exit_cfg.search_streams,
                    "forward_rows": exit_cfg.forward_rows,
                    "rollout_mana_payment": cell.rollout_mana_payment,
                    "wall_seconds": wall_seconds,
                    "active_seconds": cell_counts.training_seconds,
                    "generations_per_hour": 3600.0 / wall_seconds,
                    "retained_roots": retained,
                    "retained_roots_per_wall_s": retained / wall_seconds,
                    "retained_roots_per_active_s": float(
                        metrics.get("throughput/retained_roots_per_second", 0.0)
                    ),
                    "reproducible_overrides_per_second": float(
                        metrics.get("labels/reproducible_overrides_per_second", 0.0)
                    ),
                    "anchors": int(metrics.get("exit/anchors", 0)),
                    "anchor_candidates": int(metrics.get("exit/anchor_candidates", 0)),
                    "uncontested_fraction": float(
                        metrics.get("exit/uncontested_fraction", 0.0)
                    ),
                    "games": int(metrics.get("exit/games", 0)),
                    "decisions": cell_counts.environment_decisions,
                    "searched": int(metrics.get("exit/searched", 0)),
                    "fallbacks": int(metrics.get("exit/search_fallbacks", 0)),
                    "gate_skipped": int(metrics.get("exit/gate_skipped", 0)),
                    "override_rate": float(metrics.get("labels/override_rate", 0.0)),
                    "split_half_agreement": float(
                        metrics.get("labels/split_half_agreement", 0.0)
                    ),
                    "held_out_q_gain": float(
                        metrics.get("labels/held_out_q_gain", 0.0)
                    ),
                    "median_top_two_gap_se": float(
                        metrics.get("labels/median_top_two_gap_se", 0.0)
                    ),
                    "kl_search_to_raw": float(
                        metrics.get("labels/kl_search_to_raw", 0.0)
                    ),
                    "roots_per_game": float(
                        metrics.get("throughput/roots_per_game", 0.0)
                    ),
                    "rollouts_per_root": float(
                        metrics.get("labels/rollouts_per_root", 0.0)
                    ),
                    "card_vector_cache_hit_rate": float(
                        metrics.get("perf/card_vector_cache_hit_rate", 0.0)
                    ),
                    "card_vector_cache_misses": int(
                        metrics.get("perf/card_vector_cache_misses", 0)
                    ),
                    "dynamo_new_graphs": _dynamo_unique_graphs() - graphs_before,
                    "vram_peak_gib": res.get("coordinates/vram_peak_bytes", 0)
                    / (1024**3),
                    "phases": phases,
                }
            entry["peak_rss_gib"] = sampled.get("peak_process_tree_rss_bytes", 0) / (
                1024**3
            )
            if "shared_gpu_utilization_mean_pct" in sampled:
                entry["gpu_util_mean_pct"] = sampled["shared_gpu_utilization_mean_pct"]
            summary_rows.append(entry)

            log_counts.updates += 1
            log_counts.training_seconds += cell_counts.training_seconds
            log_counts.games += cell_counts.games
            log_counts.environment_decisions += cell_counts.environment_decisions
            log_counts.learner_transitions += cell_counts.learner_transitions
            log_row: dict[str, object] = {
                "probe/cell": cell_name,
                "probe/wall_seconds": entry["wall_seconds"],
                "probe/active_seconds": entry["active_seconds"],
                "probe/retained_roots_per_wall_s": entry["retained_roots_per_wall_s"],
                "probe/retained_roots_per_active_s": entry[
                    "retained_roots_per_active_s"
                ],
                "probe/held_out_q_gain": entry["held_out_q_gain"],
                "probe/split_half_agreement": entry["split_half_agreement"],
                "probe/median_top_two_gap_se": entry["median_top_two_gap_se"],
                "probe/card_vector_cache_hit_rate": entry["card_vector_cache_hit_rate"],
                "probe/anchors": entry["anchors"],
                "probe/peak_rss_gib": entry["peak_rss_gib"],
                "probe/vram_peak_gib": entry["vram_peak_gib"],
                "probe/dynamo_new_graphs": entry["dynamo_new_graphs"],
            }
            if "gpu_util_mean_pct" in entry:
                log_row["probe/gpu_util_mean_pct"] = entry["gpu_util_mean_pct"]
            run.log(log_row, updates=log_counts.updates, **clocks(log_counts))
            del learner, ema

    hardware = {
        "device": base.device,
        "precision": base.precision,
        "cpu_count": os.cpu_count(),
        "gpu_name": (
            torch.cuda.get_device_name(0)
            if base.device == "cuda" and torch.cuda.is_available()
            else base.device
        ),
    }
    payload = {"hardware": hardware, "cells": summary_rows}
    atomic_json(run.out / "probe_summary.json", payload)
    print(json.dumps(payload, indent=2))


def train(config: Config) -> None:
    from manabot.backends.torch.runtime import admit_execution

    admit_execution(config.device)
    if config.stage == "probe":
        with track(clocks=CLOCKS, config=config, strict=True) as run:
            _run_probe(config, run)
        return

    with track(clocks=CLOCKS, config=config, strict=True) as run:
        base = settings(config)
        if not config.fixture:
            base = base.model_copy(
                update={"pretrained": run.input("anchor.safetensors")}
            )
        if config.checkpoint_every_seconds is not None:
            base = base.model_copy(
                update={"checkpoint_every_seconds": config.checkpoint_every_seconds}
            )
        if config.arm == "pure-rl":
            self_play(
                base,
                run,
                updates=config.updates,
                max_training_seconds=config.max_training_seconds,
            )
            return

        teacher = config.teacher.model_copy(
            update={"rollout_mana_payment": config.rollout_mana_payment}
        )
        assert isinstance(base.learning, DampedPolicyLearning)
        search_exit(
            SearchExit(
                self_play=base,
                teacher=teacher,
                search_probability=config.search_probability,
                search_streams=config.search_streams,
                forward_rows=config.forward_rows,
                batch_roots=config.batch_roots,
                target_learning=_target_learning(config, base.learning.tau_scale),
                unsearched_anchor_ratio=config.unsearched_anchor_ratio,
                hybrid_rl_steps=hybrid_rl_steps_for(config.arm),
            ),
            run,
            updates=config.updates,
            max_training_seconds=config.max_training_seconds,
        )


def _env_vars(threads: int, *, fixture: bool) -> tuple[Variable, ...]:
    root = str(tla_trophy.ROOT)
    base = tuple(
        Variable(name=name, value=str(threads))
        for name in ("OMP_NUM_THREADS", "MKL_NUM_THREADS")
    )
    if fixture:
        return (
            Variable(name="UV_WORKING_DIR", value=root),
            Variable(name="UV_NO_SYNC", value="1"),
            *base,
        )
    return (Variable(name="TORCHINDUCTOR_COMPILE_THREADS", value="2"), *base)


def training_jobs(
    revision: str | None = None,
    stage: Stage = "probe",
    fixture: bool = False,
    search_streams: int = DEFAULT_SEARCH_STREAMS,
    forward_rows: int = DEFAULT_FORWARD_ROWS,
) -> list[TrainingJob[Config]]:
    """Declare Stage 1 Colab G4 probe or Stage 2 matched post-plateau training."""
    from experiments.post_plateau_exit import Config, train

    if stage in ("gate", "evaluate"):
        return []

    root = str(tla_trophy.ROOT)
    if stage == "probe":
        smoke = tla_trophy.smoke_config(
            Config,
            stage="probe",
            arm="exit-hybrid-1to4",
            fixture=True,
            updates=1,
            checkpoint_every=1,
            teacher=SearchTeacher(worlds=2, depth=2),
            search_probability=1.0,
            search_streams=2,
            forward_rows=16,
            batch_roots=6,
        )
        full = Config(
            stage="probe",
            arm="exit-hybrid-1to4",
            updates=len(PROBE_CELLS) + 1,
            checkpoint_every=len(PROBE_CELLS) + 1,
            workers=4,
            threads=2,
        )
        return [
            TrainingJob(
                name="throughput-probe-colab-g4",
                train=train,
                config=smoke if fixture else full,
                smoke=smoke,
                seeds=(PROBE_SEED,),
                repo=None if fixture else root,
                revision=revision,
                setup=None if fixture else machine_setup(" --extra artifacts"),
                inputs=() if fixture else (tla_trophy.corpus_input(), anchor_input()),
                extras=() if fixture else ("artifacts",),
                environment=_env_vars(1 if fixture else full.threads, fixture=fixture),
                resources=None if fixture else PROBE_RESOURCES,
                max_hours=PROBE_MAX_HOURS,
                max_usd=PROBE_MAX_USD,
                max_attempts=3,
            )
        ]

    # Stage 2: 3 arms (pure-rl, exit-hybrid-1to1, exit-hybrid-1to4) x 2 seeds = 6 runs
    # forked from the exact same warm w256l12-p6@u1500-ema weights on Colab G4.
    jobs: list[TrainingJob[Config]] = []
    for seed in SEEDS:
        for arm in ARMS:
            smoke_updates = 2 if arm != "pure-rl" else 1
            smoke = tla_trophy.smoke_config(
                Config,
                stage="train",
                arm=arm,
                fixture=True,
                updates=smoke_updates,
                checkpoint_every=1,
                checkpoint_every_seconds=None,
                max_training_seconds=None,
                teacher=SearchTeacher(worlds=2, depth=2),
                search_probability=1.0,
                search_streams=2,
                forward_rows=16,
                batch_roots=6,
            )
            full = Config(
                stage="train",
                arm=arm,
                updates=10_000,
                checkpoint_every=10_000,
                checkpoint_every_seconds=float(HOUR),
                max_training_seconds=float(ACTIVE_SECONDS),
                search_streams=search_streams,
                forward_rows=forward_rows,
                workers=4,
                threads=2,
            )
            jobs.append(
                TrainingJob(
                    name=f"s{seed}-u1500-{arm}",
                    train=train,
                    config=smoke if fixture else full,
                    smoke=smoke,
                    seeds=(seed,),
                    repo=None if fixture else root,
                    revision=revision,
                    setup=None if fixture else machine_setup(" --extra artifacts"),
                    inputs=(
                        () if fixture else (tla_trophy.corpus_input(), anchor_input())
                    ),
                    extras=() if fixture else ("artifacts",),
                    environment=_env_vars(
                        1 if fixture else full.threads, fixture=fixture
                    ),
                    resources=None if fixture else TRAIN_RESOURCES,
                    max_hours=TRAIN_MAX_HOURS,
                    max_usd=TRAIN_MAX_USD,
                    max_attempts=COLAB_MAX_ATTEMPTS,
                )
            )
    return jobs


def checkpoint_at_hour(line: Line, hour: int) -> CheckpointRef | None:
    """Select the first checkpoint crossing `hour` active hours within `[h, h+1)`."""
    if not line.ended:
        return None
    return min(
        (
            ref
            for ref in line.checkpoints
            if ref.at.get("updates", 0) > 0
            and hour * HOUR <= ref.at.get("training_seconds", -1) < (hour + 1) * HOUR
        ),
        key=lambda ref: (ref.at["training_seconds"], ref.at["updates"]),
        default=None,
    )


def _ended_lines(state: ExperimentState) -> dict[tuple[str, int], Line]:
    found: dict[tuple[str, int], Line] = {}
    for line in state.lines:
        if line.role != "policy" or not line.ended:
            continue
        key = (line.launch, line.seed)
        if key in found:
            raise ValueError(
                f"multiple ended lines for {line.launch}@{line.seed}; "
                "scope --source to one matched cohort"
            )
        found[key] = line
    return found


def _is_smoke_state(state: ExperimentState) -> bool:
    """Detect offline smoke runs (fixture probe/train) so smoke never fetches R2."""
    if not state.runs:
        return False
    return all(
        run.launch == "throughput-probe-colab-g4"
        or (
            not any(
                c.at.get("training_seconds", 0) >= HOUR
                for c in run.checkpoints
                if c.role == "policy"
            )
            and max(
                (c.at.get("updates", 0) for c in run.checkpoints if c.role == "policy"),
                default=0,
            )
            <= 10
        )
        for run in state.runs
    )


def _gate_eval_jobs(pools: Input) -> list[EvalJob]:
    """Stage 0: $0 local M4 Max MLX bf16 search-lift gate on w256l12-p6@u1500-ema."""
    environment = search_benchmark.search_environment(corpus=pools)
    deployment = search_benchmark.SearchDeployment(
        name="u1500-ema",
        checkpoint=ANCHOR_CHECKPOINT,
        device="mlx",
        precision="bf16",
        search_execution=search_benchmark.SearchExecution(placement="local", threads=1),
        workers=1,
    )
    return search_benchmark.search_eval_jobs(
        deployment=deployment,
        environment=environment,
        play=search_benchmark.play_search_match,
        arms=(GATE_SEARCH_ARM, search_benchmark.RAW),
        opponents=search_benchmark.STANDARD_ANCHORS,
        panel="confirm",
        pass_id="pre-gate",
        positions=GATE_DEALS,
        corpus=pools,
        max_hours=4.0,
        max_usd=EVAL_SHARD_USD,
    )


def _shard_eval(
    name: str,
    seatings: list[Seating[tla_trophy_deals.Deal]],
    *,
    pools: Input,
    environment: Environment,
) -> EvalJob:
    return EvalJob(
        play_batch=tla_trophy_deals.play_batch,
        workers=1,
        tournament=Benchmark(
            name=name,
            environment=environment,
            seatings=tuple(seatings),
            rollups=CARD_ROLLUPS,
        ),
        inputs=(pools,),
        environment=(
            Variable(name="MANABOT_EVAL_DEVICE", value="mlx"),
            Variable(name="MANABOT_EVAL_SHARD", value=name),
            Variable(name="OMP_NUM_THREADS", value="1"),
            Variable(name="MKL_NUM_THREADS", value="1"),
        ),
        setup=machine_setup(" --extra artifacts --extra evaluation --extra mlx"),
        extras=("artifacts", "evaluation", "mlx"),
        max_hours=4.0,
        max_usd=EVAL_SHARD_USD,
        max_attempts=2,
    )


def eval_jobs(state: ExperimentState) -> list[EvalJob]:
    """Stage 0 MLX search-lift gate plus Stage 3 closed-deck curves and H2H."""
    if _is_smoke_state(state):
        return []
    pools = tla_trophy.corpus_input()
    jobs: list[EvalJob] = _gate_eval_jobs(pools)

    lines = _ended_lines(state)
    stage2_lines = {
        (arm, seed): lines[(f"s{seed}-u1500-{arm}", seed)]
        for seed in SEEDS
        for arm in ARMS
        if (f"s{seed}-u1500-{arm}", seed) in lines
    }
    if not stage2_lines:
        return jobs

    environment = tla_trophy_deals.trophy_environment(pools.sha256)
    native = tla_trophy_deals.trophy_heuristic(HEURISTIC_VERSION)
    anchor_player = CheckpointPlayer(name="u1500-ema", checkpoint=ANCHOR_CHECKPOINT)

    # 0h closed-deck anchor baseline on the exact same 160-deal endpoint block.
    anchor_seats = [
        Seating(
            name=f"u1500-ema-vs-native-deal-{i}",
            players=(anchor_player, native),
            config=tla_trophy_deals.held_out_deal(i, "bf16"),
            games=1,
            tags=("ppe-0h-u1500-ema-vs-native", "ppe-0h-native"),
        )
        for i in ENDPOINT_DEALS
    ]
    jobs.append(
        _shard_eval(
            "post-plateau-exit-0h-anchor-native-agents-v1",
            anchor_seats,
            pools=pools,
            environment=environment,
        )
    )

    for seed in SEEDS:
        arm_lines = {
            arm: stage2_lines[(arm, seed)]
            for arm in ARMS
            if (arm, seed) in stage2_lines
        }
        if len(arm_lines) != len(ARMS):
            continue

        for hour in range(1, ACTIVE_HOURS + 1):
            refs = {
                arm: ref
                for arm, line in arm_lines.items()
                if (ref := checkpoint_at_hour(line, hour)) is not None
            }
            if len(refs) != len(ARMS):
                continue
            players: dict[str, CheckpointPlayer] = {
                arm: CheckpointPlayer(name=arm, checkpoint=refs[arm]) for arm in ARMS
            }
            deals = ENDPOINT_DEALS if hour == ACTIVE_HOURS else CURVE_DEALS
            native_pairs: list[tuple[CheckpointPlayer, CheckpointPlayer | Code]] = [
                (players[arm], native) for arm in ARMS
            ]
            h2h_pairs: list[tuple[CheckpointPlayer, CheckpointPlayer | Code]] = (
                [
                    (players["exit-hybrid-1to1"], players["pure-rl"]),
                    (players["exit-hybrid-1to4"], players["pure-rl"]),
                    (players["exit-hybrid-1to4"], players["exit-hybrid-1to1"]),
                ]
                if hour in H2H_HOURS
                else []
            )
            anchor_pairs: list[tuple[CheckpointPlayer, CheckpointPlayer | Code]] = (
                [(players[arm], anchor_player) for arm in ARMS]
                if hour == ACTIVE_HOURS
                else []
            )
            shard_groups: list[
                tuple[str, list[tuple[CheckpointPlayer, CheckpointPlayer | Code]]]
            ] = (
                [
                    (
                        f"post-plateau-exit-{hour}h-native-s{seed}-agents-v1",
                        native_pairs,
                    ),
                    (
                        f"post-plateau-exit-{hour}h-h2h-s{seed}-agents-v1",
                        h2h_pairs,
                    ),
                    (
                        f"post-plateau-exit-{hour}h-anchor-s{seed}-agents-v1",
                        anchor_pairs,
                    ),
                ]
                if hour == ACTIVE_HOURS
                else [
                    (
                        f"post-plateau-exit-{hour}h-s{seed}-agents-v1",
                        [*native_pairs, *h2h_pairs],
                    )
                ]
            )
            for shard_name, pairs in shard_groups:
                seats = []
                for first, second in pairs:
                    second_name = (
                        second.name
                        if isinstance(second, CheckpointPlayer)
                        else "native"
                    )
                    label = f"{first.name}-vs-{second_name}"
                    group_tag = (
                        "ppe-endpoint-anchor"
                        if second == anchor_player
                        else "ppe-endpoint-h2h"
                        if hour == ACTIVE_HOURS and second != native
                        else f"ppe-{hour}h-native"
                        if second == native
                        else f"ppe-{hour}h-h2h"
                    )
                    seats.extend(
                        Seating(
                            name=f"{label}-deal-{i}",
                            players=(first, second),
                            config=tla_trophy_deals.held_out_deal(i, "bf16"),
                            games=1,
                            tags=(
                                f"ppe-{hour}h-{label}",
                                f"ppe-s{seed}-{hour}h-{label}",
                                group_tag,
                            ),
                        )
                        for i in deals
                    )
                jobs.append(
                    _shard_eval(
                        shard_name,
                        seats,
                        pools=pools,
                        environment=environment,
                    )
                )
    return jobs


def report() -> Report:
    return Report(
        title="Post-plateau Scene ExIt hybrid vs pure-RL continuation on TLA",
        verdict="rejected",
        summary=(
            "Keep pure-rl as the standing Scene loop. Starting from w256l12-p6@u1500-ema "
            "(75.31% vs native-v4) after flat_mirror passed the $0 MLX search-lift gate "
            "(60.94% [57.03, 65.62] vs raw u1500-ema), 6h exact-quota pure-rl climbed to "
            "79.45% [77.34, 81.48] (+4.14 pp paired; 56.88% H2H vs anchor) while repaired "
            "exit-hybrid-1to1 (74.53%) and exit-hybrid-1to4 (75.47%) stalled at the anchor "
            "and lost H2H to pure-rl (43.83% and 43.75%, 1,280 games/pairing, both seeds)."
        ),
        tier="experiment",
        tags=("scene", "search", "expert-iteration", "tla", "post-plateau"),
        revisit=(
            "pure-rl continuation genuinely flattens (<1 pp H2H gain over 6h) on a stronger checkpoint (>200M decisions)",
            "asynchronous or offline ExIt distillation removes the 14x-38x experience deficit and fixes the 1-turn open-deck teacher dip",
        ),
        body=markdown_file("reports/post_plateau_exit.md"),
        clock="training_seconds",
        baseline=f"s{SEEDS[0]}-u1500-pure-rl",
        score=Score(
            table="plays", value="score", unit="games", reference=0.5, range=(0, 1)
        ),
        lead=Curve(
            title="Held-out TLA vs native-v4 (0h-6h active time)",
            caption=(
                "Pure-RL continuation kept climbing from the u1500-ema anchor "
                "(75.3% to 79.5%); both ExIt hybrid cadences dipped in hours 1-4 "
                "and ended back at the anchor."
            ),
            matches=tuple(
                Matches(tag=f"ppe-{h}h-native") for h in range(ACTIVE_HOURS + 1)
            ),
            opponent="heuristic",
        ),
        evals=(
            Curve(
                title="Held-out TLA vs native-v4 (1h-6h active time)",
                matches=tuple(
                    Matches(tag=f"ppe-{h}h-native") for h in range(1, ACTIVE_HOURS + 1)
                ),
                opponent="heuristic",
            ),
            Curve(
                title="6h endpoint direct head-to-head (160 paired deals/seed)",
                matches=Matches(tag="ppe-endpoint-h2h"),
            ),
            Curve(
                title="6h endpoint vs 0h u1500-ema anchor (160 paired deals/seed)",
                matches=Matches(tag="ppe-endpoint-anchor"),
            ),
        ),
        ml=(
            *ML,
            Series(
                title="ExIt label quality",
                keys=(
                    "labels/held_out_q_gain",
                    "labels/split_half_agreement",
                    "labels/override_rate",
                    "labels/kl_search_to_raw",
                ),
                unit="score",
            ),
            Series(
                title="ExIt unsearched anchors",
                keys=(
                    "exit/anchors",
                    "exit/anchor_candidates",
                    "exit/uncontested_fraction",
                ),
                unit="count",
            ),
        ),
        perf=(
            *PERF,
            Series(
                title="ExIt throughput and search counts",
                keys=(
                    "exit/roots",
                    "exit/anchors",
                    "exit/searched",
                    "exit/search_fallbacks",
                    "exit/gate_skipped",
                ),
                unit="count",
            ),
        ),
    )


def summarize_gate(source: str, experiment: str = "post_plateau_exit") -> None:
    """Print Stage 0 search-lift pre-gate scores, paired lift, and latencies."""
    from contextlib import closing

    from etude.eval.query import statsdb
    from etude.eval.records import TournamentRun
    from etude.run import RunListing
    from etude.storage import storage_from_uri

    store = storage_from_uri(source)
    listing = RunListing.read(store, experiments=(experiment,))
    tournaments = (
        "u1500-ema-confirm-pre-gate-flat_mirror-vs-raw",
        "u1500-ema-confirm-pre-gate-flat_mirror-vs-heuristic",
        "u1500-ema-confirm-pre-gate-raw-vs-heuristic",
    )
    by_name: dict[str, search_benchmark.SearchRun] = {}
    with closing(statsdb(experiment, listing)) as db:
        for run_name, folders in sorted(listing.folders.items()):
            decl_key = folders[0] + "tournament.json"
            if decl_key not in listing.objects:
                continue
            held = TournamentRun.model_validate_json(store.get(decl_key))
            if held.tournament.name not in tournaments:
                continue
            src = search_benchmark.SearchDeliverySource(run_name, db, run_name, None)
            by_name[held.tournament.name] = search_benchmark.search_results(held, [src])

    for name in tournaments:
        sr = by_name.get(name)
        if sr is None:
            print(f"{name}: no completed deals")
            continue
        complete = [d for d in sr.deals if d.score is not None]
        if not complete:
            print(f"{name}: 0/{len(sr.deals)} complete deals")
            continue
        interval = search_benchmark.score_interval(sr.deals)
        lat = [
            t
            for d in complete
            for g in d.times
            for t in (g if isinstance(g, (list, tuple)) else (g,))
        ]
        timing = search_benchmark.Timing.measure(lat) if lat else None
        t_str = (
            f"mean={timing.mean:.3f}s p50={timing.median:.3f}s p95={timing.p95:.3f}s"
            if timing is not None
            else "no timing"
        )
        pts = sum(d.score for d in complete if d.score is not None) * 4
        print(
            f"{name}: {len(complete)}/{len(sr.deals)} complete deals "
            f"({pts:.1f}/{4 * len(complete)} pts) "
            f"score={100 * interval.mean:.2f}% "
            f"[{100 * interval.lower:.2f}%, {100 * interval.upper:.2f}%] | {t_str}"
        )

    fm_sr = by_name.get("u1500-ema-confirm-pre-gate-flat_mirror-vs-heuristic")
    raw_sr = by_name.get("u1500-ema-confirm-pre-gate-raw-vs-heuristic")
    if fm_sr is not None and raw_sr is not None:
        fm_h = {d.seed: d.score for d in fm_sr.deals if d.score is not None}
        raw_h = {d.seed: d.score for d in raw_sr.deals if d.score is not None}
        shared = sorted(fm_h.keys() & raw_h.keys())
        if shared:
            diffs = np.array([fm_h[d] - raw_h[d] for d in shared])
            rng = np.random.default_rng(0)
            boots = rng.choice(diffs, size=(10_000, len(diffs)), replace=True).mean(
                axis=1
            )
            lo, hi = np.quantile(boots, (0.025, 0.975))
            print(
                f"paired lift vs native-v4 ({len(shared)} deals): "
                f"{100 * diffs.mean():+.2f} pp [{100 * lo:+.2f}, {100 * hi:+.2f}]"
            )


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--summary", choices=("gate",), required=True)
    parser.add_argument("--source", default="r2://manabot/jobs")
    parser.add_argument("--experiment", default="post_plateau_exit")
    args = parser.parse_args()
    if args.summary == "gate":
        summarize_gate(args.source, args.experiment)


if __name__ == "__main__":
    main()
