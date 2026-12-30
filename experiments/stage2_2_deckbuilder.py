"""Stage 2.2 Deckbuilder Sprint: Fixed Stage 2 Basic Allocation + Color-Plan + MDLM vs Zero-Human ExIt+JEPA.

Fixes Stage 2.1's two bottlenecks (Stage 2 basic-land allocation trapped at `ln(5) = 1.609`
and Stage 1 drafting `3.1-3.9` spell colors) on frozen 9-set RL champion
`big_scene_9set_jace_r2/jace-geometric-fast@40902` (`u2500-ema`, `sha256=d108602d...`):
- Shared Fixed `Stage2BasicAllocator`: attends strictly to selected nonbasics
  (`in_deck_nb > 0`, zero sideboard leakage) through a dedicated `CatalogTokenConvAttn`
  syntax branch + isolated `CardColorSyntaxHead` (positive per-card WUBRG demand/supply
  into log-linear pip-proportionality), `basic_loss_weight=5.0`, and
  `wubrg_symmetry=False` when fine-tuning from unpermuted `geo-fast u2500`.
- Shared `ColorPlanHead`: commits Stage 1 (both autoregressive and MDLM) to a learned
  WUBRG color plan and conditions each card via learned on-plan/off-plan `CatalogTokens`
  affinity (zero hand-crafted features, zero card IDs at inference).

Three matched-compute arms (Colab ONLY, `colab-g4-s8` preferred with `max_hours=11.9`,
`colab-l4-4x-s2` fallback, hard cap `<= $12.00` / `120 CU`; strictly disjoint training
sets `FIN, SPM, SOS, HOB, TMT` — zero `TLA, FDN, DFT, EOE, TDM, ECL, MSH`):
1. `plan-bc-exit`: Autoregressive Stage 1 + Color-Plan -> Fixed Stage 2 basics;
   Phase 1 disjoint-5-set BC kickstart -> Phase 2 ExIt self-play refinement.
2. `mdlm-bc-exit`: Order-invariant Masked-Set Diffusion (`{SIDEBOARD, IN_DECK, MASK}`,
   parallel unmasking + `V_deck`/confidence multi-card re-masking) -> Fixed Stage 2 basics;
   Phase 1 disjoint-5-set BC kickstart -> Phase 2 ExIt self-play refinement.
3. `plan-exit-jepa-zero-human`: ZERO human decklists! Color-Plan + Fixed Stage 2 basics +
   2-color-core-seeded ExIt exploration + `T4/T6/T8` Deck-to-Board JEPA predictor.

Mandatory `$0` Pre-GPU Gate (FAIL CLOSED) before renting any GPU:
    uv run --extra artifacts python -m experiments.stage2_2_deckbuilder bc-gate --steps 300
    uv run etude check experiments/stage2_2_deckbuilder.py
    uv run --extra artifacts python -m experiments.stage2_2_deckbuilder smoke
    doppler run -p manabot -c prd -- uv run etude limit set stage2_2_deckbuilder --max-usd 12
    doppler run -p manabot -c prd -- uv run etude launch \
      experiments/stage2_2_deckbuilder.py --revision COMMIT \
      --rent colab-g4-s8 --source r2://manabot/jobs --quote
"""

from __future__ import annotations

import argparse
from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from decimal import Decimal
import json
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
from typing import Any, Literal

