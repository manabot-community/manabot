"""Stage 2 Test 1: Sequential vs. Closed-Loop Build<->Play vs. Cold Global Loop.

Tests whether closing the Build<->Play loop on a purely learned shared
`CatalogTokens` card encoder beats a frozen-pilot Sequential deckbuilder — and
how a Cold `u0` Global Loop compares — when constructing complete 40-card
Limited decks from held-out pools (`managym.format.Limited.available` /
`can_stop`) against 7-win human builds.

Matched-compute arms (Colab ONLY, `colab-g4-s8` preferred with `max_hours=11.9`,
`colab-l4-4x-s2` fallback, hard cap `<= $15.00` / `150 CU`; zero `MSH`):
1. `sequential` (`seeds=(92001, 92002)`, `4.0h` active): frozen 9-set champion
   `geo-fast u2500-ema` pilot + trainable `CatalogTokens` `CardSetModel` +
   `V_deck` + masked-deck aux with `5!` WUBRG symmetry (zero `deck_stats`).
2. `closed-loop-warm` (`seeds=(92001, 92002)`, `4.0h` active): warm-started
   from `geo-fast u2500-ema`, co-training pilot + builder + `V_deck` + shared
   `CatalogTokens` encoder with `BuiltDecks` (`eps=0.25`) + masked-deck aux
   with `5!` WUBRG symmetry (zero `deck_stats`).
3. `cold-global-loop` (`seeds=(92001, 92002)`, `4.0h` active): identical closed
   loop starting both pilot and builder from random weights (`u0`).
4. `yardstick-21d` (`seeds=(92001,)`, `2.0h` active, diagnostic control only):
   frozen `geo-fast u2500-ema` pilot + `CardSetModel` over 21D
   `deck_stats + colored_sources` (never fed to Arms 1-3).

Independent Referee & Anti-Goodhart Suite (Local M4 Max MLX, `$0`):
- Referee 1: Self-pilot vs. 7-win human build on held-out `TLA`, `FDN`, `DFT`.
- Referee 2: Independent external referees (`geo-fast u2500`, `tla-pure-rl-s91002`,
  and local Forge AI when available) piloting each arm's built deck vs. the
  same pool's 7-win human build.
- Referee 3: Full-system cross-play `(Arm i builder + Arm i pilot)` vs.
  `(Arm j builder + Arm j pilot)` on held-out `TLA`, `FDN` and strictly unseen
  `DFT`, `EOE`, `TDM`, `ECL`.
- Referee 4: Representation check (Bitter-Lesson test) — E0 zero-shot cross-set
  deck belief (vs. `64.3%` 21D bar) + unseen `DFT/EOE/TDM/ECL` + Cube
  functional role clustering (vs. `88.2%` Macro-F1 `frozen-rl-scene`).

    uv run etude check experiments/stage2_closed_loop_build_play.py
    uv run --extra artifacts python -m experiments.stage2_closed_loop_build_play smoke
    doppler run -p manabot -c prd -- uv run etude limit set stage2_closed_loop_build_play --max-usd 15
    doppler run -p manabot -c prd -- uv run etude launch \
      experiments/stage2_closed_loop_build_play.py --revision COMMIT \
      --rent colab-g4-s8 --source r2://manabot/jobs --quote
    ETUDE_EVAL_WORKERS=1 MANABOT_EVAL_DEVICE=mlx doppler run -p loopflow -c prd -- \
      uv run etude eval experiments/stage2_closed_loop_build_play.py \
      --source r2://manabot/jobs
"""

from __future__ import annotations

import argparse
from collections import Counter
from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from decimal import Decimal
import json
import os
from pathlib import Path
from shutil import which
import subprocess
import sys
from tempfile import TemporaryDirectory
from time import perf_counter
from typing import Any, Literal

from etude import Resources
from etude.checkpoints import CheckpointRecord, CheckpointRef
from etude.eval.records import (
    Benchmark,
    CheckpointPlayer,
    CheckpointSlot,
    Environment,
    Match,
    Seating,
)
from etude.eval.result import Emit, Result
from etude.jobs import EvalJob, ExperimentState, TrainingJob
from etude.records import ArtifactRef
from etude.report import Curve, Matches, Report, Score, Series, markdown_file
from etude.spec import Input, Variable
from etude.train.tracking import track
import numpy as np
from pydantic import Field
import torch

from experiments import cross_set_deck_belief as e0
from manabot.backends.torch.deck_builder import (
    CardRulesEncoder,
    DeckBuilderConfig,
    create_external_e0_trainer,
    extract_card_rule_embeddings,
    load_deck_builder,
)
from manabot.backends.torch.deck_hypothesis_fit import (
    BALANCE_WEIGHT,
    STATS_WEIGHT,
    train_steps,
)
from manabot.belief.deck_belief import format_cards
from manabot.belief.deck_gameplay import GameTrajectory
from manabot.belief.deck_hypothesis import (
    ArchetypeSettings,
    DeckBeliefTraining,
    member_format,
)
from manabot.data import ROOT
from manabot.eval.batch_play import play_deals
from manabot.eval.card_metrics import CARD_ROLLUPS
from manabot.eval.pairing import PairingSpec
from manabot.eval.results import bootstrap_mean_interval
from manabot.eval.tla_trophy_deals import (
    Deal as TrophyDeal,
    filtered_pool_pairing,
    scoring_sources,
    trophy_heuristic,
)
from manabot.experiment.setup import machine_setup
from manabot.infra.artifacts import fetch_etude_checkpoint
from manabot.infra.config import validate_training_head_width
from manabot.infra.files import atomic_json
from manabot.infra.identity import StrictModel, file_sha256
from manabot.infra.provenance import source_bundle_sha256
from manabot.policy.config import PolicyConfig
from manabot.pools import Pool, Population
from manabot.recipes import tla_trophy
from manabot.recipes.limited_pools import (
    corpus_input,
    deck as pool_human_deck,
    limited_format,
    playable_population_pools,
)
from manabot.sim.heuristic import HEURISTIC_VERSION
from manabot.sim.matchup import DeckMatchup
from manabot.sim.registration import EvalPrecision
from manabot.training.built_decks import (
    deck_diagnostics,
    role_coherence_metrics,
    unseen_role_examples,
)
from manabot.training.loops.closed_loop_build_play import (
    ArmKind,
    ClosedLoopConfig,
    build_decks_for_pools,
    run_closed_loop,
)
from manabot.training.loops.self_play import CLOCKS
import managym

CUBE_STAPLES_PATH = ROOT / ".lf/wave/coverage/targets/cube-staples.tsv"

