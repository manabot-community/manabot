"""Fixed Scene ExIt vs saved pure-RL controls on closed-deck TLA trophy self-play.

Replicates the compact `w160l8-p4` RMSNorm+SwiGLU Scene ExIt comparison after
fixing all four defects diagnosed in `small_exit`:

1. `SceneRows.turns` now returns `clock.turn_number` (true ~2.7-ply end-of-turn
   rollouts instead of 1-ply).
2. `target_alpha=0.0` removes the 16.7% uniform magnet from distillation targets
   (pure mirror descent `pi_prior * exp(Q / target_beta)`).
3. Unsearched multi-action decisions (`prior.max() >= 0.98` and gate-skipped
   mana payments) are subsampled 1:1 into every ExIt batch with `target = prior`
   and zero `tau` pull (self-KL anchor preventing land-drop forgetting).
4. `outcome_blend=1.0` anchors the ExIt critic on completed-game outcomes rather
   than noisy shallow `search_V`.

Reuses the already-saved `small_exit` `u400` anchors and `1h..6h` `pure-rl`
controls in R2 (zero redundant anchor or `pure-rl` training):

    uv run etude check experiments/small_exit_v2.py
    uv run etude check experiments/small_exit_v2.py --stage probe --fixture
    uv run etude check experiments/small_exit_v2.py --stage train --fixture
"""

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
from pydantic import Field
import torch

from manabot.backends.torch import runtime
from manabot.env.decision_settings import DecisionSettings
from manabot.eval import tla_trophy_deals
from manabot.eval.card_metrics import CARD_ROLLUPS
from manabot.experiment.setup import machine_setup
from manabot.infra.config import validate_training_head_width
from manabot.infra.files import atomic_json
from manabot.recipes import tla_trophy
from manabot.recipes.builders import gray_ogre_self_play
from manabot.scene.config import SceneConfig
from manabot.sim.heuristic import HEURISTIC_VERSION
from manabot.training.learning import DampedPolicyLearning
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
)
from manabot.training.panels import ML, PERF
from manabot.training.state.game_errors import GameErrorPolicy, GameErrorState
from manabot.training.updates.search_target import SearchTargetLearning

Stage = Literal["probe", "train", "evaluate"]
Arm = Literal["exit-pure", "exit-hybrid"]
ARMS: tuple[Arm, ...] = get_args(Arm)
SEEDS: tuple[int, ...] = (81001, 81002)
PROBE_SEED = 81001

MODEL = SceneConfig(
    width=160,
    heads=5,
    depth=8,
    encoder="transformer",
    card_frames=False,
    program_depth=4,
    mlp_mult=4,
    backbone="rmsnorm_swiglu",
)
validate_training_head_width(MODEL.width, MODEL.heads)

ANCHOR_UPDATE = 400
ANCHOR_SCHEDULE_TRANSITIONS = ANCHOR_UPDATE * (
    tla_trophy.DEFAULT_SCHEDULE_TRANSITIONS // tla_trophy.LARGE.updates
)
HOUR = 3600
ACTIVE_HOURS = 6
ACTIVE_SECONDS = ACTIVE_HOURS * HOUR

# Locked acting teacher: flat_mirror end-of-turn (48-ply cap), 16 CRN worlds/offer,
# acting beta=0.05, alpha=0.02, prior_floor=0.01, committed mana-payment gate,
# auto rollout mana. Distillation uses target_alpha=0.0, target_beta=0.10,
# outcome_blend=1.0, and unsearched_anchor_ratio=1.0.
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
# bound actual runtime and spend.
COLAB_LEASE_HOURS = 11.9
COLAB_MAX_ATTEMPTS = 12
PROBE_RESOURCES = Resources(vram_gb=8, ram_gb=12, vcpus=4)
PROBE_MAX_HOURS = COLAB_LEASE_HOURS
PROBE_MAX_USD = Decimal("1.50")

TRAIN_RESOURCES = Resources(vram_gb=6, ram_gb=9, vcpus=2)
TRAIN_MAX_HOURS = COLAB_LEASE_HOURS
TRAIN_MAX_USD = Decimal("1.80")