from etude import Resources
from etude.checkpoints import CheckpointRecord, CheckpointRef
from etude.eval.records import (
    Benchmark,
    CheckpointPlayer,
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
import psutil
from pydantic import Field
import torch

from experiments import cross_set_deck_belief as e0
from manabot.backends.torch.checkpoint import load_policy, seed as seed_torch
from manabot.backends.torch.deck_hypothesis_fit import (
    BALANCE_WEIGHT,
    STATS_WEIGHT,
    train_steps,
)
from manabot.backends.torch.two_stage_deck_builder import (
    CardRulesEncoder,
    TwoStageCardSetModel,
    TwoStageDeckBuilderConfig,
    create_external_e0_trainer,
    extract_card_rule_embeddings,
    load_two_stage_builder,
    save_two_stage_builder,
    search_time_refine_decks,
)
from manabot.belief.deck_belief import format_cards
from manabot.belief.deck_data import DeckExample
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
from manabot.eval.tla_trophy_deals import scoring_sources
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
from manabot.sim.matchup import DeckMatchup
from manabot.sim.registration import EvalPrecision
from manabot.training.deck_build_env import (
    PoolBuildInfo,
    catalog_card_features_21d,
    deck_diagnostics,
    deck_spec_from_human_build,
    deck_spec_to_deck,
    mutate_mana_and_curve,
    mutate_spell_swap,
    role_coherence_metrics,
    sample_two_color_core_deck,
    unseen_role_examples,
)
from manabot.training.loops.deckbuilder_sprint import (
    DeckbuilderSprintConfig,
    SprintArm,
    arm_decoder_mode,
    arm_uses_human_bc,
    arm_uses_jepa,
    build_two_stage_decks_for_pools,
    evaluate_heldout_bc_metrics,
    run_bc_kickstart,
    run_deckbuilder_sprint,
    score_decks_with_v_deck,
)
from manabot.training.loops.self_play import CLOCKS
import managym

CUBE_STAPLES_PATH = ROOT / ".lf/wave/coverage/targets/cube-staples.tsv"

# Strict set splits: 5 disjoint training sets (ZERO TLA, FDN, DFT, EOE, TDM, ECL, MSH).
TRAIN_SETS: tuple[Population, ...] = ("FIN", "SPM", "SOS", "HOB", "TMT")
EVAL_SETS: tuple[Population, ...] = ("TLA", "FDN", "DFT")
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

ARMS: tuple[SprintArm, ...] = (
    "plan-bc-exit",
    "mdlm-bc-exit",
    "plan-exit-jepa-zero-human",
)
SEEDS: tuple[int, ...] = (94001, 94002)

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

# Matched compute clock: 4.0 active GPU hours per run on shared Colab G4 (L4 fallback).
ACTIVE_HOURS = 4.0
ACTIVE_SECONDS = ACTIVE_HOURS * 3600.0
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

# Second independent external referee: TLA pure-RL champion (`post_plateau_exit` s91002).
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

EVAL_POOLS_PER_SET = 32
EVAL_DEAL_SEEDS: dict[Population, int] = {
    "TLA": 93100,
    "FDN": 93200,
    "DFT": 93300,
}

# Packing on one colab-g4-s8 (80 GiB VRAM, 100 GiB RAM, 16 vCPUs):
# 6 runs x (8 GiB VRAM, 10 GiB RAM, 2 vCPUs) = 48 GiB VRAM, 60 GiB RAM, 12 vCPUs.
# Also fits comfortably on fallback colab-l4-4x-s2 (2 slots/L4, 11 GiB VRAM/slot).
ARM_RESOURCES = Resources(vram_gb=8, ram_gb=10, vcpus=2)

# Mandatory $0 Pre-GPU BC Gate thresholds (FAIL CLOSED).
GATE_MAX_STAGE2_CE = 0.85
GATE_MIN_MANA_PIP_COSINE = 0.90
GATE_MIN_STOP_AT_40 = 1.00
GATE_MIN_ON_COLOR_BASIC_SHARE = 0.90
GATE_MIN_SPELL_COLORS = 1.90
GATE_MAX_SPELL_COLORS = 2.50
GATE_MIN_LANDS = 16.0
GATE_MAX_LANDS = 18.0


def _geo_fast_input() -> Input:
    return Input(
        name=GEO_FAST_INPUT_NAME,
        key=GEO_FAST_KEY,
        uri=GEO_FAST_URI,
        sha256=GEO_FAST_SHA256,
        size_bytes=GEO_FAST_SIZE_BYTES,
    )


class JobConfig(StrictModel):
    """Serializable Etude training job config for Stage 2.2."""

    arm: SprintArm
    smoke: bool = False
    device: Literal["cpu", "mps", "cuda"] = "cuda"
    active_seconds: float = Field(default=ACTIVE_SECONDS, gt=0.0)
    max_cycles: int = Field(default=10_000, ge=1)
    checkpoint_every_seconds: float = Field(default=3600.0, gt=0.0)
    pools_per_cycle: int = Field(default=4, ge=1)
    arena_streams: int = Field(default=128, ge=2)
    arena_threads: int = Field(default=2, ge=1)
    prescreen_mutations: int = Field(default=8, ge=1)
    builder_lr: float = Field(default=3e-4, gt=0.0)
    encoder_lr: float = Field(default=3e-5, gt=0.0)
    refine_builder_lr: float = Field(default=1e-4, gt=0.0)
    refine_encoder_lr: float = Field(default=1.5e-5, gt=0.0)
    jepa_weight: float = Field(default=0.50, ge=0.0)
    basic_loss_weight: float = Field(default=5.0, ge=5.0)
    plan_loss_weight: float = Field(default=2.0, gt=0.0)
    bc_steps: int = Field(default=3000, ge=0)
    bc_batch_size: int = Field(default=32, ge=2)

    def to_sprint_config(self) -> DeckbuilderSprintConfig:
        uses_bc = arm_uses_human_bc(self.arm)
        dec_mode = arm_decoder_mode(self.arm)
        use_jepa = arm_uses_jepa(self.arm)
        if self.smoke:
            builder_cfg = TwoStageDeckBuilderConfig(
                width=64,
                heads=4,
                set_depth=2,
                decoder_mode=dec_mode,
                wubrg_symmetry=False,
                jepa_enabled=use_jepa,
                jepa_target_dim=2 * SMOKE_MODEL.width,
                jepa_weight=self.jepa_weight,
                basic_loss_weight=self.basic_loss_weight,
                plan_loss_weight=self.plan_loss_weight,
                mdlm_steps=4,
            )
            return DeckbuilderSprintConfig(
                arm=self.arm,
                policy=SMOKE_MODEL,
                builder=builder_cfg,
                device=self.device,
                precision="float32",
                active_seconds=self.active_seconds,
                max_cycles=self.max_cycles,
                checkpoint_every_seconds=self.checkpoint_every_seconds,
                pools_per_cycle=self.pools_per_cycle,
                arena_streams=self.arena_streams,
                arena_threads=self.arena_threads,
                arena_max_steps=80,
                elite_capacity_per_set=8,
                prescreen_mutations=2,
                builder_lr=self.builder_lr,
                encoder_lr=self.encoder_lr,
                refine_builder_lr=self.refine_builder_lr,
                refine_encoder_lr=self.refine_encoder_lr,
                distill_steps_per_cycle=1,
                distill_batch_size=4,
                distill_prefixes=2,
                v_deck_steps_per_cycle=1,
                v_deck_batch_size=8,
                jepa_steps_per_cycle=1 if use_jepa else 0,
                jepa_batch_size=16,
                winner_replay_capacity=16,
                scored_replay_capacity=64,
                bc_steps=self.bc_steps if uses_bc else 0,
                bc_batch_size=4,
                bc_prefixes=2,
                bc_seed_elites_per_set=2,
            )
        builder_cfg = TwoStageDeckBuilderConfig(
            width=256,
            heads=4,
            set_depth=4,
            decoder_mode=dec_mode,
            wubrg_symmetry=False,
            jepa_enabled=use_jepa,
            jepa_target_dim=2 * MODEL.width,
            jepa_weight=self.jepa_weight,
            basic_loss_weight=self.basic_loss_weight,
            plan_loss_weight=self.plan_loss_weight,
            mdlm_steps=8,
        )
        return DeckbuilderSprintConfig(
            arm=self.arm,
            policy=MODEL,
            builder=builder_cfg,
            device=self.device,
            active_seconds=self.active_seconds,
            max_cycles=self.max_cycles,
            checkpoint_every_seconds=self.checkpoint_every_seconds,
            pools_per_cycle=self.pools_per_cycle,
            arena_streams=self.arena_streams,
            arena_threads=self.arena_threads,
            prescreen_mutations=self.prescreen_mutations,
            builder_lr=self.builder_lr,
            encoder_lr=self.encoder_lr,
            refine_builder_lr=self.refine_builder_lr,
            refine_encoder_lr=self.refine_encoder_lr,
            bc_steps=self.bc_steps if uses_bc else 0,
            bc_batch_size=self.bc_batch_size,
        )


def _synthetic_smoke_pools(
    population: Population, *, count: int = 6, seed: int = 0
) -> tuple[Pool, ...]:
    """Generate realistic 2-color-drafted legal Limited pools offline without fetching R2 corpora."""
    from manabot.training.deck_build_env import catalog_card_rules_facts

    rng = np.random.default_rng(seed)
    cards = format_cards(limited_format(population))
    by_name_facts, _ = catalog_card_rules_facts()
    basics = {"Plains", "Island", "Swamp", "Mountain", "Forest"}
    nonbasic_names = [
        name
        for name in cards.names
        if name not in basics
        and name in by_name_facts
        and not managym.unsupported_cards([name])
    ]
    if len(nonbasic_names) < 42:
        raise ValueError(f"{population}: fewer than 42 playable nonbasics for smoke")
    pools: list[Pool] = []
    for i in range(count):
        pair = frozenset(int(c) for c in rng.choice(5, size=2, replace=False))
        on_color = [
            n
            for n in nonbasic_names
            if not by_name_facts[n].is_land and by_name_facts[n].castable_in(pair)
        ]
        other = [n for n in nonbasic_names if n not in set(on_color)]
        n_on = min(30, len(on_color))
        n_off = 42 - n_on
        picks = (
            rng.choice(on_color, size=n_on, replace=False).tolist()
            + rng.choice(other, size=min(n_off, len(other)), replace=False).tolist()
        )
        pool_cards = {name: 1 for name in picks}
        info = PoolBuildInfo.from_pool(
            pool_cards, pool_id=f"{population.lower()}-smoke-{i}"
        )
        spec = sample_two_color_core_deck(info, rng, core_rank=0, allow_splash=False)
        built = deck_spec_to_deck(info, spec, verify=True)
        pools.append(
            Pool(
                id=info.pool_id,
                cards=pool_cards,
                human_build=dict(built.main),
                split="train",
            )
        )
    return tuple(pools)


def train(config: JobConfig) -> None:
    """Etude entry point for every Stage 2.2 training job."""
    sprint_cfg = config.to_sprint_config()
    with track(clocks=CLOCKS, config=config) as run:
        if config.smoke:
            train_pools: dict[Population, tuple[Pool, ...]] = {
                "FIN": _synthetic_smoke_pools("FIN", count=4, seed=run.seed),
                "SPM": _synthetic_smoke_pools("SPM", count=4, seed=run.seed + 1),
            }
            pretrained = None
        else:
            train_pools = {
                pop: playable_population_pools(pop, "train") for pop in TRAIN_SETS
            }
            pretrained = run.input(GEO_FAST_INPUT_NAME)
        run_deckbuilder_sprint(
            sprint_cfg, run, train_pools, pretrained_pilot=pretrained
        )


def _smoke_job_config(arm: SprintArm) -> JobConfig:
    return JobConfig(
        arm=arm,
        smoke=True,
        device="cpu",
        active_seconds=30.0,
        max_cycles=1,
        checkpoint_every_seconds=1.0,
        pools_per_cycle=1,
        arena_streams=4,
        arena_threads=1,
        prescreen_mutations=2,
        bc_steps=2 if arm_uses_human_bc(arm) else 0,
        bc_batch_size=4,
    )


def training_jobs() -> list[TrainingJob[JobConfig]]:
    """Declare 3 Colab-only matched-compute arms x 2 seeds within <= $12.00 hard cap."""
    is_smoke = (
        os.environ.get("MANABOT_STAGE2_2_STAGE", "train").strip().lower() == "smoke"
    )
    train_inputs = (
        ()
        if is_smoke
        else (*tuple(corpus_input(pop) for pop in TRAIN_SETS), _geo_fast_input())
    )
    # 3 arms x 2 seeds x $1.90 = $11.40 <= $12.00 hard ceiling (120 CU).
    jobs: list[TrainingJob[JobConfig]] = []
    for arm in ARMS:
        cfg = JobConfig(
            arm=arm,
            bc_steps=3000 if arm_uses_human_bc(arm) else 0,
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
                seeds=SEEDS,
                repo=str(ROOT),
                setup=machine_setup(" --extra artifacts"),
                inputs=train_inputs,
                extras=("artifacts",),
                resources=ARM_RESOURCES,
                max_hours=COLAB_LEASE_HOURS,
                max_usd=Decimal("1.90"),
                max_attempts=8,
            )
        )
    return jobs