# Strict set splits: 8 non-MSH training sets (skip MSH until 4aa838 merges).
TRAIN_SETS: tuple[Population, ...] = (
    "FDN",
    "VOW",
    "FRA",
    "TLA",
    "FIN",
    "TMT",
    "HOB",
    "SPM",
)
EVAL_BUILD_SETS: tuple[Population, ...] = ("TLA", "FDN", "DFT")
CROSSPLAY_SETS: tuple[Population, ...] = ("TLA", "FDN", "DFT", "EOE", "TDM", "ECL")
UNSEEN_ROLE_SETS: tuple[str, ...] = ("DFT", "EOE", "TDM", "ECL")
ROLE_EXCLUDED_SETS: tuple[str, ...] = (
    "FDN",
    "VOW",
    "FRA",
    "TLA",
    "FIN",
    "TMT",
    "MSH",
    "HOB",
    "SPM",
    "SOS",
)

PRIMARY_ARMS: tuple[ArmKind, ...] = (
    "sequential",
    "closed-loop-warm",
    "cold-global-loop",
)
ALL_ARMS: tuple[ArmKind, ...] = (*PRIMARY_ARMS, "yardstick-21d")
PRIMARY_SEEDS: tuple[int, ...] = (92001, 92002)
YARDSTICK_SEEDS: tuple[int, ...] = (92001,)

MODEL = tla_trophy.W384L12_P6
SMOKE_MODEL = PolicyConfig(
    width=64,
    heads=4,
    depth=2,
    encoder="transformer",
    card_frames=False,
    program_depth=2,
    mlp_mult=4,
    backbone="rmsnorm_swiglu",
)
validate_training_head_width(MODEL.width, MODEL.heads)
validate_training_head_width(SMOKE_MODEL.width, SMOKE_MODEL.heads)

# Matched compute clock: 4.0 active GPU hours per primary arm on shared Colab G4.
ACTIVE_HOURS = 4.0
ACTIVE_SECONDS = ACTIVE_HOURS * 3600.0
YARDSTICK_ACTIVE_SECONDS = 2.0 * 3600.0
COLAB_LEASE_HOURS = 11.9

# Pinned 9-set RL champion (`big_scene_9set_jace_r2/jace-geometric-fast@40902` u2500-ema).
GEO_FAST_INPUT_NAME = "geo_fast_u2500_ema.safetensors"
GEO_FAST_KEY = (
    "jobs/big_scene_9set_jace_r2/jace-geometric-fast@40902/"
    "out/policies/00002500-ema.safetensors"
)
GEO_FAST_SHA256 = "d108602d94f5f6b9b2a5a1763571e0a9b9e3a51d80c555762d178e8cdcfda9ca"
GEO_FAST_SIZE_BYTES = 168_156_896
GEO_FAST_URI = f"r2://manabot/{GEO_FAST_KEY}"
GEO_FAST_U2500 = CheckpointRef(
    experiment="big_scene_9set_jace_r2",
    job="jace-geometric-fast",
    seed=40902,
    role="policy",
    name="out/policies/00002500-ema.safetensors",
    at={"updates": 2500.0},
    artifact=ArtifactRef(
        uri=GEO_FAST_URI,
        sha256=GEO_FAST_SHA256,
        size_bytes=GEO_FAST_SIZE_BYTES,
    ),
)

# Independent external referee 2: TLA pure-RL champion (`post_plateau_exit` s91002).
TLA_PURE_RL_S91002 = CheckpointRef(
    experiment="post_plateau_exit",
    job="s91002-u1500-pure-rl",
    seed=91002,
    role="policy",
    name="out/policies/00003556-ema.safetensors",
    at={"updates": 3556.0},
    artifact=ArtifactRef(
        uri=(
            "r2://manabot/jobs/post_plateau_exit/"
            "s91002-u1500-pure-rl@91002/out/policies/00003556-ema.safetensors"
        ),
        sha256="64adcc142c40acb48761df16b735be4737696fc2676eac5e497f4aaa2553fe67",
        size_bytes=78_594_416,
    ),
)

# Evaluation deal schedules (32 held-out pools per set; zero MSH).
EVAL_POOLS_PER_SET = 32
EVAL_DEAL_SEEDS: dict[Population, int] = {
    "TLA": 92100,
    "FDN": 92200,
    "DFT": 92300,
    "EOE": 92400,
    "TDM": 92500,
    "ECL": 92600,
}

# Packing on one colab-g4-s8 (80 GiB usable VRAM, 100 GiB RAM, 16 vCPUs):
# 2x8 + 2x14 + 2x14 + 1x6 = 78 GiB VRAM <= 80 GiB; 76 GiB RAM; 14 vCPUs.
ARM_RESOURCES: dict[ArmKind, Resources] = {
    "sequential": Resources(vram_gb=8, ram_gb=10, vcpus=2),
    "closed-loop-warm": Resources(vram_gb=14, ram_gb=12, vcpus=2),
    "cold-global-loop": Resources(vram_gb=14, ram_gb=12, vcpus=2),
    "yardstick-21d": Resources(vram_gb=6, ram_gb=8, vcpus=2),
}


def _geo_fast_input() -> Input:
    return Input(
        name=GEO_FAST_INPUT_NAME,
        key=GEO_FAST_KEY,
        uri=GEO_FAST_URI,
        sha256=GEO_FAST_SHA256,
        size_bytes=GEO_FAST_SIZE_BYTES,
    )