# Stage 4 (evaluate): local M4 Max MLX ($0), closed-deck TLA trophy deals in BF16.
CURVE_DEALS = range(64)
ENDPOINT_DEALS = range(128)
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


def _saved_small_exit_ref(
    job: str,
    seed: int,
    update: int,
    sha256: str,
    size_bytes: int,
    *,
    at: dict[str, float] | None = None,
) -> CheckpointRef:
    name = f"out/policies/{update:08d}-raw.safetensors"
    return CheckpointRef(
        experiment="small_exit",
        job=job,
        seed=seed,
        name=name,
        at=at or {},
        artifact=ArtifactRef(
            uri=f"r2://manabot/jobs/small_exit/{job}@{seed}/{name}",
            sha256=sha256,
            size_bytes=size_bytes,
        ),
    )


# Saved Stage 1 u400 anchors from `small_exit` (commit e45f91b3e3ec):
ANCHORS: dict[int, CheckpointRef] = {
    81001: _saved_small_exit_ref(
        "anchor-u400",
        81001,
        ANCHOR_UPDATE,
        "3a34aa5313067086805a0314c9cbcc6aac42c4068286dd16fdfc726b37f1400b",
        23248824,
        at={"updates": ANCHOR_UPDATE},
    ),
    81002: _saved_small_exit_ref(
        "anchor-u400",
        81002,
        ANCHOR_UPDATE,
        "69463716ce4436bed67544b1be0b4ba14c57295127a12fc10ba1d8c6c5103899",
        23248824,
        at={"updates": ANCHOR_UPDATE},
    ),
}

# Saved hourly `pure-rl` control checkpoints from `small_exit` (68.55% vs native-v4
# at 6h). `at={}` keeps these outside checkpoints unplaced in Etude reports.
PURE_RL_SPECS: dict[int, dict[int, tuple[int, float, str, int]]] = {
    81001: {
        1: (
            157,
            3607.9139367670077,
            "4503ea72f8c9fba7c5d8acc808b75f8f9a09c740a246a4f42f32c2e084c77043",
            23836384,
        ),
        2: (
            359,
            7202.651311608017,
            "9aece3744f7d7e1212ca08fb1c6dc65d806fa878d39c9c6d446349643d05b029",
            23836384,
        ),
        3: (
            505,
            10808.737693201007,
            "4cdb4a2afb8dcad15783518ed1ba20874c4a9a99062df1439fcdf8b6099de788",
            23836384,
        ),
        4: (
            677,
            14409.207074710006,
            "013eda9aec510bcba3aef21162a850e3538fa591748d438bdbaac34c6ba1d45b",
            23836384,
        ),
        5: (
            835,
            18009.84039115396,
            "108cef6371b4f5eb25fbe4d2b0a5d2a07b3cb4ad39c1e2a748197fac9b74f4d7",
            23836384,
        ),
        6: (
            1002,
            21608.487022222973,
            "70114fef9da7da64f96bd4b0768a5755e5c941572cfb124eb4de682790de7b9e",
            23836392,
        ),
    },
    81002: {
        1: (
            149,
            3612.958340552005,
            "4a2de9fcd7481af51a7207559639645ef6c02603b8447d4e2edc011222931ca9",
            23836384,
        ),
        2: (
            346,
            7200.748045408995,
            "dadc768d8789a56d61770d950c72e3fc181e5b75318b1df2fecfb4670ad5e612",
            23836384,
        ),
        3: (
            508,
            10801.496304730004,
            "316fd63280a71a02f3c65a6ec5b04bad351605e0470069222a97b639316fb026",
            23836384,
        ),
        4: (
            673,
            14406.553532134967,
            "e9d83a12bc218b88a420d87e0edd00d2beba7afdda7fb17179d51d099bc2b2a0",
            23836384,
        ),
        5: (
            851,
            18003.917728492004,
            "b5a8a431f93ee588f30df804404a592a97036bea058cfe0d266d393148ad84f2",
            23836384,
        ),
        6: (
            1046,
            21607.288217076963,
            "2b82e4f0b596d7231fad9c86dff179e6e139e328e1448c78d08780e8ec0f698f",
            23836392,
        ),
    },
}