# ---------------------------------------------------------------------------
# Mandatory $0 Pre-GPU BC Verification Gate (FAIL CLOSED)


def check_mlx_host_safety(*, allow_busy: bool = False) -> None:
    """Enforce local M4 Max safety: free RAM >= 1/8 total and zero concurrent eval processes."""
    vm = psutil.virtual_memory()
    min_free = vm.total / 8.0
    if vm.available < min_free:
        raise RuntimeError(
            f"Host RAM safety check failed: {vm.available / 1e9:.1f} GB available < "
            f"1/8 of {vm.total / 1e9:.1f} GB"
        )
    if allow_busy:
        return
    my_pid = os.getpid()
    proc = subprocess.run(
        [
            "pgrep",
            "-fl",
            r"python.*(etude(\.eval| eval)|stage2|in_loop|referees|run_value_lens)",
        ],
        capture_output=True,
        text=True,
        check=False,
    )
    others = []
    for line in proc.stdout.splitlines():
        parts = line.strip().split(maxsplit=1)
        if not parts:
            continue
        pid = int(parts[0])
        if pid == my_pid:
            continue
        cmd = parts[1] if len(parts) > 1 else ""
        if "etude launch" in cmd:
            continue
        if "python" in cmd.split()[0]:
            others.append(line.strip())
    if others:
        raise RuntimeError(
            f"Concurrent local neural eval/training detected: {others}. "
            "Wait for it to finish or pass --allow-busy after manual verification."
        )


def _check_gate_thresholds(metrics_by_set: Mapping[str, Mapping[str, float]]) -> list[str]:
    failures: list[str] = []
    for pop, m in metrics_by_set.items():
        if m["heldout/stage2_basic_ce"] >= GATE_MAX_STAGE2_CE:
            failures.append(
                f"{pop}: stage2_basic_ce={m['heldout/stage2_basic_ce']:.4f} >= {GATE_MAX_STAGE2_CE}"
            )
        if m["build/mana_pip_cosine"] <= GATE_MIN_MANA_PIP_COSINE:
            failures.append(
                f"{pop}: mana_pip_cosine={m['build/mana_pip_cosine']:.4f} <= {GATE_MIN_MANA_PIP_COSINE}"
            )
        if m["build/stop_at_40_rate"] < GATE_MIN_STOP_AT_40:
            failures.append(
                f"{pop}: stop@40={m['build/stop_at_40_rate']:.4f} < {GATE_MIN_STOP_AT_40}"
            )
        if m["build/on_color_basic_share"] < GATE_MIN_ON_COLOR_BASIC_SHARE:
            failures.append(
                f"{pop}: on_color_basic_share={m['build/on_color_basic_share']:.4f} < {GATE_MIN_ON_COLOR_BASIC_SHARE}"
            )
        if not (
            GATE_MIN_SPELL_COLORS
            <= m["build/mean_spell_colors"]
            <= GATE_MAX_SPELL_COLORS
        ):
            failures.append(
                f"{pop}: mean_spell_colors={m['build/mean_spell_colors']:.3f} outside "
                f"[{GATE_MIN_SPELL_COLORS}, {GATE_MAX_SPELL_COLORS}]"
            )
        if not (GATE_MIN_LANDS <= m["build/mean_land_count"] <= GATE_MAX_LANDS):
            failures.append(
                f"{pop}: mean_land_count={m['build/mean_land_count']:.3f} outside "
                f"[{GATE_MIN_LANDS}, {GATE_MAX_LANDS}]"
            )
    return failures


def run_pre_gpu_bc_gate(
    *,
    out_dir: Path,
    steps: int = 300,
    batch_size: int = 32,
    eval_pools: int = EVAL_POOLS_PER_SET,
    device: str = "mps",
    geo_fast_path: Path | None = None,
    seed: int = 94001,
    arms: Sequence[SprintArm] = ("plan-bc-exit", "mdlm-bc-exit"),
    freeze_encoder: bool = False,
) -> dict[str, Any]:
    """Mandatory `$0` Pre-GPU BC Verification Gate on real disjoint 5-set pools & held-out TLA/FDN/DFT."""
    out_dir.mkdir(parents=True, exist_ok=True)
    if device == "mps" and not torch.backends.mps.is_available():
        device = "cpu"
    dev = torch.device(device)

    pilot_path = geo_fast_path
    if pilot_path is None:
        pilot_path = fetch_etude_checkpoint(
            GEO_FAST_U2500.artifact,
            out_dir / "cache" / "geo_fast_u2500.safetensors",
        )
    pilot, _ = load_policy(pilot_path)
    pilot = pilot.to(dev).eval()

    # Load strictly disjoint 5-set training pools & 3 held-out eval sets.
    bc_dataset: list[tuple[PoolBuildInfo, Any]] = []
    for pop in TRAIN_SETS:
        for pool in playable_population_pools(pop, "train"):
            info = PoolBuildInfo.from_pool(pool)
            spec = deck_spec_from_human_build(info, pool.human_build)
            if spec is not None:
                bc_dataset.append((info, spec))

    heldout_pools: dict[Population, tuple[Pool, ...]] = {
        pop: playable_population_pools(pop, "held_out")[:eval_pools] for pop in EVAL_SETS
    }

    report_payload: dict[str, Any] = {
        "device": device,
        "steps": steps,
        "batch_size": batch_size,
        "freeze_encoder": freeze_encoder,
        "train_decks": len(bc_dataset),
        "eval_pools_per_set": eval_pools,
        "arms": {},
        "passed": True,
        "failures": [],
    }

    all_failures: list[str] = []
    for arm in arms:
        print(f"=== Pre-GPU BC Gate: {arm} ({steps} steps, device={device}, freeze_encoder={freeze_encoder}) ===", flush=True)
        seed_torch(seed)
        rng = np.random.default_rng(seed)
        encoder = CardRulesEncoder.copy_from_board(pilot, syntax_dim=64).to(dev)
        builder_cfg = TwoStageDeckBuilderConfig(
            width=256,
            heads=4,
            set_depth=4,
            syntax_dim=64,
            decoder_mode=arm_decoder_mode(arm),
            wubrg_symmetry=False,
            jepa_enabled=False,
            jepa_target_dim=2 * MODEL.width,
            basic_loss_weight=5.0,
            plan_loss_weight=2.0,
            mdlm_steps=8,
        )
        builder = TwoStageCardSetModel(builder_cfg, card_input_dim=encoder.width).to(dev)

        use_bf16 = device == "cuda"
        bc_stats, elapsed = run_bc_kickstart(
            builder,
            encoder,
            bc_dataset,
            steps=steps,
            batch_size=batch_size,
            prefixes_per_deck=4,
            builder_lr=1.5e-3,
            encoder_lr=5e-5,
            min_builder_lr=2e-4,
            min_encoder_lr=1e-5,
            max_grad_norm=1.0,
            device=device,
            use_bf16=use_bf16,
            rng=rng,
            log_every=50,
            freeze_encoder=freeze_encoder,
        )

        by_set: dict[str, dict[str, float]] = {}
        for pop in EVAL_SETS:
            by_set[pop] = evaluate_heldout_bc_metrics(
                builder, encoder, heldout_pools[pop], device=dev, seed=seed
            )

        arm_failures = _check_gate_thresholds(by_set)
        all_failures.extend(f"[{arm}] {msg}" for msg in arm_failures)

        ckpt_path = out_dir / f"{arm}-bc-gate.safetensors"
        save_two_stage_builder(
            ckpt_path,
            builder,
            card_encoder=encoder,
            policy_config=MODEL,
            extra_meta={"arm": arm, "gate_steps": str(steps)},
        )
        report_payload["arms"][arm] = {
            "elapsed_seconds": elapsed,
            "train_final": bc_stats,
            "heldout": by_set,
            "checkpoint": str(ckpt_path),
            "passed": len(arm_failures) == 0,
            "failures": arm_failures,
        }

    report_payload["passed"] = len(all_failures) == 0
    report_payload["failures"] = all_failures
    atomic_json(out_dir / "bc_gate_summary.json", report_payload)
    return report_payload