class JobConfig(StrictModel):
    """Serializable Etude training job config for Stage 2 Test 1."""

    arm: ArmKind
    smoke: bool = False
    probe: bool = False
    device: Literal["cpu", "mps", "cuda"] = "cuda"
    active_seconds: float = Field(default=ACTIVE_SECONDS, gt=0.0)
    max_cycles: int = Field(default=10_000, ge=1)
    checkpoint_every_seconds: float = Field(default=3600.0, gt=0.0)
    streams: int = Field(default=128, ge=2)
    workers: int = Field(default=2, ge=1)
    threads: int = Field(default=2, ge=1)
    rows: int = Field(default=512, ge=1)
    pools_per_cycle: int = Field(default=16, ge=1)
    builds_per_pool: int = Field(default=2, ge=1)
    human_opponents_per_pool: int = Field(default=2, ge=1)
    aux_steps_per_cycle: int = Field(default=4, ge=0)
    play_updates_per_cycle: int = Field(default=1, ge=0)
    built_decks_eps: float = Field(default=0.25, ge=0.0, lt=1.0)
    pilot_lr: float = Field(default=3e-5, gt=0.0)
    builder_lr: float = Field(default=3e-4, gt=0.0)
    encoder_lr: float = Field(default=3e-5, gt=0.0)

    def to_closed_loop(self) -> ClosedLoopConfig:
        is_yardstick = self.arm == "yardstick-21d"
        if self.smoke:
            policy = SMOKE_MODEL
            builder = DeckBuilderConfig(
                width=64,
                heads=4,
                set_depth=2,
                max_cards=42,
                card_encoder_mode="yardstick_21d"
                if is_yardstick
                else "shared_catalog_tokens",
                wubrg_symmetry=not is_yardstick,
            )
            return ClosedLoopConfig(
                arm=self.arm,
                policy=policy,
                builder=builder,
                device=self.device,
                precision="float32",
                active_seconds=self.active_seconds,
                max_cycles=self.max_cycles,
                checkpoint_every_seconds=self.checkpoint_every_seconds,
                pools_per_cycle=self.pools_per_cycle,
                builds_per_pool=self.builds_per_pool,
                human_opponents_per_pool=self.human_opponents_per_pool,
                arena_max_steps=60,
                builder_epochs=1,
                builder_step_subsample=4,
                builder_lr=self.builder_lr,
                encoder_lr=self.encoder_lr,
                aux_steps_per_cycle=self.aux_steps_per_cycle,
                aux_batch_size=8,
                play_updates_per_cycle=self.play_updates_per_cycle,
                built_decks_eps=self.built_decks_eps,
                built_decks_capacity_per_set=8,
                streams=self.streams,
                transitions_per_stream=2,
                workers=self.workers,
                threads=self.threads,
                rows=self.rows,
                pilot_lr=self.pilot_lr,
                schedule_transitions=100_000,
            )
        policy = MODEL
        builder = DeckBuilderConfig(
            width=256,
            heads=4,
            set_depth=4,
            max_cards=42,
            card_encoder_mode="yardstick_21d"
            if is_yardstick
            else "shared_catalog_tokens",
            wubrg_symmetry=not is_yardstick,
        )
        return ClosedLoopConfig(
            arm=self.arm,
            policy=policy,
            builder=builder,
            device=self.device,
            active_seconds=self.active_seconds,
            max_cycles=self.max_cycles,
            checkpoint_every_seconds=self.checkpoint_every_seconds,
            pools_per_cycle=self.pools_per_cycle,
            builds_per_pool=self.builds_per_pool,
            human_opponents_per_pool=self.human_opponents_per_pool,
            builder_lr=self.builder_lr,
            encoder_lr=self.encoder_lr,
            aux_steps_per_cycle=self.aux_steps_per_cycle,
            play_updates_per_cycle=self.play_updates_per_cycle,
            built_decks_eps=self.built_decks_eps,
            streams=self.streams,
            workers=self.workers,
            threads=self.threads,
            rows=self.rows,
            pilot_lr=self.pilot_lr,
            pilot_tau_scale=0.00786271 if self.arm == "closed-loop-warm" else 0.1,
            pilot_tau_power=0.0 if self.arm == "closed-loop-warm" else 0.5,
        )


def _synthetic_smoke_pools(
    population: Population, *, count: int = 8, seed: int = 0
) -> tuple[Pool, ...]:
    """Generate legal playable Limited pools offline without fetching R2 corpora."""
    rng = np.random.default_rng(seed)
    cards = format_cards(limited_format(population))
    basics = {"Plains", "Island", "Swamp", "Mountain", "Forest"}
    nonbasic_names = [
        name
        for name in cards.names
        if name not in basics and not managym.unsupported_cards([name])
    ]
    if len(nonbasic_names) < 42:
        raise ValueError(f"{population}: fewer than 42 playable nonbasics for smoke")
    pools: list[Pool] = []
    for i in range(count):
        picks = rng.choice(nonbasic_names, size=42, replace=False).tolist()
        pool_cards = {name: 1 for name in picks}
        main_spells = picks[:23]
        human_build: dict[str, int] = {name: 1 for name in main_spells}
        human_build["Plains"] = 9
        human_build["Forest"] = 8
        pools.append(
            Pool(
                id=f"{population.lower()}-smoke-{i}",
                cards=pool_cards,
                human_build=human_build,
                split="train",
            )
        )
    return tuple(pools)


def train(config: JobConfig) -> None:
    """Etude entry point for every Stage 2 Test 1 training job."""
    loop_cfg = config.to_closed_loop()
    with track(clocks=CLOCKS, config=config) as run:
        if config.smoke:
            train_pools: dict[Population, tuple[Pool, ...]] = {
                "TLA": _synthetic_smoke_pools("TLA", count=6, seed=run.seed),
                "FDN": _synthetic_smoke_pools("FDN", count=6, seed=run.seed + 1),
            }
            pretrained = None
        else:
            train_pools = {
                pop: playable_population_pools(pop, "train") for pop in TRAIN_SETS
            }
            pretrained = (
                run.input(GEO_FAST_INPUT_NAME)
                if config.arm != "cold-global-loop"
                else None
            )
        run_closed_loop(loop_cfg, run, train_pools, pretrained_pilot=pretrained)


def train_probe(config: JobConfig) -> None:
    """10-minute Colab G4 throughput/VRAM sanity probe across all three primary arms."""
    with track(clocks=CLOCKS, config=config) as run:
        train_pools = {
            pop: playable_population_pools(pop, "train") for pop in TRAIN_SETS
        }
        pretrained = run.input(GEO_FAST_INPUT_NAME)
        summary: dict[str, Any] = {}
        for idx, arm in enumerate(PRIMARY_ARMS):
            arm_cfg = config.model_copy(
                update={
                    "arm": arm,
                    "max_cycles": 2,
                    "active_seconds": 600.0,
                    "pilot_lr": 3e-5 if arm == "closed-loop-warm" else 1e-4,
                    "encoder_lr": 3e-5 if arm != "cold-global-loop" else 1e-4,
                }
            )
            sub_dir = run.out / f"probe-{arm}"
            sub_dir.mkdir(parents=True, exist_ok=True)
            t0 = perf_counter()
            metrics = run_closed_loop(
                arm_cfg.to_closed_loop(),
                run,
                train_pools,
                pretrained_pilot=None if arm == "cold-global-loop" else pretrained,
            )
            summary[arm] = {
                "wall_seconds": perf_counter() - t0,
                "vram_peak_gib": float(metrics.get("coordinates/vram_peak_bytes", 0.0))
                / (1024**3),
                "rss_gib": float(metrics.get("coordinates/rss_bytes", 0.0)) / (1024**3),
                "time_build_arena": metrics.get("time/build_arena", 0.0),
                "time_play_rl": metrics.get("time/play_rl", 0.0),
                "win_vs_human": metrics.get("build/win_vs_human", 0.0),
                "mean_land_count": metrics.get("build/mean_land_count", 0.0),
            }
        atomic_json(run.out / "probe_summary.json", summary)


def _smoke_job_config(arm: ArmKind) -> JobConfig:
    return JobConfig(
        arm=arm,
        smoke=True,
        device="cpu",
        active_seconds=30.0,
        max_cycles=1,
        checkpoint_every_seconds=1.0,
        streams=4,
        workers=1,
        threads=1,
        rows=32,
        pools_per_cycle=1,
        builds_per_pool=2,
        human_opponents_per_pool=1,
        aux_steps_per_cycle=1,
        play_updates_per_cycle=1
        if arm in ("closed-loop-warm", "cold-global-loop")
        else 0,
    )