PURE_RL_CONTROLS: dict[int, dict[int, CheckpointRef]] = {
    seed: {
        hour: _saved_small_exit_ref(
            f"s{seed}-u400-pure-rl", seed, update, sha, size_bytes
        )
        for hour, (update, _seconds, sha, size_bytes) in hours.items()
    }
    for seed, hours in PURE_RL_SPECS.items()
}


def anchor_input(seed: int) -> Input:
    ref = ANCHORS[seed]
    artifact = ref.artifact
    assert artifact.sha256 is not None and artifact.size_bytes is not None
    return Input(
        name="anchor.safetensors",
        key=f"sha256/{artifact.sha256}",
        sha256=artifact.sha256,
        size_bytes=artifact.size_bytes,
        uri=artifact.uri,
    )


class Config(tla_trophy.Config):
    stage: Literal["probe", "train"] = "probe"
    arm: Arm = "exit-pure"
    fixture: bool = False
    scene: SceneConfig = MODEL
    combat_probe_every: int = 0
    updates: int = Field(default=10_000, ge=1)
    checkpoint_every: int = Field(default=10_000, ge=1)
    checkpoint_every_seconds: float | None = Field(default=None, gt=0)
    max_training_seconds: float | None = Field(default=None, gt=0, allow_inf_nan=False)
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
    hybrid_rl_steps: int = Field(default=1, ge=1)


def _fork_rates(base: SelfPlay) -> tuple[float, float]:
    """Hold the parent's standing LR and tau at the u400 anchor across all arms."""
    learning = base.learning
    assert isinstance(learning, DampedPolicyLearning)
    return learning.rates(
        ANCHOR_UPDATE + 1, learner_transitions=ANCHOR_SCHEDULE_TRANSITIONS
    )