# ---------------------------------------------------------------------------
# Etude eval_jobs(state): Builder checkpoint vs. 7-win human build under geo-fast u2500


class BuilderEvalDeal(StrictModel):
    population: Population
    pool_index: int = Field(ge=0)
    seed: int
    arm: SprintArm
    builder_uri: str
    builder_sha256: str
    builder_size_bytes: int = Field(default=0, ge=0)
    greedy: bool = True
    precision: EvalPrecision = "bf16"


def _eval_environment(population: Population) -> Environment:
    sources = [*scoring_sources(), Path(__file__).resolve()]
    return Environment(
        name=f"stage2-2-builder-{population.lower()}-v1",
        files=source_bundle_sha256(sources),
        config={
            "population": population,
            "corpus_sha256": corpus_input(population).sha256,
            "card_digest": managym.world_identity()["card_digest"],
        },
    )


_EVAL_DECK_CACHE: dict[tuple[str, Population, bool], list[managym.Deck]] = {}


def _builder_pairing_spec(match: Match[BuilderEvalDeal]) -> PairingSpec:
    deal = BuilderEvalDeal.model_validate(match.config)
    cache_key = (deal.builder_sha256, deal.population, deal.greedy)
    built = _EVAL_DECK_CACHE.get(cache_key)
    pools = playable_population_pools(deal.population, "held_out")[:EVAL_POOLS_PER_SET]
    if built is None:
        ref = ArtifactRef(
            uri=deal.builder_uri,
            sha256=deal.builder_sha256,
            size_bytes=deal.builder_size_bytes,
        )
        local_path = fetch_etude_checkpoint(
            ref,
            Path(os.environ.get("ETUDE_OUTPUT_DIR", "/tmp"))
            / f"{deal.builder_sha256[:12]}.safetensors",
        )
        builder, encoder, _ = load_two_stage_builder(local_path, device="cpu")
        _, built = build_two_stage_decks_for_pools(
            builder, encoder, pools, device="cpu", greedy=deal.greedy, seed=deal.seed
        )
        _EVAL_DECK_CACHE[cache_key] = built
    pool = pools[deal.pool_index]
    return PairingSpec(
        matchup=DeckMatchup(
            population_sha256=corpus_input(deal.population).sha256,
            entries=(f"{pool.id}:built", f"{pool.id}:human"),
            lists=(built[deal.pool_index], pool_human_deck(pool)),
            decklists="closed",
        ),
        deal=deal.seed,
        matchup_mode="cross",
        game_seconds=120,
        arena=f"stage2-2-{deal.population.lower()}",
        precision=deal.precision,
        leg_indices=(0, 3),
    )


def play_builder_batch(
    matches: Sequence[Match[BuilderEvalDeal]], emit: Emit[BuilderEvalDeal]
) -> None:
    play_deals(matches, emit, _builder_pairing_spec)


def _latest_builders(
    state: ExperimentState,
) -> list[tuple[SprintArm, int, CheckpointRecord]]:
    latest: dict[tuple[SprintArm, int], CheckpointRecord] = {}
    for run in state.runs:
        if run.launch not in ARMS:
            continue
        arm: SprintArm = run.launch  # type: ignore[assignment]
        ckpts = [c for c in run.checkpoints if c.role == "builder"]
        if not ckpts:
            continue
        best = max(ckpts, key=lambda c: float(c.at.get("updates", 0.0)))
        prev = latest.get((arm, run.seed))
        if prev is None or float(best.at.get("updates", 0.0)) >= float(
            prev.at.get("updates", 0.0)
        ):
            latest[(arm, run.seed)] = best
    return [(arm, seed, ckpt) for (arm, seed), ckpt in sorted(latest.items())]