def training_jobs() -> list[TrainingJob[JobConfig]]:
    """Declare Colab-only matched-compute arms within the <= $15.00 hard ceiling."""
    stage = os.environ.get("MANABOT_STAGE2_STAGE", "train").strip().lower()
    is_smoke_stage = stage == "smoke"
    train_inputs = (
        () if is_smoke_stage else tuple(corpus_input(pop) for pop in TRAIN_SETS)
    )
    warm_inputs = () if is_smoke_stage else (*train_inputs, _geo_fast_input())

    if stage == "probe":
        probe_cfg = JobConfig(
            arm="closed-loop-warm",
            probe=True,
            active_seconds=600.0,
            max_cycles=2,
            checkpoint_every_seconds=600.0,
            pools_per_cycle=8,
        )
        return [
            TrainingJob(
                name="g4-probe",
                train=train_probe,
                config=probe_cfg,
                smoke=_smoke_job_config("closed-loop-warm"),
                environment=(
                    Variable(name="OMP_NUM_THREADS", value="2"),
                    Variable(name="MKL_NUM_THREADS", value="2"),
                    Variable(
                        name="PYTORCH_CUDA_ALLOC_CONF",
                        value="expandable_segments:True",
                    ),
                ),
                seeds=(PRIMARY_SEEDS[0],),
                repo=str(ROOT),
                setup=machine_setup(" --extra artifacts"),
                inputs=warm_inputs,
                extras=("artifacts",),
                resources=ARM_RESOURCES["closed-loop-warm"],
                max_hours=COLAB_LEASE_HOURS,
                max_usd=Decimal("0.60"),
                max_attempts=1,
            )
        ]

    # Full Stage 2 Test 1: 3 primary arms x 2 seeds + 1 diagnostic 21D yardstick.
    # Total declared cap = 6 * $2.20 + 1 * $1.20 = $14.40 <= $15.00 hard ceiling.
    specs: list[tuple[ArmKind, tuple[int, ...], float, Decimal, int, float, float]] = [
        ("sequential", PRIMARY_SEEDS, ACTIVE_SECONDS, Decimal("2.20"), 12, 3e-5, 3e-5),
        (
            "closed-loop-warm",
            PRIMARY_SEEDS,
            ACTIVE_SECONDS,
            Decimal("2.20"),
            12,
            3e-5,
            3e-5,
        ),
        (
            "cold-global-loop",
            PRIMARY_SEEDS,
            ACTIVE_SECONDS,
            Decimal("2.20"),
            12,
            1e-4,
            1e-4,
        ),
        (
            "yardstick-21d",
            YARDSTICK_SEEDS,
            YARDSTICK_ACTIVE_SECONDS,
            Decimal("1.20"),
            12,
            3e-5,
            3e-5,
        ),
    ]
    jobs: list[TrainingJob[JobConfig]] = []
    for arm, seeds, active_s, max_usd, attempts, pilot_lr, enc_lr in specs:
        cfg = JobConfig(
            arm=arm,
            active_seconds=active_s,
            pilot_lr=pilot_lr,
            encoder_lr=enc_lr,
            play_updates_per_cycle=1
            if arm in ("closed-loop-warm", "cold-global-loop")
            else 0,
        )
        jobs.append(
            TrainingJob(
                name=arm,
                train=train,
                config=cfg,
                smoke=_smoke_job_config(arm),
                environment=(
                    Variable(name="OMP_NUM_THREADS", value="2"),
                    Variable(name="MKL_NUM_THREADS", value="2"),
                    Variable(
                        name="PYTORCH_CUDA_ALLOC_CONF",
                        value="expandable_segments:True",
                    ),
                ),
                seeds=seeds,
                repo=str(ROOT),
                setup=machine_setup(" --extra artifacts"),
                inputs=train_inputs if arm == "cold-global-loop" else warm_inputs,
                extras=("artifacts",),
                resources=ARM_RESOURCES[arm],
                max_hours=COLAB_LEASE_HOURS,
                max_usd=max_usd,
                max_attempts=attempts,
            )
        )
    return jobs


# ---------------------------------------------------------------------------
# Etude eval_jobs(state): Pilot strength tracking on TLA, FDN, and unseen DFT


class EvalDeal(TrophyDeal):
    population: Population


def _eval_environment(population: Population) -> Environment:
    sources = [*scoring_sources(), Path(__file__).resolve()]
    return Environment(
        name=f"stage2-pilot-{population.lower()}-v1",
        files=source_bundle_sha256(sources),
        config={
            "population": population,
            "corpus_sha256": corpus_input(population).sha256,
            "card_digest": managym.world_identity()["card_digest"],
        },
    )


def _pilot_pairing_spec(match: Match[EvalDeal]) -> PairingSpec:
    deal = EvalDeal.model_validate(match.config)
    pools = playable_population_pools(deal.population, "held_out")
    return filtered_pool_pairing(
        deal,
        pools,
        corpus_input(deal.population).sha256,
        arena=f"stage2-pilot-{deal.population.lower()}",
    )


def play_pilot_batch(matches: Sequence[Match[EvalDeal]], emit: Emit[EvalDeal]) -> None:
    play_deals(matches, emit, _pilot_pairing_spec)


def _latest_checkpoints(
    state: ExperimentState,
) -> list[tuple[str, str, int, CheckpointRecord]]:
    latest: dict[tuple[str, int], tuple[str, CheckpointRecord]] = {}
    for run in state.runs:
        arm = run.launch
        policies = [c for c in run.checkpoints if c.role == "policy"]
        if arm not in ALL_ARMS or not policies:
            continue
        best = max(policies, key=lambda c: float(c.at.get("updates", 0.0)))
        prev = latest.get((arm, run.seed))
        if prev is None or float(best.at.get("updates", 0.0)) >= float(
            prev[1].at.get("updates", 0.0)
        ):
            latest[(arm, run.seed)] = (run.job, best)
    return [
        (arm, job, seed, ckpt) for (arm, seed), (job, ckpt) in sorted(latest.items())
    ]