def settings(config: Config) -> SelfPlay:
    if config.fixture:
        base = gray_ogre_self_play(horizon=2)
        assert base.match is not None
        return base.model_copy(
            update={
                "model": None,
                "observation": None,
                "decisions": DecisionSettings.from_config(base.v11_observation),
                "scene": SceneConfig(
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
                    minibatch_rows=4,
                    learning_rate_min=1e-4,
                    learning_rate_max=1e-4,
                    tau_scale=0.01,
                    tau_power=0.0,
                ),
                "transitions": 1,
                "streams": config.streams,
                "workers": config.workers,
                "threads": config.threads,
                "checkpoint_every": config.checkpoint_every,
                "checkpoint_weights": "raw",
                "checkpoint_learner": False,
                "game_errors": GameErrorPolicy(recover_capacity=True),
                "run_settings": config.run_settings,
            }
        )

    base = tla_trophy.settings(config, scene=config.scene)
    parent_lr, parent_tau = _fork_rates(base)
    learning = base.learning
    assert isinstance(learning, DampedPolicyLearning)
    minibatch_rows = learning.minibatch_rows or 256
    return base.model_copy(
        update={
            "learning": learning.model_copy(
                update={
                    "decision_schedule": None,
                    "iteration_schedule": None,
                    "learning_rate_min": parent_lr,
                    "learning_rate_max": parent_lr,
                    "warmup_transitions": 5 * minibatch_rows,
                    "warmup_updates": 0,
                    "tau_scale": parent_tau,
                    "tau_power": 0.0,
                }
            ),
            "checkpoint_every": config.checkpoint_every,
            "checkpoint_weights": "raw",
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
    """Measure post-fix end-of-turn Scene ExIt throughput, quality, and anchors."""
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
        # Untimed warmup compiles Scene ExIt collection and learner graphs before timing.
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
            hybrid_rl_steps=0,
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
                    hybrid_rl_steps=0,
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
                hybrid_rl_steps=(
                    config.hybrid_rl_steps if config.arm == "exit-hybrid" else 0
                ),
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
    """Declare the Stage 2 post-fix probe or Stage 3 fixed ExIt arms only."""
    from experiments.small_exit_v2 import Config, train

    if stage == "evaluate":
        return []

    root = str(tla_trophy.ROOT)
    if stage == "probe":
        smoke = tla_trophy.smoke_config(
            Config,
            stage="probe",
            arm="exit-pure",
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
            arm="exit-pure",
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
                inputs=(
                    ()
                    if fixture
                    else (tla_trophy.corpus_input(), anchor_input(PROBE_SEED))
                ),
                extras=() if fixture else ("artifacts",),
                environment=_env_vars(1 if fixture else full.threads, fixture=fixture),
                resources=None if fixture else PROBE_RESOURCES,
                max_hours=PROBE_MAX_HOURS,
                max_usd=PROBE_MAX_USD,
                max_attempts=3,
            )
        ]

    # Stage 3: fork ONLY the fixed exit-pure and exit-hybrid arms from saved u400
    # anchors (2 seeds x 2 arms = 4 runs on Colab G4; reuse saved pure-rl controls).
    jobs: list[TrainingJob[Config]] = []
    for seed in SEEDS:
        for arm in ARMS:
            smoke = tla_trophy.smoke_config(
                Config,
                stage="train",
                arm=arm,
                fixture=True,
                updates=2 if arm == "exit-hybrid" else 1,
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
                    name=f"s{seed}-u400-{arm}",
                    train=train,
                    config=smoke if fixture else full,
                    smoke=smoke,
                    seeds=(seed,),
                    repo=None if fixture else root,
                    revision=revision,
                    setup=None if fixture else machine_setup(" --extra artifacts"),
                    inputs=(
                        ()
                        if fixture
                        else (tla_trophy.corpus_input(), anchor_input(seed))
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
            Variable(name="MANABOT_TORCH_COMPILE", value="0"),
            Variable(name="MANABOT_EVAL_SHARD", value=name),
            Variable(name="OMP_NUM_THREADS", value="1"),
            Variable(name="MKL_NUM_THREADS", value="1"),
        ),
        setup=machine_setup(" --extra artifacts --extra evaluation"),
        extras=("artifacts", "evaluation"),
        max_hours=COLAB_LEASE_HOURS,
        max_usd=EVAL_SHARD_USD,
        max_attempts=4,
        resources=Resources(vram_gb=5, ram_gb=10, vcpus=2),
    )


def eval_jobs(state: ExperimentState) -> list[EvalJob]:
    """Score fixed ExIt 1h..6h vs native-v4 and 2h/4h/6h H2H vs saved pure-rl."""
    lines = _ended_lines(state)
    if not lines:
        return []
    pools = tla_trophy.corpus_input()
    environment = tla_trophy_deals.trophy_environment(pools.sha256)
    native = tla_trophy_deals.trophy_heuristic(HEURISTIC_VERSION)
    jobs: list[EvalJob] = []

    for seed in SEEDS:
        arm_lines = {
            arm: lines[(f"s{seed}-u400-{arm}", seed)]
            for arm in ARMS
            if (f"s{seed}-u400-{arm}", seed) in lines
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
            players["pure-rl"] = CheckpointPlayer(
                name="pure-rl", checkpoint=PURE_RL_CONTROLS[seed][hour]
            )
            deals = ENDPOINT_DEALS if hour == ACTIVE_HOURS else CURVE_DEALS
            native_pairs: list[tuple[CheckpointPlayer, CheckpointPlayer | Code]] = [
                (players[arm], native) for arm in ARMS
            ]
            h2h_pairs: list[tuple[CheckpointPlayer, CheckpointPlayer | Code]] = (
                [
                    (players["exit-hybrid"], players["pure-rl"]),
                    (players["exit-pure"], players["pure-rl"]),
                    (players["exit-hybrid"], players["exit-pure"]),
                ]
                if hour in H2H_HOURS
                else []
            )
            shard_groups: list[
                tuple[str, list[tuple[CheckpointPlayer, CheckpointPlayer | Code]]]
            ] = (
                [
                    (
                        f"small-exit-v2-{hour}h-native-s{seed}-agents-v1",
                        native_pairs,
                    ),
                    (
                        f"small-exit-v2-{hour}h-h2h-s{seed}-agents-v1",
                        h2h_pairs,
                    ),
                ]
                if hour == ACTIVE_HOURS
                else [
                    (
                        f"small-exit-v2-{hour}h-s{seed}-agents-v1",
                        [*native_pairs, *h2h_pairs],
                    )
                ]
            )
            for shard_name, pairs in shard_groups:
                seats = []
                for first, second in pairs:
                    label = f"{first.name}-vs-{second.name}"
                    seats.extend(
                        Seating(
                            name=f"{label}-deal-{i}",
                            players=(first, second),
                            config=tla_trophy_deals.held_out_deal(i, "bf16"),
                            games=1,
                            tags=(
                                f"v2-{hour}h-{label}",
                                f"v2-s{seed}-{hour}h-{label}",
                                "v2-endpoint-h2h"
                                if hour == ACTIVE_HOURS and second != native
                                else f"v2-{hour}h-native"
                                if second == native
                                else f"v2-{hour}h-h2h",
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
        title="Fixed Scene ExIt vs saved pure-RL controls on TLA",
        verdict="inconclusive",
        summary=(
            "Paused at 2.1h/6h awaiting Colab CU top-up (~$1.59 settled, ~$7.51 "
            "of $10 committed, zero active rentals; 4 Stage 3 runs queued to "
            "auto-resume). Post-fix Stage 2 probe hit 26.05 true end-of-turn "
            "labels/active-s (+0.0167 held-out Q gain, 93.4% split-half). Local "
            "$0 M4 Max MLX interim scoring (3,584 replay-verified games) confirms "
            "the three distillation fixes (target_alpha=0.0, 1:1 unsearched "
            "anchors, outcome_blend=1.0; kept as search_exit defaults) cured "
            "land-drop forgetting (99.9% exit-hybrid, 99.5% exit-pure) and lifted "
            "exit-hybrid to 48.6% vs native-v4 (+10.9 pp over small_exit), yet "
            "both arms still trail pure-rl at 2h (44.1% and 24.2% H2H) due to "
            "16-33x fewer games/h and exit-pure critic overfitting (r=0.66-0.72)."
        ),
        tier="experiment",
        tags=("scene", "search", "expert-iteration", "tla"),
        revisit=(
            "top up Colab CU (~25-30 CU) so the 4 queued Stage 3 runs auto-resume "
            "from 2.1h to 6.0h, then run official local M4 Max MLX etude eval",
            "if exit-hybrid still trails pure-rl at 6h from u400, test ExIt from "
            "the saved mature u1402/u1446 pure-rl anchors or raise hybrid_rl_steps "
            "to 4-8 RL steps per ExIt generation",
            "stabilize exit-pure's critic on low game counts (~192 games/gen) via "
            "critic anchor/EMA regularization or RL-assisted value updates before "
            "retrying pure ExIt",
        ),
        body=markdown_file("reports/small_exit_v2.md"),
        clock="training_seconds",
        baseline=f"s{SEEDS[0]}-u400-exit-hybrid",
        score=Score(
            table="plays", value="score", unit="games", reference=0.5, range=(0, 1)
        ),
        lead=Curve(
            title="Fixed Scene ExIt vs native-v4 (hourly active time)",
            caption=(
                "Held-out TLA win rate vs native-v4 across 1h-6h active training "
                "time for fixed exit-hybrid and exit-pure forked from saved u400 "
                "anchors against saved small_exit pure-rl controls (populates once "
                "queued 6h runs complete official etude eval; 2h interim scores "
                "appear in the report below)."
            ),
            matches=tuple(
                Matches(tag=f"v2-{h}h-native") for h in range(1, ACTIVE_HOURS + 1)
            ),
            opponent="heuristic",
        ),
        evals=(
            Curve(
                title="Held-out TLA vs native-v4 (1h-6h active time)",
                matches=tuple(
                    Matches(tag=f"v2-{h}h-native") for h in range(1, ACTIVE_HOURS + 1)
                ),
                opponent="heuristic",
            ),
            Curve(
                title="6h endpoint direct head-to-head (128 paired deals/seed)",
                matches=Matches(tag="v2-endpoint-h2h"),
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