def eval_jobs(state: ExperimentState) -> list[EvalJob]:
    """Schedule `$0` local M4 Max MLX evals of latest builder checkpoints vs 7-win human builds."""
    endpoints = _latest_builders(state)
    if not endpoints:
        return []
    geo_player = CheckpointPlayer(name="geo-fast-u2500", checkpoint=GEO_FAST_U2500)
    jobs: list[EvalJob] = []
    for pop in EVAL_SETS:
        env = _eval_environment(pop)
        seed_base = EVAL_DEAL_SEEDS[pop]
        for arm, seed, ckpt in endpoints:
            update = int(ckpt.at.get("updates", 0.0))
            name = f"stage2-2-v1-{pop.lower()}-{arm}-s{seed}-u{update}"
            jobs.append(
                EvalJob(
                    play_batch=play_builder_batch,
                    checkpoints=(),
                    tournament=Benchmark(
                        name=name,
                        environment=env,
                        seatings=tuple(
                            Seating(
                                name=f"{name}-pool-{i + 1}",
                                players=(geo_player, geo_player),
                                config=BuilderEvalDeal(
                                    population=pop,
                                    pool_index=i,
                                    seed=seed_base + i,
                                    arm=arm,
                                    builder_uri=ckpt.artifact.uri,
                                    builder_sha256=ckpt.artifact.sha256,
                                    builder_size_bytes=ckpt.artifact.size_bytes,
                                    greedy=True,
                                    precision="bf16",
                                ),
                                games=1,
                                tags=(f"builder-{pop.lower()}-vs-human",),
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
# Independent Referee Evaluation Suite (Local M4 Max MLX, $0)


@dataclass(frozen=True)
class BuilderArtifact:
    label: str
    arm: str
    seed: int
    builder_path: Path


def _checkpoint_player_for_path(
    path: Path, *, name: str, job: str, seed: int
) -> CheckpointPlayer:
    resolved = path.resolve()
    ref = CheckpointRef(
        experiment="stage2_2_deckbuilder",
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


def _rank_corr_spearman(x: np.ndarray, y: np.ndarray) -> float:
    if len(x) < 3 or np.std(x) < 1e-8 or np.std(y) < 1e-8:
        return 0.0
    rx = np.argsort(np.argsort(x)).astype(np.float64)
    ry = np.argsort(np.argsort(y)).astype(np.float64)
    return float(np.corrcoef(rx, ry)[0, 1])


def _play_paired_deck_wave(
    pilot_player: CheckpointPlayer,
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
    """Play replay-verified `(pilot, hero_deck)` vs `(pilot, villain_deck)` on identical pools."""
    matches: list[Match[dict[str, Any]]] = []
    specs: dict[str, PairingSpec] = {}
    for idx, (pool_id, h_deck, v_deck) in enumerate(
        zip(pool_ids, hero_decks, villain_decks, strict=True)
    ):
        for rep in range(deal_repeats):
            deal_seed = seed_base + idx + rep * 10_000
            m = Match(
                players=(pilot_player, pilot_player),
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
    artifacts: Sequence[BuilderArtifact],
    *,
    out_dir: Path,
    pools_per_set: int = EVAL_POOLS_PER_SET,
    device: str = "mlx",
    precision: EvalPrecision = "bf16",
    geo_fast_path: Path | None = None,
    tla_pure_rl_path: Path | None = None,
    smoke: bool = False,
) -> dict[str, Any]:
    """Run dual independent referees (vs human, greedy/T=1.0/search), cross-arm H2H, and V_deck corr."""
    out_dir.mkdir(parents=True, exist_ok=True)
    os.environ["MANABOT_EVAL_DEVICE"] = device
    os.environ["ETUDE_EVAL_WORKERS"] = "1"

    eval_sets: tuple[Population, ...] = ("TLA", "FDN") if smoke else EVAL_SETS
    pools_by_set: dict[Population, tuple[Pool, ...]] = {}
    infos_by_set: dict[Population, list[PoolBuildInfo]] = {}
    sha_by_set: dict[Population, str] = {}
    for pop in eval_sets:
        if smoke:
            pools_by_set[pop] = _synthetic_smoke_pools(
                pop, count=pools_per_set, seed=94900
            )
            sha_by_set[pop] = f"{0:064x}"
        else:
            pools_by_set[pop] = playable_population_pools(pop, "held_out")[
                :pools_per_set
            ]
            sha_by_set[pop] = corpus_input(pop).sha256
        infos_by_set[pop] = [PoolBuildInfo.from_pool(p) for p in pools_by_set[pop]]

    torch_dev = (
        "cpu"
        if device == "cpu"
        else ("mps" if torch.backends.mps.is_available() else "cpu")
    )

    referees: list[tuple[str, CheckpointPlayer]] = []
    if geo_fast_path is not None and geo_fast_path.is_file():
        referees.append(
            (
                "geo-fast-u2500",
                _checkpoint_player_for_path(
                    geo_fast_path, name="geo-fast-u2500", job="geo-fast", seed=40902
                ),
            )
        )
    if tla_pure_rl_path is not None and tla_pure_rl_path.is_file():
        referees.append(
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
    if not referees:
        raise ValueError(
            "evaluate_referees_local requires at least one referee pilot path"
        )

    deal_repeats = 1 if smoke else 2
    search_rounds = 1 if smoke else 3
    search_neighbors = 4 if smoke else 16

    built_greedy: dict[str, dict[Population, list[managym.Deck]]] = {}
    built_t1: dict[str, dict[Population, list[managym.Deck]]] = {}
    built_search: dict[str, dict[Population, list[managym.Deck]]] = {}
    diagnostics: dict[str, dict[str, dict[Population, dict[str, float]]]] = {}
    loaded_models: dict[str, tuple[TwoStageCardSetModel, CardRulesEncoder]] = {}

    for item in artifacts:
        builder, encoder, _ = load_two_stage_builder(
            item.builder_path, device=torch_dev
        )
        loaded_models[item.label] = (builder, encoder)
        built_greedy[item.label] = {}
        built_t1[item.label] = {}
        built_search[item.label] = {}
        diagnostics[item.label] = {"greedy": {}, "t1": {}, "search": {}}
        for pop in eval_sets:
            infos = infos_by_set[pop]
            g_specs, g_decks = build_two_stage_decks_for_pools(
                builder, encoder, infos, device=torch_dev, greedy=True, seed=item.seed
            )
            _, t1_decks = build_two_stage_decks_for_pools(
                builder,
                encoder,
                infos,
                device=torch_dev,
                greedy=False,
                temperature=1.0,
                seed=item.seed + 1000,
            )
            _, s_decks = search_time_refine_decks(
                builder,
                encoder,
                infos,
                g_specs,
                rounds=search_rounds,
                neighbors_per_round=search_neighbors,
                seed=item.seed + 2000,
            )
            built_greedy[item.label][pop] = g_decks
            built_t1[item.label][pop] = t1_decks
            built_search[item.label][pop] = s_decks
            diagnostics[item.label]["greedy"][pop] = deck_diagnostics(g_decks)
            diagnostics[item.label]["t1"][pop] = deck_diagnostics(t1_decks)
            diagnostics[item.label]["search"][pop] = deck_diagnostics(s_decks)

    vs_human: dict[str, Any] = {}
    for item in artifacts:
        vs_human[item.label] = {}
        for mode_name, deck_table in (
            ("greedy", built_greedy[item.label]),
            ("t1", built_t1[item.label]),
            ("search", built_search[item.label]),
        ):
            vs_human[item.label][mode_name] = {}
            for rname, ref_player in referees:
                vs_human[item.label][mode_name][rname] = {}
                for pop in eval_sets:
                    pools = pools_by_set[pop]
                    pool_ids = [p.id for p in pools]
                    human_decks = [pool_human_deck(p) for p in pools]
                    seed_base = EVAL_DEAL_SEEDS[pop]
                    per_pool = _play_paired_deck_wave(
                        ref_player,
                        deck_table[pop],
                        human_decks,
                        pool_ids,
                        population_sha256=sha_by_set[pop],
                        seed_base=seed_base,
                        precision=precision,
                        arena=f"stage2-2-human-{mode_name}-{rname}-{pop.lower()}",
                        deal_repeats=deal_repeats,
                    )
                    mean, lo, hi = _paired_bootstrap_ci(per_pool, seed=seed_base)
                    vs_human[item.label][mode_name][rname][pop] = {
                        "mean": mean,
                        "ci95": [lo, hi],
                        "pools": len(per_pool),
                        "per_pool": per_pool,
                    }

    primary_ref_name, primary_ref = referees[0]
    cross_arm: dict[str, Any] = {}
    by_seed_arm: dict[int, dict[str, BuilderArtifact]] = {}
    for item in artifacts:
        if item.arm in ARMS and not item.label.endswith("-bc-kickstart"):
            by_seed_arm.setdefault(item.seed, {})[item.arm] = item

    pair_order: tuple[tuple[SprintArm, SprintArm], ...] = (
        ("mdlm-bc-exit", "plan-bc-exit"),
        ("plan-exit-jepa-zero-human", "plan-bc-exit"),
        ("plan-exit-jepa-zero-human", "mdlm-bc-exit"),
    )
    for seed, table in sorted(by_seed_arm.items()):
        for arm_a, arm_b in pair_order:
            if arm_a not in table or arm_b not in table:
                continue
            la, lb = table[arm_a].label, table[arm_b].label
            pair_key = f"{la}__vs__{lb}"
            cross_arm[pair_key] = {}
            for pop in eval_sets:
                pools = pools_by_set[pop]
                pool_ids = [p.id for p in pools]
                seed_base = EVAL_DEAL_SEEDS[pop] + 500
                per_pool = _play_paired_deck_wave(
                    primary_ref,
                    built_greedy[la][pop],
                    built_greedy[lb][pop],
                    pool_ids,
                    population_sha256=sha_by_set[pop],
                    seed_base=seed_base,
                    precision=precision,
                    arena=f"stage2-2-h2h-{pop.lower()}",
                    deal_repeats=deal_repeats,
                )
                m, lo, hi = _paired_bootstrap_ci(per_pool, seed=seed_base)
                cross_arm[pair_key][pop] = {
                    "mean": m,
                    "ci95": [lo, hi],
                    "pools": len(per_pool),
                }

    search_vs_policy: dict[str, Any] = {}
    for item in artifacts:
        search_vs_policy[item.label] = {}
        for pop in eval_sets:
            pools = pools_by_set[pop]
            pool_ids = [p.id for p in pools]
            seed_base = EVAL_DEAL_SEEDS[pop] + 700
            per_pool = _play_paired_deck_wave(
                primary_ref,
                built_search[item.label][pop],
                built_greedy[item.label][pop],
                pool_ids,
                population_sha256=sha_by_set[pop],
                seed_base=seed_base,
                precision=precision,
                arena=f"stage2-2-search-vs-pol-{pop.lower()}",
                deal_repeats=deal_repeats,
            )
            m, lo, hi = _paired_bootstrap_ci(per_pool, seed=seed_base)
            search_vs_policy[item.label][pop] = {
                "mean": m,
                "ci95": [lo, hi],
                "pools": len(per_pool),
            }

    v_deck_corr: dict[str, dict[Population, dict[str, float]]] = {
        item.label: {} for item in artifacts
    }
    probe_rng = np.random.default_rng(94777)
    for pop in eval_sets:
        pools = pools_by_set[pop]
        infos = infos_by_set[pop]
        probe_pairs: list[tuple[PoolBuildInfo, Any]] = []
        probe_decks: list[managym.Deck] = []
        probe_humans: list[managym.Deck] = []
        probe_ids: list[str] = []
        for pool, info in zip(pools, infos, strict=True):
            h_deck = pool_human_deck(pool)
            h_spec = deck_spec_from_human_build(info, pool.human_build)
            cand_specs = [
                sample_two_color_core_deck(info, probe_rng, core_rank=0, allow_splash=False)
            ]
            cand_specs.append(
                mutate_mana_and_curve(
                    info, cand_specs[0], probe_rng, reallocate_basics=True
                )
            )
            if h_spec is not None:
                cand_specs.append(h_spec)
            else:
                cand_specs.append(
                    mutate_spell_swap(
                        info, cand_specs[0], probe_rng, prefer_on_color=True, reallocate_basics=True
                    )
                )
            for k_i, sp in enumerate(cand_specs):
                probe_pairs.append((info, sp))
                probe_decks.append(deck_spec_to_deck(info, sp, verify=True))
                probe_humans.append(h_deck)
                probe_ids.append(f"{pool.id}:probe-{k_i}")
        realized = np.asarray(
            _play_paired_deck_wave(
                primary_ref,
                probe_decks,
                probe_humans,
                probe_ids,
                population_sha256=sha_by_set[pop],
                seed_base=EVAL_DEAL_SEEDS[pop] + 900,
                precision=precision,
                arena=f"stage2-2-vcorr-{pop.lower()}",
                deal_repeats=1,
            ),
            dtype=np.float64,
        )
        for item in artifacts:
            builder, encoder = loaded_models[item.label]
            preds = score_decks_with_v_deck(builder, encoder, probe_pairs).astype(
                np.float64
            )
            pearson = (
                float(np.corrcoef(preds, realized)[0, 1])
                if len(preds) >= 3 and np.std(preds) > 1e-8 and np.std(realized) > 1e-8
                else 0.0
            )
            spearman = _rank_corr_spearman(preds, realized)
            v_deck_corr[item.label][pop] = {
                "pearson": pearson,
                "spearman": spearman,
                "decks": len(preds),
            }

    payload = {
        "device": device,
        "precision": precision,
        "pools_per_set": pools_per_set,
        "primary_referee": primary_ref_name,
        "diagnostics": diagnostics,
        "vs_human": vs_human,
        "cross_arm_h2h": cross_arm,
        "search_vs_policy": search_vs_policy,
        "v_deck_heldout_corr": v_deck_corr,
    }
    atomic_json(out_dir / "referees_summary.json", payload)
    return payload


def run_representation_check(
    encoders: Mapping[str, CardRulesEncoder],
    *,
    out_dir: Path,
    device: str = "cpu",
    geo_fast_path: Path | None = None,
    e0_steps: int = 1500,
    e0_perms: int = 4,
    smoke: bool = False,
) -> dict[str, Any]:
    """Strictly zero-shot unseen DFT E0 deck belief + unseen Standard/Cube role Macro-F1."""
    out_dir.mkdir(parents=True, exist_ok=True)
    results: dict[str, Any] = {
        "unseen_dft_e0": {},
        "unseen_role_clustering": {},
    }

    all_encoders: dict[str, CardRulesEncoder | Any] = dict(encoders)
    if geo_fast_path is not None and geo_fast_path.is_file():
        frozen_pilot, _ = load_policy(geo_fast_path)
        frozen_pilot = frozen_pilot.to(torch.device(device)).eval()
        all_encoders["frozen-rl-scene"] = frozen_pilot

    role_examples = unseen_role_examples(
        UNSEEN_ROLE_SETS, ROLE_EXCLUDED_SETS, cube_path=CUBE_STAPLES_PATH
    )
    role_defs = [cid for cid, _, _ in role_examples]
    role_labels = [role for _, _, role in role_examples]
    for name, enc in all_encoders.items():
        embs = extract_card_rule_embeddings(enc, role_defs)
        results["unseen_role_clustering"][name] = role_coherence_metrics(
            embs, role_labels
        )
    if role_defs:
        feats21 = catalog_card_features_21d()[np.asarray(role_defs, dtype=np.int64)]
        results["unseen_role_clustering"]["yardstick-21d"] = role_coherence_metrics(
            feats21, role_labels
        )

    source_sets = ("fdn", "tla") if smoke else e0.SETS
    populations = e0.smoke_populations() if smoke else e0.corpus_populations(None)
    dft_fmt = managym.format.Limited.of_boosters(["dft"])
    dft_cards = format_cards(dft_fmt)
    if smoke:
        dft_pools = _synthetic_smoke_pools("DFT", count=6, seed=94888)
    else:
        dft_pools = playable_population_pools("DFT", "held_out")
    dft_held = tuple(
        DeckExample(pool_id=p.id, main=dict(p.human_build)) for p in dft_pools
    )

    union_sets = [*source_sets, "dft"]
    union_fmt = managym.format.Limited.of_boosters(union_sets)
    union_cards = format_cards(union_fmt)
    members = [
        member_format(s, managym.format.Limited.of_boosters([s])) for s in union_sets
    ]
    dft_member_idx = len(source_sets)
    e0_archetype = ArchetypeSettings(color=True, bridge="color")
    fit_by_src = {
        s: (populations[s].train[:16] if smoke else populations[s].train)
        for s in source_sets
    }
    n_decks = sum(len(v) for v in fit_by_src.values())
    e0_cfg = DeckBeliefTraining(
        max_games_buffer=max(n_decks, 1),
        batch_size=16 if smoke else 128,
        sem_dim=16 if smoke else 64,
        card_dim=16 if smoke else 128,
        hidden_dim=32 if smoke else 512,
        context_dim=8 if smoke else 64,
        trajectory_fraction=0.0,
    )
    dft_rows = e0.reveal_rows(dft_held, dft_cards)
    remaining = np.stack([row.remaining for row in dft_rows.values()])
    basic = np.stack([row.basic_draws for row in dft_rows.values()])
    nonbasic = remaining - basic

    def _eval_dft_table(ext_table: np.ndarray) -> dict[str, float]:
        trainer = create_external_e0_trainer(
            union_fmt,
            ext_table,
            config=e0_cfg,
            members=members,
            archetypes=e0_archetype,
            device=device,
            seed=0,
        )
        for member_idx, s in enumerate(source_sets):
            examples = fit_by_src[s]
            if not examples:
                continue
            counts = np.stack(
                [union_cards.counts(row.main) for row in examples], dtype=np.int32
            )
            trainer.model.record_decks(counts, member=member_idx)
            for row, deck_vec in zip(examples, counts, strict=True):
                trainer.buffer.append(
                    GameTrajectory(row.pool_id, (deck_vec, deck_vec), (), member_idx)
                )
        train_steps(
            trainer,
            steps=10 if smoke else e0_steps,
            balance_weight=BALANCE_WEIGHT,
            stats_weight=STATS_WEIGHT,
        )
        scores = e0.score_model(
            trainer.model,
            dft_rows,
            dft_cards,
            perms=2 if smoke else e0_perms,
            member_index=dft_member_idx,
        )
        return {
            "mean_iwae": float(scores.iwae_nll.sum() / max(int(remaining.sum()), 1)),
            "basic_iwae": float(
                scores.iwae_draws.basic.sum() / max(int(basic.sum()), 1)
            ),
            "nonbasic_iwae": float(
                scores.iwae_draws.nonbasic.sum() / max(int(nonbasic.sum()), 1)
            ),
            "pools": float(len(dft_held)),
        }

    union_defs = [int(c) for c in union_cards.columns]
    for name, enc in all_encoders.items():
        ext_table = extract_card_rule_embeddings(enc, union_defs)
        results["unseen_dft_e0"][name] = _eval_dft_table(ext_table)

    feats21_union = catalog_card_features_21d()[np.asarray(union_defs, dtype=np.int64)]
    results["unseen_dft_e0"]["yardstick-21d"] = _eval_dft_table(feats21_union)

    atomic_json(out_dir / "representation_check.json", results)
    return results


# ---------------------------------------------------------------------------
# Etude Report declaration


def report() -> Report:
    return Report(
        title="Stage 2.2 Deckbuilder Sprint: Fixed Stage 2 Basics + Color-Plan + MDLM vs. Zero-Human ExIt+JEPA",
        summary=(
            "Exploratory $0 gate: a CatalogTokens syntax branch feeding a selected-only "
            "Stage 2 basic allocator and 26-way color-plan head breaks Stage 2.1's ln(5) "
            "basic-land saddle in 400 BC steps (stage2_basic_ce 0.80-0.83, pip cosine "
            ">= 0.96, ~17 lands, 2.2-2.4 spell colors on TLA/FDN/unseen DFT). The six "
            "matched Colab runs comparing plan-bc-exit, mdlm-bc-exit, and zero-human "
            "plan-exit-jepa-zero-human have no games yet (Colab HTTP 503; $0 spent)."
        ),
        tier="experiment",
        verdict="inconclusive",
        baseline="plan-bc-exit",
        clock="training_seconds",
        score=Score(table="plays", value="score", reference=0.5, range=(0, 1)),
        tags=(
            "stage-2-2",
            "deckbuilding",
            "two-stage",
            "color-plan",
            "mdlm",
            "jepa",
            "exit",
            "catalog-tokens",
            "tla",
            "fdn",
            "dft",
        ),
        revisit=(
            "All 6 Colab runs and $0 local M4 Max dual-referee evals complete -> fill "
            "results, update verdict, and record ledger rows",
            "PR #1267 (4aa838) lands MSH -> include MSH in held-out Limited "
            "deckbuilder evaluations",
        ),
        lead=Series(
            title="Stage 2 basic-land allocation cross-entropy",
            keys=("distill/stage2_basic_ce",),
            caption=(
                "Tracks Stage 2 basic-land cross-entropy across all three arms; "
                "clearing < 0.85 breaks Stage 2.1's ln(5) = 1.609 uniform saddle point."
            ),
        ),
        body=markdown_file("reports/stage2_2_deckbuilder.md"),
        evals=(
            *(
                Curve(
                    title=f"Built Decks vs. 7-Win Human ({pop}, geo-fast u2500)",
                    matches=Matches(tag=f"builder-{pop.lower()}-vs-human"),
                )
                for pop in EVAL_SETS
            ),
        ),
        ml=(
            Series(
                title="In-Pool Search vs. Policy Win Rate",
                keys=(
                    "build/winner_win_rate",
                    "build/policy_win_rate",
                    "build/search_lift",
                ),
            ),
            Series(
                title="Color-Plan & Stage 2 Allocation Losses",
                keys=(
                    "distill/stage2_basic_ce",
                    "distill/plan_ce",
                    "distill/plan_acc",
                ),
            ),
            Series(
                title="Built Deck Quality Diagnostics",
                keys=(
                    "build/mean_land_count",
                    "build/mean_spell_colors",
                    "build/mana_pip_cosine",
                    "build/on_color_basic_share",
                    "build/stop_at_40_rate",
                ),
            ),
            Series(
                title="V_deck Accuracy & Correlation",
                keys=("build/v_deck_corr", "v_deck/pair_acc", "v_deck/mse"),
            ),
            Series(
                title="Deck-to-Board JEPA (Arm 3: T4/T6/T8)",
                keys=("jepa/loss", "jepa/cos_sim"),
            ),
            Series(
                title="Stage 1 Distillation Losses",
                keys=("distill/stage1_ce", "distill/stop_bce"),
            ),
        ),
        perf=(
            Series(
                title="Cycle Timing",
                keys=("time/search_arena", "time/learn", "time/cycle_total"),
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
# CLI: Mandatory Pre-GPU BC Gate, Offline CPU Smoke, and Local Referees


def run_smoke(out_root: Path) -> dict[str, Any]:
    """Run all 3 arms via `etude train` + Referees + Cross-Arm H2H + Check 3 offline on CPU."""
    out_root.mkdir(parents=True, exist_ok=True)
    track_dir = out_root / "track"
    home_dir = out_root / "etude-home"
    track_dir.mkdir(parents=True, exist_ok=True)
    home_dir.mkdir(parents=True, exist_ok=True)

    env = {
        **os.environ,
        "ETUDE_TRACK_DIR": str(track_dir),
        "ETUDE_HOME": str(home_dir),
        "MANABOT_STAGE2_2_STAGE": "smoke",
        "OMP_NUM_THREADS": "1",
        "MKL_NUM_THREADS": "1",
        "PYTHONDONTWRITEBYTECODE": "1",
    }

    from manabot.backends.torch.checkpoint import save_policy
    from manabot.backends.torch.policy import Policy
    from manabot.env.decision_settings import DecisionSettings
    from manabot.policy.rows import PolicySpace

    space = PolicySpace(DecisionSettings(max_actions=64, action_overflow="first-legal"))
    smoke_pilot = Policy.from_config(SMOKE_MODEL, space=space)
    smoke_pilot_path = out_root / "smoke-pilot.safetensors"
    save_policy(smoke_pilot, space, smoke_pilot_path, player_configs=None)

    artifacts: list[BuilderArtifact] = []
    encoders: dict[str, CardRulesEncoder] = {}
    for arm in ARMS:
        cfg = _smoke_job_config(arm)
        subprocess.run(
            [
                sys.executable,
                "-m",
                "etude",
                "train",
                str(ROOT / "experiments/stage2_2_deckbuilder.py"),
                "--job",
                arm,
                "--seed",
                "94001",
                "--config",
                cfg.model_dump_json(),
            ],
            env=env,
            check=True,
        )
        run_out = track_dir / "stage2_2_deckbuilder" / f"{arm}@94001" / "out"
        builder_file = run_out / "builders" / "latest-builder.safetensors"
        if not builder_file.is_file():
            raise RuntimeError(f"smoke run for {arm} did not produce {builder_file}")
        artifacts.append(
            BuilderArtifact(
                label=f"{arm}@94001", arm=arm, seed=94001, builder_path=builder_file
            )
        )
        if arm_uses_human_bc(arm):
            bc_file = run_out / "builders" / "bc-kickstart-builder.safetensors"
            if not bc_file.is_file():
                raise RuntimeError(
                    f"smoke {arm} did not produce bc-kickstart-builder"
                )
            artifacts.append(
                BuilderArtifact(
                    label=f"{arm}@94001-bc-kickstart",
                    arm=arm,
                    seed=94001,
                    builder_path=bc_file,
                )
            )
        _, enc, _ = load_two_stage_builder(builder_file, device="cpu")
        encoders[f"{arm}@94001"] = enc

    ref_summary = evaluate_referees_local(
        artifacts,
        out_dir=out_root / "referees",
        pools_per_set=2,
        device="cpu",
        precision="float32",
        geo_fast_path=smoke_pilot_path,
        smoke=True,
    )
    rep_summary = run_representation_check(
        encoders,
        out_dir=out_root / "rep_check",
        device="cpu",
        geo_fast_path=smoke_pilot_path,
        smoke=True,
    )
    subprocess.run(
        [
            sys.executable,
            "-m",
            "etude",
            "smoke",
            str(ROOT / "experiments/stage2_2_deckbuilder.py"),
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

    p_gate = sub.add_parser(
        "bc-gate",
        help="Run mandatory $0 Pre-GPU BC Verification Gate (FAIL CLOSED)",
    )
    p_gate.add_argument(
        "--out", type=Path, default=ROOT / ".runs/stage2_2_bc_gate"
    )
    p_gate.add_argument("--steps", type=int, default=300)
    p_gate.add_argument("--batch-size", type=int, default=24)
    p_gate.add_argument("--eval-pools", type=int, default=EVAL_POOLS_PER_SET)
    p_gate.add_argument("--device", type=str, default="mps")
    p_gate.add_argument("--geo-fast", type=Path, default=None)
    p_gate.add_argument("--seed", type=int, default=94001)
    p_gate.add_argument("--freeze-encoder", action="store_true")
    p_gate.add_argument("--allow-busy", action="store_true")

    p_smoke = sub.add_parser(
        "smoke", help="Run full offline CPU smoke across all 3 arms + referees + report"
    )
    p_smoke.add_argument("--out", type=Path, default=None)

    p_ref = sub.add_parser(
        "referees",
        help="Run dual independent referees, cross-arm H2H, search/remask vs policy, V_deck corr ($0)",
    )
    p_ref.add_argument("--runs-root", type=Path, required=True)
    p_ref.add_argument("--out", type=Path, required=True)
    p_ref.add_argument("--pools", type=int, default=EVAL_POOLS_PER_SET)
    p_ref.add_argument("--device", type=str, default="mlx")
    p_ref.add_argument("--precision", type=str, default="bf16")
    p_ref.add_argument("--geo-fast", type=Path, default=None)
    p_ref.add_argument("--tla-pure-rl", type=Path, default=None)
    p_ref.add_argument("--allow-busy", action="store_true")

    p_rep = sub.add_parser(
        "rep-check",
        help="Run strictly zero-shot unseen DFT E0 + unseen role clustering locally ($0)",
    )
    p_rep.add_argument("--runs-root", type=Path, required=True)
    p_rep.add_argument("--out", type=Path, required=True)
    p_rep.add_argument("--device", type=str, default="cpu")
    p_rep.add_argument("--geo-fast", type=Path, default=None)

    args = parser.parse_args(argv)
    if args.command == "bc-gate":
        check_mlx_host_safety(allow_busy=args.allow_busy)
        summary = run_pre_gpu_bc_gate(
            out_dir=args.out,
            steps=args.steps,
            batch_size=args.batch_size,
            eval_pools=args.eval_pools,
            device=args.device,
            geo_fast_path=args.geo_fast,
            seed=args.seed,
            freeze_encoder=args.freeze_encoder,
        )
        print(json.dumps(summary, indent=2))
        if not summary["passed"]:
            print(
                f"PRE-GPU BC GATE FAILED ({len(summary['failures'])} violations):",
                file=sys.stderr,
            )
            for msg in summary["failures"]:
                print(f"  - {msg}", file=sys.stderr)
            return 1
        return 0

    if args.command == "smoke":
        if args.out is not None:
            summary = run_smoke(args.out)
        else:
            with TemporaryDirectory(prefix="stage2-2-smoke-") as tmp:
                summary = run_smoke(Path(tmp))
        print(
            json.dumps(
                {
                    "ok": True,
                    "arms": list(summary["referees"]["diagnostics"]),
                    "unseen_dft_e0": list(summary["representation"]["unseen_dft_e0"]),
                },
                indent=2,
            )
        )
        return 0

    def _discover_artifacts(runs_root: Path) -> list[BuilderArtifact]:
        found: list[BuilderArtifact] = []
        for arm in ARMS:
            for seed in SEEDS:
                run_dir = runs_root / f"{arm}@{seed}" / "out" / "builders"
                latest = run_dir / "latest-builder.safetensors"
                if latest.is_file():
                    found.append(BuilderArtifact(f"{arm}@{seed}", arm, seed, latest))
                bc = run_dir / "bc-kickstart-builder.safetensors"
                if arm_uses_human_bc(arm) and bc.is_file():
                    found.append(
                        BuilderArtifact(f"{arm}@{seed}-bc-kickstart", arm, seed, bc)
                    )
        return found

    if args.command == "referees":
        check_mlx_host_safety(allow_busy=args.allow_busy)
        artifacts = _discover_artifacts(args.runs_root)
        if not artifacts:
            raise SystemExit(
                f"No completed Stage 2.2 artifacts found under {args.runs_root}"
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
        print(json.dumps(summary["diagnostics"], indent=2))
        return 0

    if args.command == "rep-check":
        artifacts = _discover_artifacts(args.runs_root)
        encoders: dict[str, CardRulesEncoder] = {}
        for item in artifacts:
            if item.label.endswith("-bc-kickstart"):
                continue
            _, enc, _ = load_two_stage_builder(item.builder_path, device=args.device)
            encoders[item.label] = enc
        geo_path = args.geo_fast
        if geo_path is None:
            geo_path = fetch_etude_checkpoint(
                GEO_FAST_U2500.artifact,
                args.out / "cache" / "geo_fast_u2500.safetensors",
            )
        summary = run_representation_check(
            encoders, out_dir=args.out, device=args.device, geo_fast_path=geo_path
        )
        print(json.dumps(summary, indent=2))
        return 0

    return 1


if __name__ == "__main__":
    raise SystemExit(main())