def eval_jobs(state: ExperimentState) -> list[EvalJob]:
    """Schedule `$0` local M4 Max MLX pilot evals on held-out TLA, FDN, and unseen DFT."""
    endpoints = _latest_checkpoints(state)
    if not endpoints:
        return []
    line_count = Counter(line.job for line in state.lines if line.role == "policy")
    heuristic = trophy_heuristic(HEURISTIC_VERSION)
    jobs: list[EvalJob] = []
    for pop in EVAL_BUILD_SETS:
        env = _eval_environment(pop)
        seed_base = EVAL_DEAL_SEEDS[pop]
        for arm_name, job_name, seed, ckpt in endpoints:
            update = int(ckpt.at.get("updates", 0.0))
            name = f"stage2-pilot-{pop.lower()}-{arm_name}-s{seed}-u{update}"
            games = max(1, line_count.get(job_name, 1))
            jobs.append(
                EvalJob(
                    play_batch=play_pilot_batch,
                    checkpoints=(ckpt,),
                    tournament=Benchmark(
                        name=name,
                        environment=env,
                        seatings=tuple(
                            Seating(
                                name=f"{name}-deal-{i + 1}",
                                players=(CheckpointSlot(), heuristic),
                                config=EvalDeal(
                                    population=pop,
                                    first=2 * i,
                                    second=2 * i + 1,
                                    seed=seed_base + i,
                                    precision="bf16",
                                ),
                                games=games,
                                tags=(f"pilot-{pop.lower()}-native-v4",),
                            )
                            for i in range(EVAL_POOLS_PER_SET)
                        ),
                        rollups=CARD_ROLLUPS,
                    ),
                    inputs=(corpus_input(pop),),
                    setup=machine_setup(" --extra artifacts --extra evaluation"),
                    extras=("artifacts", "evaluation"),
                    workers=1,
                    max_hours=2.0,
                    max_usd=Decimal("0.06"),
                    max_attempts=1,
                )
            )
    return jobs


# ---------------------------------------------------------------------------
# Independent Referee & Anti-Goodhart Suite (Local M4 Max MLX, $0)


@dataclass(frozen=True)
class ArmArtifact:
    arm: ArmKind
    seed: int
    pilot_path: Path
    builder_path: Path


def _checkpoint_player_for_path(
    path: Path, *, name: str, job: str, seed: int
) -> CheckpointPlayer:
    resolved = path.resolve()
    ref = CheckpointRef(
        experiment="stage2_closed_loop_build_play",
        job=job,
        seed=seed,
        role="policy",
        name=name,
        at={"updates": 0.0},
        artifact=ArtifactRef(
            uri=resolved.as_uri(),
            sha256=file_sha256(resolved),
            size_bytes=resolved.stat().st_size,
        ),
    )
    return CheckpointPlayer(name=name, checkpoint=ref)


def _paired_bootstrap_ci(
    values: Sequence[float], *, seed: int, draws: int = 10_000
) -> tuple[float, float, float]:
    n = len(values)
    if n == 0:
        return 0.5, 0.0, 1.0
    rng = np.random.default_rng(seed)
    indices = rng.integers(0, n, size=(draws, n), dtype=np.int64)
    interval = bootstrap_mean_interval(values, indices)
    return interval.mean, interval.lower, interval.upper


def _play_paired_deck_wave(
    hero_player: CheckpointPlayer,
    villain_player: CheckpointPlayer,
    hero_decks: Sequence[managym.Deck],
    villain_decks: Sequence[managym.Deck],
    pool_ids: Sequence[str],
    *,
    population_sha256: str,
    seed_base: int,
    precision: EvalPrecision,
    arena: str,
    deal_repeats: int = 2,
) -> list[float]:
    """Play batched replay-verified `(hero_player, hero_deck)` vs `(villain_player, villain_deck)`.

    Uses `leg_indices=(0, 3)` on `matchup_mode="cross"` so `candidate` ALWAYS
    pilots `hero_deck` (leg 0 on the play, leg 3 on the draw) against `opponent`
    piloting `villain_deck`, repeated across `deal_repeats` deal seeds (`2 * deal_repeats`
    games per pool).
    """
    matches: list[Match[dict[str, Any]]] = []
    specs: dict[str, PairingSpec] = {}
    for idx, (pool_id, h_deck, v_deck) in enumerate(
        zip(pool_ids, hero_decks, villain_decks, strict=True)
    ):
        for rep in range(deal_repeats):
            deal_seed = seed_base + idx + rep * 10_000
            m = Match(
                players=(hero_player, villain_player),
                config={
                    "pool_index": idx,
                    "repeat": rep,
                    "seed": deal_seed,
                    "arena": arena,
                },
                games=1,
                index=idx * deal_repeats + rep,
            )
            matches.append(m)
            specs[m.key] = PairingSpec(
                matchup=DeckMatchup(
                    population_sha256=population_sha256,
                    entries=(f"{pool_id}:a", f"{pool_id}:b"),
                    lists=(h_deck, v_deck),
                    decklists="closed",
                ),
                deal=deal_seed,
                matchup_mode="cross",
                game_seconds=120,
                arena=arena,
                precision=precision,
                leg_indices=(0, 3),
            )

    per_pool: list[list[float]] = [[] for _ in range(len(pool_ids))]

    def _emit(match: Match[dict[str, Any]], outcome: Result | Exception) -> None:
        if isinstance(outcome, Exception):
            raise outcome
        pool_idx = int(match.config["pool_index"])
        leg_scores = [
            float(row["score"])
            for row in outcome.tables.get("plays", ())
            if row.get("seat") == 0
            and row.get("valid")
            and row.get("score") is not None
        ]
        if leg_scores:
            per_pool[pool_idx].append(float(np.mean(leg_scores)))

    play_deals(matches, _emit, lambda m: specs[m.key])
    return [float(np.mean(vals)) if vals else 0.5 for vals in per_pool]


def evaluate_referees_local(
    arms: Sequence[ArmArtifact],
    *,
    out_dir: Path,
    pools_per_set: int = EVAL_POOLS_PER_SET,
    device: str = "mlx",
    precision: EvalPrecision = "bf16",
    geo_fast_path: Path | None = None,
    tla_pure_rl_path: Path | None = None,
    smoke: bool = False,
) -> dict[str, Any]:
    """Run Referees 1, 2, and 3 on identical held-out & strictly unseen pools ($0 local)."""
    out_dir.mkdir(parents=True, exist_ok=True)
    os.environ["MANABOT_EVAL_DEVICE"] = device

    eval_sets = ("TLA", "FDN") if smoke else EVAL_BUILD_SETS
    cross_sets = ("TLA", "FDN") if smoke else CROSSPLAY_SETS
    all_sets = tuple(dict.fromkeys((*eval_sets, *cross_sets)))

    pools_by_set: dict[Population, tuple[Pool, ...]] = {}
    sha_by_set: dict[Population, str] = {}
    for pop in all_sets:
        if smoke:
            pools_by_set[pop] = _synthetic_smoke_pools(
                pop, count=pools_per_set, seed=92900
            )
            sha_by_set[pop] = f"{0:064x}"
        else:
            pools_by_set[pop] = playable_population_pools(pop, "held_out")[
                :pools_per_set
            ]
            sha_by_set[pop] = corpus_input(pop).sha256

    # Step 1: Build complete 40-card decks deterministically for every arm on every pool.
    torch_dev = (
        "cpu"
        if device == "cpu"
        else ("mps" if torch.backends.mps.is_available() else "cpu")
    )
    built_decks: dict[str, dict[Population, list[managym.Deck]]] = {}
    build_stats: dict[str, dict[Population, dict[str, float]]] = {}
    for item in arms:
        key = f"{item.arm}@{item.seed}"
        builder, encoder, _ = load_deck_builder(item.builder_path, device=torch_dev)
        built_decks[key] = {}
        build_stats[key] = {}
        for pop in all_sets:
            decks = build_decks_for_pools(
                builder,
                encoder,
                pools_by_set[pop],
                device=torch_dev,
                greedy=True,
                seed=item.seed,
            )
            built_decks[key][pop] = decks
            build_stats[key][pop] = deck_diagnostics(decks)

    # Step 2: Referee 1 (Self-Pilot vs. 7-Win Human Build) & Referee 2 (External Referees).
    external_refs: list[tuple[str, CheckpointPlayer]] = []
    if geo_fast_path is not None and geo_fast_path.is_file():
        external_refs.append(
            (
                "geo-fast-u2500",
                _checkpoint_player_for_path(
                    geo_fast_path, name="geo-fast-u2500", job="geo-fast", seed=40902
                ),
            )
        )
    if tla_pure_rl_path is not None and tla_pure_rl_path.is_file():
        external_refs.append(
            (
                "tla-pure-rl-s91002",
                _checkpoint_player_for_path(
                    tla_pure_rl_path,
                    name="tla-pure-rl-s91002",
                    job="tla-pure-rl",
                    seed=91002,
                ),
            )
        )

    deal_repeats = 1 if smoke else 2
    ref1_results: dict[str, Any] = {}
    ref2_results: dict[str, Any] = {}
    for item in arms:
        key = f"{item.arm}@{item.seed}"
        self_player = _checkpoint_player_for_path(
            item.pilot_path, name=key, job=item.arm, seed=item.seed
        )
        ref1_results[key] = {}
        ref2_results[key] = {rname: {} for rname, _ in external_refs}
        for pop in eval_sets:
            pools = pools_by_set[pop]
            pool_ids = [p.id for p in pools]
            human_decks = [pool_human_deck(p) for p in pools]
            decks = built_decks[key][pop]
            seed_base = EVAL_DEAL_SEEDS[pop]

            per_pool_r1 = _play_paired_deck_wave(
                self_player,
                self_player,
                decks,
                human_decks,
                pool_ids,
                population_sha256=sha_by_set[pop],
                seed_base=seed_base,
                precision=precision,
                arena=f"stage2-ref1-{pop.lower()}",
                deal_repeats=deal_repeats,
            )
            mean, lo, hi = _paired_bootstrap_ci(per_pool_r1, seed=seed_base)
            ref1_results[key][pop] = {
                "mean": mean,
                "ci95": [lo, hi],
                "pools": len(per_pool_r1),
                "per_pool": per_pool_r1,
            }
            for rname, ext_player in external_refs:
                per_pool_r2 = _play_paired_deck_wave(
                    ext_player,
                    ext_player,
                    decks,
                    human_decks,
                    pool_ids,
                    population_sha256=sha_by_set[pop],
                    seed_base=seed_base,
                    precision=precision,
                    arena=f"stage2-ref2-{rname}-{pop.lower()}",
                    deal_repeats=deal_repeats,
                )
                m2, lo2, hi2 = _paired_bootstrap_ci(per_pool_r2, seed=seed_base + 1)
                ref2_results[key][rname][pop] = {
                    "mean": m2,
                    "ci95": [lo2, hi2],
                    "pools": len(per_pool_r2),
                }

    # Step 3: Referee 3 (Full-System Cross-Play across identical pools).
    ref3_results: dict[str, Any] = {}
    arm_by_seed: dict[int, dict[ArmKind, ArmArtifact]] = {}
    for item in arms:
        arm_by_seed.setdefault(item.seed, {})[item.arm] = item
    pair_order: tuple[tuple[ArmKind, ArmKind], ...] = (
        ("closed-loop-warm", "sequential"),
        ("closed-loop-warm", "cold-global-loop"),
        ("sequential", "cold-global-loop"),
    )
    for seed, by_arm in sorted(arm_by_seed.items()):
        for arm_a, arm_b in pair_order:
            if arm_a not in by_arm or arm_b not in by_arm:
                continue
            key_a = f"{arm_a}@{seed}"
            key_b = f"{arm_b}@{seed}"
            pair_key = f"{key_a}__vs__{key_b}"
            player_a = _checkpoint_player_for_path(
                by_arm[arm_a].pilot_path, name=key_a, job=arm_a, seed=seed
            )
            player_b = _checkpoint_player_for_path(
                by_arm[arm_b].pilot_path, name=key_b, job=arm_b, seed=seed
            )
            ref3_results[pair_key] = {}
            for pop in cross_sets:
                pools = pools_by_set[pop]
                pool_ids = [p.id for p in pools]
                seed_base = EVAL_DEAL_SEEDS[pop]
                per_pool = _play_paired_deck_wave(
                    player_a,
                    player_b,
                    built_decks[key_a][pop],
                    built_decks[key_b][pop],
                    pool_ids,
                    population_sha256=sha_by_set[pop],
                    seed_base=seed_base,
                    precision=precision,
                    arena=f"stage2-ref3-{pop.lower()}",
                    deal_repeats=deal_repeats,
                )
                m3, lo3, hi3 = _paired_bootstrap_ci(per_pool, seed=seed_base + 2)
                ref3_results[pair_key][pop] = {
                    "mean": m3,
                    "ci95": [lo3, hi3],
                    "pools": len(per_pool),
                }

    payload = {
        "device": device,
        "precision": precision,
        "pools_per_set": pools_per_set,
        "build_stats": build_stats,
        "referee_1_self_vs_human": ref1_results,
        "referee_2_external_vs_human": ref2_results,
        "referee_3_full_system_crossplay": ref3_results,
        "forge_available": which("java") is not None,
    }
    atomic_json(out_dir / "referees_summary.json", payload)
    return payload


def run_representation_check(
    encoders: Mapping[str, CardRulesEncoder],
    *,
    out_dir: Path,
    device: str = "cpu",
    e0_steps: int = 1500,
    e0_perms: int = 4,
    smoke: bool = False,
) -> dict[str, Any]:
    """Check 4 (Bitter-Lesson test): E0 cross-set deck belief + unseen role clustering."""
    out_dir.mkdir(parents=True, exist_ok=True)
    results: dict[str, Any] = {"e0_cross_set_belief": {}, "unseen_role_clustering": {}}

    # 1. Unseen Standard (DFT/EOE/TDM/ECL) + Cube functional role clustering.
    role_examples = unseen_role_examples(
        UNSEEN_ROLE_SETS, ROLE_EXCLUDED_SETS, cube_path=CUBE_STAPLES_PATH
    )
    role_defs = [cid for cid, _, _ in role_examples]
    role_labels = [role for _, _, role in role_examples]
    for name, enc in encoders.items():
        embs = extract_card_rule_embeddings(enc, role_defs)
        results["unseen_role_clustering"][name] = role_coherence_metrics(
            embs, role_labels
        )

    # 2. E0 zero-shot cross-set deck belief (FDN, VOW, FRA, TLA; color-bridge readout).
    populations = e0.smoke_populations() if smoke else e0.corpus_populations(None)
    e0_targets = ("tla",) if smoke else e0.SETS
    e0_archetype = ArchetypeSettings(color=True, bridge="color")

    for name, enc in encoders.items():
        fold_out: dict[str, Any] = {}
        for target in e0_targets:
            fit, _ = e0.fold_splits(populations, target, smoke=smoke)
            sources = [s for s in e0.SETS if s != target]
            union_fmt = managym.format.Limited.of_boosters(list(e0.SETS))
            union_cards = format_cards(union_fmt)
            member_names = [*sources, target]
            members = [
                member_format(s, managym.format.Limited.of_boosters([s]))
                for s in member_names
            ]
            target_member_idx = len(sources)
            n_decks = sum(len(fit[s]) for s in sources)
            e0_cfg = DeckBeliefTraining(
                max_games_buffer=max(n_decks, 1),
                batch_size=16 if smoke else 128,
                sem_dim=16 if smoke else 64,
                card_dim=16 if smoke else 128,
                hidden_dim=32 if smoke else 512,
                context_dim=8 if smoke else 64,
                trajectory_fraction=0.0,
            )
            ext_table = extract_card_rule_embeddings(
                enc, [int(c) for c in union_cards.columns]
            )
            trainer = create_external_e0_trainer(
                union_fmt,
                ext_table,
                config=e0_cfg,
                members=members,
                archetypes=e0_archetype,
                device=device,
                seed=0,
            )
            for member_idx, s in enumerate(sources):
                examples = fit[s]
                if not examples:
                    continue
                counts = np.stack(
                    [union_cards.counts(row.main) for row in examples], dtype=np.int32
                )
                trainer.model.record_decks(counts, member=member_idx)
                for row, deck_vec in zip(examples, counts, strict=True):
                    trainer.buffer.append(
                        GameTrajectory(
                            row.pool_id, (deck_vec, deck_vec), (), member_idx
                        )
                    )
            train_steps(
                trainer,
                steps=10 if smoke else e0_steps,
                balance_weight=BALANCE_WEIGHT,
                stats_weight=STATS_WEIGHT,
            )
            target_pop = populations[target]
            target_held = target_pop.held_out()[
                : (8 if smoke else len(target_pop.held_out()))
            ]
            # Evaluate zero-shot IWAE across reveal counts on the held-out target set.
            rows = e0.reveal_rows(target_held, target_pop.cards)
            scores = e0.score_model(
                trainer.model,
                rows,
                target_pop.cards,
                perms=2 if smoke else e0_perms,
                member_index=target_member_idx,
            )
            remaining = np.stack([row.remaining for row in rows.values()])
            basic = np.stack([row.basic_draws for row in rows.values()])
            nonbasic = remaining - basic
            fold_out[target] = {
                "mean_iwae": float(
                    scores.iwae_nll.sum() / max(int(remaining.sum()), 1)
                ),
                "basic_iwae": float(
                    scores.iwae_draws.basic.sum() / max(int(basic.sum()), 1)
                ),
                "nonbasic_iwae": float(
                    scores.iwae_draws.nonbasic.sum() / max(int(nonbasic.sum()), 1)
                ),
                "pools": len(target_held),
            }
        results["e0_cross_set_belief"][name] = fold_out

    # Include 21D yardstick reference on unseen roles for direct comparison.
    if role_defs:
        from manabot.training.built_decks import catalog_card_features_21d

        feats21 = catalog_card_features_21d()[np.asarray(role_defs, dtype=np.int64)]
        results["unseen_role_clustering"]["yardstick-21d-reference"] = (
            role_coherence_metrics(feats21, role_labels)
        )

    atomic_json(out_dir / "representation_check.json", results)
    return results


# ---------------------------------------------------------------------------
# Report declaration


def report() -> Report:
    return Report(
        title="Stage 2 Test 1: Sequential vs. Closed-Loop Build<->Play vs. Cold Global Loop",
        summary=(
            "Matched 4h Colab G4 arms (~$8.20 of $15): warm closed-loop Build<->Play "
            "decks won 20.2% vs 7-win human builds under external pilots at T=1.0, "
            "vs 16.5% sequential (+3.7 pp [-0.5, +7.9]) and 13.5% 21D, with pilot "
            "strength preserved (72.4% vs 72.9%). Cold u0 built the best decks (21.7%) "
            "but lost 2/3 of cross-play on a 37% pilot. Greedy basic-land flooding and "
            "4-color piles cap every builder; fix both before promoting anything."
        ),
        tier="experiment",
        verdict="deferred",
        baseline="sequential",
        clock="training_seconds",
        score=Score(table="plays", value="score", reference=0.5, range=(0, 1)),
        tags=(
            "stage-2",
            "deckbuilding",
            "closed-loop",
            "catalog-tokens",
            "wubrg-symmetry",
            "tla",
            "fdn",
            "dft",
        ),
        revisit=(
            "A builder with a separate land decision and BC warm start shows warm "
            "closed-loop within 2 pp of sequential under external referees -> prefer "
            "frozen-pilot sequential",
            "A build-cycle-matched cold-loop builder beats warm closed-loop decks -> "
            "deck gain is builder exposure, not co-training",
            "Masked-deck aux with held-out-set validation beats frozen-rl-scene on "
            "unseen DFT E0 -> promote the shared encoder for deck belief",
        ),
        body=markdown_file("reports/stage2_closed_loop_build_play.md"),
        evals=(
            *(
                Curve(
                    title=f"Pilot Held-Out {pop} vs. native-v4",
                    matches=Matches(tag=f"pilot-{pop.lower()}-native-v4"),
                )
                for pop in EVAL_BUILD_SETS
            ),
        ),
        ml=(
            Series(
                title="Builder Win Rate (Arena)",
                keys=("build/win_vs_human", "build/win_vs_sibling"),
            ),
            Series(
                title="Built Deck Diagnostics",
                keys=("build/mean_land_count", "build/stop_at_40_rate"),
            ),
            Series(
                title="Masked-Deck Auxiliary Loss (5! WUBRG)",
                keys=("aux/masked_deck_loss",),
            ),
            Series(
                title="Builder RL & V_deck Losses",
                keys=("build/policy_loss", "build/v_deck_mse", "build/v_deck_corr"),
            ),
        ),
        perf=(
            Series(
                title="Cycle Timing",
                keys=(
                    "time/build_rollout",
                    "time/build_arena",
                    "time/build_learn",
                    "time/play_rl",
                ),
                unit="seconds",
            ),
            Series(
                title="Peak VRAM",
                keys=("coordinates/vram_peak_bytes",),
                unit="bytes",
            ),
            Series(
                title="Process RSS",
                keys=("coordinates/rss_bytes",),
                unit="bytes",
            ),
        ),
    )


# ---------------------------------------------------------------------------
# CLI: offline CPU smoke & local M4 Max referee execution


def run_smoke(out_root: Path) -> dict[str, Any]:
    """Run all 4 arms via `etude train` + Referees 1-3 + Check 4 offline on CPU."""
    out_root.mkdir(parents=True, exist_ok=True)
    track_dir = out_root / "track"
    home_dir = out_root / "etude-home"
    track_dir.mkdir(parents=True, exist_ok=True)
    home_dir.mkdir(parents=True, exist_ok=True)

    env = {
        **os.environ,
        "ETUDE_TRACK_DIR": str(track_dir),
        "ETUDE_HOME": str(home_dir),
        "MANABOT_STAGE2_STAGE": "smoke",
        "OMP_NUM_THREADS": "1",
        "MKL_NUM_THREADS": "1",
        "PYTHONDONTWRITEBYTECODE": "1",
    }
    artifacts: list[ArmArtifact] = []
    encoders: dict[str, CardRulesEncoder] = {}

    for arm in ALL_ARMS:
        cfg = _smoke_job_config(arm)
        subprocess.run(
            [
                sys.executable,
                "-m",
                "etude",
                "train",
                str(ROOT / "experiments/stage2_closed_loop_build_play.py"),
                "--job",
                arm,
                "--seed",
                "92001",
                "--config",
                cfg.model_dump_json(),
            ],
            env=env,
            check=True,
        )
        run_out = track_dir / "stage2_closed_loop_build_play" / f"{arm}@92001" / "out"
        policy_files = sorted((run_out / "policies").glob("*-ema.safetensors"))
        builder_file = run_out / "builders" / "latest-builder.safetensors"
        if not policy_files or not builder_file.is_file():
            raise RuntimeError(
                f"smoke run for {arm} did not produce policy + builder checkpoints"
            )
        artifacts.append(
            ArmArtifact(
                arm=arm,
                seed=92001,
                pilot_path=policy_files[-1],
                builder_path=builder_file,
            )
        )
        if arm != "yardstick-21d":
            _, enc, _ = load_deck_builder(builder_file, device="cpu")
            assert enc is not None
            encoders[arm] = enc

    ref_summary = evaluate_referees_local(
        artifacts,
        out_dir=out_root / "referees",
        pools_per_set=2,
        device="cpu",
        precision="float32",
        geo_fast_path=artifacts[0].pilot_path,
        smoke=True,
    )
    rep_summary = run_representation_check(
        encoders, out_dir=out_root / "rep_check", device="cpu", smoke=True
    )
    # Also verify Etude report builds cleanly from the smoke track store.
    subprocess.run(
        [
            sys.executable,
            "-m",
            "etude",
            "smoke",
            str(ROOT / "experiments/stage2_closed_loop_build_play.py"),
            "--step",
            "report",
            "--source",
            str(track_dir),
        ],
        env=env,
        check=True,
    )
    return {"referees": ref_summary, "representation": rep_summary}


def main(argv: Sequence[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    p_smoke = sub.add_parser(
        "smoke", help="Run full offline CPU smoke across all 4 arms + referees"
    )
    p_smoke.add_argument("--out", type=Path, default=None)

    p_ref = sub.add_parser(
        "referees", help="Run Referees 1-3 locally on M4 Max MLX ($0)"
    )
    p_ref.add_argument("--runs-root", type=Path, required=True)
    p_ref.add_argument("--out", type=Path, required=True)
    p_ref.add_argument("--pools", type=int, default=EVAL_POOLS_PER_SET)
    p_ref.add_argument("--device", type=str, default="mlx")
    p_ref.add_argument("--precision", type=str, default="bf16")
    p_ref.add_argument("--geo-fast", type=Path, default=None)
    p_ref.add_argument("--tla-pure-rl", type=Path, default=None)

    p_rep = sub.add_parser(
        "rep-check", help="Run Check 4 (E0 + unseen role clustering) locally"
    )
    p_rep.add_argument("--runs-root", type=Path, required=True)
    p_rep.add_argument("--out", type=Path, required=True)
    p_rep.add_argument("--device", type=str, default="cpu")

    args = parser.parse_args(argv)
    if args.command == "smoke":
        if args.out is not None:
            summary = run_smoke(args.out)
        else:
            with TemporaryDirectory(prefix="stage2-smoke-") as tmp:
                summary = run_smoke(Path(tmp))
        print(
            json.dumps(
                {"ok": True, "arms": list(summary["referees"]["build_stats"])}, indent=2
            )
        )
        return 0

    def _discover_artifacts(runs_root: Path) -> list[ArmArtifact]:
        found: list[ArmArtifact] = []
        for arm in ALL_ARMS:
            seeds = YARDSTICK_SEEDS if arm == "yardstick-21d" else PRIMARY_SEEDS
            for seed in seeds:
                run_dir = runs_root / f"{arm}@{seed}" / "out"
                policies = sorted((run_dir / "policies").glob("*-ema.safetensors"))
                builder = run_dir / "builders" / "latest-builder.safetensors"
                if policies and builder.is_file():
                    found.append(ArmArtifact(arm, seed, policies[-1], builder))
        return found

    if args.command == "referees":
        artifacts = _discover_artifacts(args.runs_root)
        if not artifacts:
            raise SystemExit(
                f"No completed Stage 2 artifacts found under {args.runs_root}"
            )
        geo_path = args.geo_fast
        if geo_path is None:
            geo_path = fetch_etude_checkpoint(
                GEO_FAST_U2500.artifact,
                args.out / "cache" / "geo_fast_u2500.safetensors",
            )
        tla_path = args.tla_pure_rl
        if tla_path is None:
            tla_path = fetch_etude_checkpoint(
                TLA_PURE_RL_S91002.artifact,
                args.out / "cache" / "tla_pure_rl_s91002.safetensors",
            )
        summary = evaluate_referees_local(
            artifacts,
            out_dir=args.out,
            pools_per_set=args.pools,
            device=args.device,
            precision=args.precision,
            geo_fast_path=geo_path,
            tla_pure_rl_path=tla_path,
        )
        print(json.dumps(summary["build_stats"], indent=2))
        return 0

    if args.command == "rep-check":
        artifacts = _discover_artifacts(args.runs_root)
        encoders: dict[str, CardRulesEncoder] = {}
        for item in artifacts:
            if item.arm == "yardstick-21d":
                continue
            _, enc, _ = load_deck_builder(item.builder_path, device=args.device)
            if enc is not None:
                encoders[f"{item.arm}@{item.seed}"] = enc
        summary = run_representation_check(
            encoders, out_dir=args.out, device=args.device
        )
        print(json.dumps(summary["unseen_role_clustering"], indent=2))
        return 0

    return 1


if __name__ == "__main__":
    raise SystemExit(main())
