"""Card-JEPA Stage 1: Deck-JEPA + Play-Dynamics JEPA vs frozen RL Scene & deck_stats.

Four-way card representation bake-off over native `CatalogTokens` (zero card-ID
embeddings at inference so unseen cards work day 0):
1. `deck_stats + colored_sources`: Track 6 13D `deck_stats.summarize` + explicit
   WUBRGC mana sources and fixing flags.
2. `frozen-rl-scene`: Frozen `BoardEncoder.encode_card_rules` from the 9-set
   Scene champion (`big_scene_9set_jace_r2/jace-geometric-fast@40902` u2500-ema,
   `sha256=d108602d...`).
3. `deck-jepa`: Masked-deck JEPA over `CatalogTokens` with slot-prompted EMA
   target prediction and VICReg anti-collapse regularization.
4. `deck+dynamics-jepa`: Adds Play-Dynamics JEPA from logged sealed heuristic
   games (zero human decklists) predicting post-resolution/EOT board latents.

Three cross-context evaluation probes:
1. E0 Cross-Set Deck Belief (`TLA`, `FDN`, `VOW`, `FRA`, 2 seeds) with dot
   product vs lightweight legal card-file cross-attention.
2. Held-Out One-Card-Swap Deck Ranking (`TLA`, `FDN`, `DFT` legal swaps verified
   via `managym.format.Limited.build`, scored by real games under the frozen
   9-set pilot on local M4 Max MLX at `$0`).
3. Unseen Standard (`DFT`, `EOE`, `TDM`, `ECL`) & Cube functional role
   coherence (removal, ramp, sweeper, cantrip, trick) + collapse diagnostics.

Hardware & budget:
- Colab ONLY (`colab-g4-s8` preferred, `colab-l4-4x-s2` fallback, zero RunPod),
  hard cap <= `$15.00` (`$14.95` declared across all stages).
- Local M4 Max MLX evals (`$0`, `ETUDE_EVAL_WORKERS=1 MANABOT_EVAL_DEVICE=mlx`,
  zero `MSH`).

    uv run etude check experiments/card_jepa.py
    uv run --extra artifacts python -m experiments.card_jepa --smoke
    doppler run -p manabot -c prd -- uv run etude limit set card_jepa --max-usd 15
    doppler run -p manabot -c prd -- uv run etude launch experiments/card_jepa.py \
      --revision COMMIT --rent colab-g4-s8 --source r2://manabot/jobs --quote
    ETUDE_EVAL_WORKERS=1 MANABOT_EVAL_DEVICE=mlx doppler run -p loopflow -c prd -- \
      uv run etude eval experiments/card_jepa.py --source r2://manabot/jobs
"""

from __future__ import annotations

import argparse
from collections.abc import Mapping, Sequence
from contextlib import closing, nullcontext
from decimal import Decimal
from functools import cache
import json
import os
from pathlib import Path
from tempfile import TemporaryDirectory
from time import perf_counter
from typing import Literal

from etude import Resources
from etude.checkpoints import CheckpointRecord, CheckpointRef
from etude.eval.records import (
    Benchmark,
    CheckpointPlayer,
    Environment,
    Match,
    Seating,
)
from etude.eval.result import Emit
from etude.jobs import EvalJob, ExperimentState, TrainingJob
from etude.records import ArtifactRef
from etude.report import Report, Series, markdown_file
from etude.spec import Input, Variable
from etude.stopping import Stopped
from etude.train.tracking import TrainingRun, track
import numpy as np
from pydantic import Field
import torch
from torch import nn

from experiments import cross_set_deck_belief as e0
from manabot.backends.torch.card_jepa import (
    CardJepaConfig,
    CardJepaSystem,
    build_deck_dataset,
    build_sealed_auto_deck,
    collect_sealed_heuristic_transitions,
    cosine_ema_decay,
    extract_frozen_rl_card_embeddings,
    load_card_encoder,
    sample_deck_jepa_batch,
    sample_dynamics_jepa_batch,
    save_card_encoder,
)
from manabot.backends.torch.card_jepa_probes import (
    ReadoutMode,
    create_external_deck_hypothesis_trainer,
    fit_and_score_card_set_ranker,
    fit_and_score_deck_stats_ranker,
    swap_ranking_metrics,
)
from manabot.backends.torch.deck_hypothesis import OpponentDeckHypothesizer
from manabot.backends.torch.deck_hypothesis_fit import (
    BALANCE_WEIGHT,
    STATS_WEIGHT,
    train_steps,
)
from manabot.belief.card_features import (
    SwapPair,
    card_stats_and_sources,
    catalog_card_features,
    collapse_diagnostics,
    legal_one_card_swaps,
    read_cube_staple_names,
    role_coherence_metrics,
    unseen_card_definitions,
    unseen_role_examples,
)
from manabot.belief.deck_belief import FormatCards, format_cards
from manabot.belief.deck_data import DeckExample
from manabot.belief.deck_gameplay import GameTrajectory
from manabot.belief.deck_hypothesis import (
    ArchetypeSettings,
    DeckBeliefTraining,
    MemberFormat,
    member_format,
)
from manabot.eval.batch_play import play_deals
from manabot.eval.pairing import PairingSpec
from manabot.eval.tla_trophy_deals import scoring_sources
from manabot.experiment.setup import machine_setup
from manabot.infra.files import atomic_json
from manabot.infra.identity import StrictModel
from manabot.infra.provenance import source_bundle_sha256
from manabot.pools import Pool, Population
from manabot.recipes.limited_pools import (
    corpus_input,
    deck,
    playable_population_pools,
)
from manabot.sim.matchup import DeckMatchup
from manabot.sim.registration import EvalPrecision
import managym

ROOT = Path(__file__).resolve().parents[1]
CUBE_STAPLES_PATH = ROOT / ".lf/wave/coverage/targets/cube-staples.tsv"

# Strict set splits (zero overlap between JEPA pretraining, E0 targets, unseen sets, and MSH).
JEPA_PRETRAIN_SETS: tuple[Population, ...] = ("FIN", "SPM", "SOS", "HOB", "TMT")
E0_SETS: tuple[Population, ...] = ("FDN", "VOW", "FRA", "TLA")
SWAP_SETS: tuple[Population, ...] = ("TLA", "FDN", "DFT")
UNSEEN_STANDARD_SETS: tuple[Population, ...] = ("DFT", "EOE", "TDM", "ECL")
# All sets seen by either the 9-set RL champion or 5-set JEPA pretraining (excluded from Probe 3).
PROBE3_EXCLUDED_SETS: tuple[str, ...] = (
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

# Pinned 9-set Scene champion (`big_scene_9set_jace_r2/jace-geometric-fast@40902` u2500-ema).
RL_EXPERIMENT = "big_scene_9set_jace_r2"
RL_JOB = "jace-geometric-fast"
RL_SEED = 40902
RL_FILE = "out/policies/00002500-ema.safetensors"
RL_SHA256 = "d108602d94f5f6b9b2a5a1763571e0a9b9e3a51d80c555762d178e8cdcfda9ca"
RL_SIZE_BYTES = 168_156_896
RL_URI = f"r2://manabot/jobs/{RL_EXPERIMENT}/{RL_JOB}@{RL_SEED}/{RL_FILE}"
RL_CHECKPOINT = CheckpointRef(
    experiment=RL_EXPERIMENT,
    job=RL_JOB,
    seed=RL_SEED,
    role="policy",
    name=RL_FILE,
    at={"updates": 2500.0},
    artifact=ArtifactRef(
        uri=RL_URI,
        sha256=RL_SHA256,
        size_bytes=RL_SIZE_BYTES,
    ),
)

PRETRAIN_SEEDS: tuple[int, ...] = (79201, 79202)
E0_SEEDS: tuple[int, ...] = (0, 1)

# Probe 2 real-game swap schedule (72 legal swaps x 16 paired opp deals x 4 legs = 4,608 games).
SWAPS_PER_SET = 24
OPP_DEALS_PER_SWAP = 16
SWAP_GEN_SEED = 79200
SWAP_TRAIN_PER_SET = 2000

# Colab G4 lease protection: keep max_hours=11.9 on every Colab GPU job.
COLAB_LEASE_HOURS = 11.9
PRETRAIN_RESOURCES = Resources(vram_gb=10, ram_gb=12, vcpus=2)
PROBE_RESOURCES = Resources(vram_gb=8, ram_gb=10, vcpus=2)
EVAL_ARENA = "card-jepa-swap-v1"

E0_COLOR_BRIDGE = ArchetypeSettings(color=True, bridge="color")
E0_ARMS: tuple[str, ...] = (
    "format",
    "color-bridge",
    "stats-dot",
    "stats-xattn",
    "rl-scene-dot",
    "rl-scene-xattn",
    "deck-jepa-dot",
    "deck-jepa-xattn",
    "deck-dyn-jepa-dot",
    "deck-dyn-jepa-xattn",
    "target-native",
)
REPRESENTATIONS: tuple[str, ...] = (
    "deck-stats+sources",
    "frozen-rl-scene",
    "deck-jepa",
    "deck+dynamics-jepa",
)


class PretrainConfig(StrictModel):
    mode: Literal["deck-jepa", "deck+dynamics-jepa"] = "deck-jepa"
    smoke: bool = False
    device: str = "cuda"
    threads: int = Field(default=2, gt=0)
    steps: int = Field(default=10_000, gt=0)
    batch_size: int = Field(default=256, gt=1)
    lr: float = Field(default=3e-4, gt=0)
    weight_decay: float = Field(default=1e-2, ge=0)
    dynamics_games_per_set: int = Field(default=800, ge=0)
    log_every: int = Field(default=250, gt=0)
    checkpoint_every: int = Field(default=2500, gt=0)
    model: CardJepaConfig = Field(default_factory=CardJepaConfig)


class E0ProbeConfig(StrictModel):
    target: Literal["fdn", "vow", "fra", "tla"] = "tla"
    optimizer_seed: int = 0
    pretrain_seed: int = PRETRAIN_SEEDS[0]
    smoke: bool = False
    device: str = "cuda"
    threads: int = Field(default=2, gt=0)
    steps: int = Field(default=3000, gt=0)
    perms: int = Field(default=8, gt=0)


class RankRoleProbeConfig(StrictModel):
    pretrain_seed: int = PRETRAIN_SEEDS[0]
    smoke: bool = False
    device: str = "cuda"
    threads: int = Field(default=2, gt=0)
    rank_steps: int = Field(default=1500, gt=0)
    rank_batch_size: int = Field(default=128, gt=1)
    swaps_per_set: int = Field(default=SWAPS_PER_SET, gt=0)


class SwapDeal(StrictModel):
    population: Population
    swap_index: int = Field(ge=0)
    variant: Literal["base", "alt"]
    opp_index: int = Field(ge=0)
    deal_seed: int
    precision: EvalPrecision = "bf16"


def _rl_scene_input() -> Input:
    return Input(
        name="rl_scene.safetensors",
        key=RL_FILE,
        sha256=RL_SHA256,
        size_bytes=RL_SIZE_BYTES,
        run=f"{RL_EXPERIMENT}/{RL_JOB}@{RL_SEED}",
        uri=RL_URI,
    )


def _checkpoint_to_input(name: str, record: CheckpointRecord) -> Input:
    if (
        record.file is None
        or record.artifact.sha256 is None
        or record.artifact.size_bytes is None
    ):
        raise ValueError(f"incomplete checkpoint record for {name}")
    owner = f"{record.experiment}/{record.run}" if record.experiment else record.run
    return Input(
        name=name,
        key=record.file,
        sha256=record.artifact.sha256,
        size_bytes=record.artifact.size_bytes,
        run=owner,
        uri=record.artifact.uri,
    )


def _input_file(name: str) -> Path:
    staged = os.environ.get("ETUDE_INPUTS_DIR")
    if staged:
        p = Path(staged) / name
        if p.is_file():
            return p
    if name == "rl_scene.safetensors":
        cached = Path.home() / ".cache/manabot/sha256" / RL_SHA256
        if cached.is_file():
            return cached
    raise FileNotFoundError(f"required input {name!r} not found in ETUDE_INPUTS_DIR")


def _check_stop(tracker: TrainingRun | None) -> None:
    if tracker is not None and tracker.should_stop:
        raise Stopped()


def _world_name_to_def() -> dict[str, int]:
    pool = managym.content_pool(managym.WORLD_SETUP)
    return {
        row["registry_name"]: int(row["card_def_id"])
        for row in pool["definitions"]
        if row["eligibility"] == "eligible" and row.get("kind", "card") == "card"
    }


def _eligible_def_count() -> int:
    return len(managym.content_pool(managym.WORLD_SETUP)["definitions"])


def _load_population_pools(pop: Population, split: Literal["train", "held_out"]) -> tuple[Pool, ...]:
    return playable_population_pools(pop, split)


def _smoke_decks_for_set(set_code: str, count: int, seed: int) -> list[dict[str, int]]:
    rng = np.random.default_rng(seed)
    cards = format_cards(managym.format.Limited.of_boosters([set_code.lower()]))
    table = card_stats_and_sources(cards)
    basics = ("Plains", "Island", "Swamp", "Mountain", "Forest")
    decks: list[dict[str, int]] = []
    for _ in range(count):
        colors = rng.choice(5, size=2, replace=False)
        pips = table[:, :5]
        eligible = (pips[:, colors].sum(axis=1) == pips.sum(axis=1)) & (table[:, 5] == 0)
        pool_idx = np.flatnonzero(eligible)
        chosen = rng.choice(pool_idx, size=min(23, len(pool_idx)), replace=False)
        main = {cards.names[int(j)]: 1 for j in chosen}
        main[basics[int(colors[0])]] = 9
        main[basics[int(colors[1])]] = 40 - sum(main.values())
        decks.append(main)
    return decks


def _probe3_eval_ids(*, smoke: bool = False) -> tuple[list[int], list[int], list[str], list[int], list[str], list[int], list[str]]:
    cube_names = read_cube_staple_names(CUBE_STAPLES_PATH)
    unseen = unseen_card_definitions(
        excluded_sets=PROBE3_EXCLUDED_SETS,
        standard_sets=UNSEEN_STANDARD_SETS,
        cube_names=cube_names,
    )
    if smoke:
        unseen = unseen[:64]
    unseen_ids = [d for d, _, _ in unseen]

    role_examples = unseen_role_examples(
        excluded_sets=PROBE3_EXCLUDED_SETS,
        standard_sets=UNSEEN_STANDARD_SETS,
        cube_names=cube_names,
    )
    if smoke:
        role_examples = role_examples[:40]
    role_ids = [ex.card_def_id for ex in role_examples]
    role_labels = [ex.role for ex in role_examples]
    std_ex = [ex for ex in role_examples if ex.source in ("standard", "both")]
    cube_ex = [ex for ex in role_examples if ex.source in ("cube", "both")]
    return (
        unseen_ids,
        role_ids,
        role_labels,
        [e.card_def_id for e in std_ex],
        [e.role for e in std_ex],
        [e.card_def_id for e in cube_ex],
        [e.role for e in cube_ex],
    )


def _eval_role_and_collapse(
    embeddings_by_def: np.ndarray,
    *,
    smoke: bool = False,
) -> dict[str, float]:
    (
        unseen_ids,
        role_ids,
        role_labels,
        std_ids,
        std_labels,
        cube_ids,
        cube_labels,
    ) = _probe3_eval_ids(smoke=smoke)
    diag = collapse_diagnostics(embeddings_by_def[unseen_ids])
    coherence = role_coherence_metrics(embeddings_by_def[role_ids], role_labels)
    out = {
        **{f"collapse/{k}": v for k, v in diag.items()},
        **{f"role_all/{k}": v for k, v in coherence.items()},
    }
    if len(std_ids) >= 6:
        std_m = role_coherence_metrics(embeddings_by_def[std_ids], std_labels)
        out.update({f"role_standard/{k}": v for k, v in std_m.items()})
    if len(cube_ids) >= 6:
        cube_m = role_coherence_metrics(embeddings_by_def[cube_ids], cube_labels)
        out.update({f"role_cube/{k}": v for k, v in cube_m.items()})
    return out


def _encode_subset_table(
    encode_fn,
    needed_defs: Sequence[int],
    n_defs: int,
    dim: int,
) -> np.ndarray:
    unique = sorted(set(int(d) for d in needed_defs))
    table = np.zeros((n_defs, dim), dtype=np.float32)
    if unique:
        table[unique] = encode_fn(unique)
    return table


# ---------------------------------------------------------------------------
# Stage 1: Card-JEPA Pretraining (`jepa-deck` and `jepa-deck-dyn`)


def run_pretrain(
    config: PretrainConfig,
    seed: int,
    out: Path,
    tracker: TrainingRun | None = None,
) -> Path:
    torch.set_num_threads(config.threads)
    device = torch.device(config.device)
    rng = np.random.default_rng(seed)
    torch.manual_seed(seed)

    if config.smoke:
        decks_by_set = {
            s: _smoke_decks_for_set(s, 32, seed + i)
            for i, s in enumerate(JEPA_PRETRAIN_SETS[:2])
        }
    else:
        decks_by_set = {
            pop: [p.human_build for p in _load_population_pools(pop, "train")]
            for pop in JEPA_PRETRAIN_SETS
        }
    dataset = build_deck_dataset(decks_by_set)

    use_dynamics = config.mode == "deck+dynamics-jepa"
    dyn_store = None
    if use_dynamics:
        dyn_sets = JEPA_PRETRAIN_SETS[:2] if config.smoke else JEPA_PRETRAIN_SETS
        games_per = 2 if config.smoke else config.dynamics_games_per_set
        t0 = perf_counter()
        dyn_store = collect_sealed_heuristic_transitions(
            dyn_sets, games_per_set=games_per, seed=seed + 500_000
        )
        print(
            f"[{config.mode}@{seed}] collected {len(dyn_store)} sealed-game transitions "
            f"across {len(dyn_sets)} sets in {perf_counter() - t0:.1f}s (zero human decks)",
            flush=True,
        )

    system = CardJepaSystem(config.model, use_dynamics=use_dynamics).to(device)
    trainable = [p for p in system.parameters() if p.requires_grad]
    optimizer = torch.optim.AdamW(
        trainable, lr=config.lr, weight_decay=config.weight_decay
    )
    scheduler = torch.optim.lr_scheduler.CosineAnnealingLR(
        optimizer, T_max=config.steps, eta_min=config.lr * 0.05
    )

    n_defs = _eligible_def_count()
    unseen_ids, role_ids, *_ = _probe3_eval_ids(smoke=config.smoke)
    probe_defs = sorted(set(unseen_ids) | set(role_ids))
    ckpt_path = out / "card_encoder_ema.safetensors"
    started = perf_counter()
    use_bf16 = device.type == "cuda" and torch.cuda.is_bf16_supported()

    for step in range(1, config.steps + 1):
        _check_stop(tracker)
        system.train()
        deck_batch = sample_deck_jepa_batch(dataset, rng, batch_size=config.batch_size)
        amp_ctx = (
            torch.amp.autocast("cuda", dtype=torch.bfloat16)
            if use_bf16
            else nullcontext()
        )
        optimizer.zero_grad(set_to_none=True)
        with amp_ctx:
            d_pred, d_var, d_cov, d_cos = system.deck_loss(deck_batch)
            deck_loss = (
                d_pred
                + config.model.var_weight * d_var
                + config.model.cov_weight * d_cov
            )
        deck_loss.backward()
        total_loss_v = float(deck_loss.detach().item())
        dyn_pred_v = dyn_cos_v = 0.0
        if use_dynamics and dyn_store is not None and len(dyn_store) >= 4:
            dyn_batch = sample_dynamics_jepa_batch(
                dyn_store, rng, batch_size=min(config.batch_size, len(dyn_store))
            )
            with amp_ctx:
                p_pred, p_var, p_cov, p_cos = system.dynamics_loss(dyn_batch)
                dyn_loss = config.model.dyn_weight * (
                    p_pred
                    + config.model.var_weight * p_var
                    + config.model.cov_weight * p_cov
                )
            dyn_loss.backward()
            total_loss_v += float(dyn_loss.detach().item())
            dyn_pred_v = float(p_pred.detach().item())
            dyn_cos_v = float(p_cos.detach().item())

        nn.utils.clip_grad_norm_(trainable, 2.0)
        optimizer.step()
        scheduler.step()

        decay = cosine_ema_decay(
            step,
            config.steps,
            config.model.ema_decay_start,
            config.model.ema_decay_end,
        )
        system.step_ema(decay)

        is_final = step == config.steps
        if step % config.log_every == 0 or is_final:
            metrics: dict[str, float] = {
                "jepa/total_loss": total_loss_v,
                "jepa/deck_pred_loss": float(d_pred.detach().item()),
                "jepa/var_loss": float(d_var.detach().item()),
                "jepa/cov_loss": float(d_cov.detach().item()),
                "jepa/deck_cos_sim": float(d_cos.detach().item()),
                "jepa/ema_decay": decay,
                "jepa/lr": float(scheduler.get_last_lr()[0]),
                "jepa/elapsed_seconds": perf_counter() - started,
            }
            if use_dynamics:
                metrics["jepa/dyn_pred_loss"] = dyn_pred_v
                metrics["jepa/dyn_cos_sim"] = dyn_cos_v
            if step % config.checkpoint_every == 0 or is_final:
                embs = _encode_subset_table(
                    system.target_encoder.encode_all,
                    probe_defs,
                    n_defs,
                    config.model.width,
                )
                metrics.update(_eval_role_and_collapse(embs, smoke=config.smoke))
            if tracker is not None:
                tracker.log(metrics, fit_steps=step)
            print(
                f"[{config.mode}@{seed}] step {step}/{config.steps} "
                f"loss={metrics['jepa/total_loss']:.4f} cos={metrics['jepa/deck_cos_sim']:.3f}"
                + (
                    f" eff_rank={metrics['collapse/eff_rank']:.1f} "
                    f"role_knn5={metrics['role_all/knn5_acc']:.3f}"
                    if "collapse/eff_rank" in metrics
                    else ""
                ),
                flush=True,
            )

        if step % config.checkpoint_every == 0 or is_final:
            save_card_encoder(
                system.target_encoder,
                ckpt_path,
                extra={
                    "mode": config.mode,
                    "seed": seed,
                    "step": step,
                    "pretrain_sets": list(JEPA_PRETRAIN_SETS),
                },
            )
            if tracker is not None and is_final:
                tracker.checkpoint(
                    ckpt_path,
                    {"fit_steps": step},
                    role="encoder",
                    tags=(config.mode, f"step-{step}"),
                )

    return ckpt_path


def train_pretrain(config: PretrainConfig) -> None:
    with track(clocks=("fit_steps",), config=config, strict=True) as tracker:
        run_pretrain(config, tracker.seed, tracker.out, tracker)


# ---------------------------------------------------------------------------
# Stage 2a: Probe 1 — E0 Cross-Set Deck Belief (4-Way x Dot vs Cross-Attention)


def _extract_representation_tables(
    union: FormatCards,
    *,
    rl_path: Path | None,
    deck_jepa_path: Path | None,
    deck_dyn_jepa_path: Path | None,
    device: str,
    smoke: bool,
) -> dict[str, np.ndarray]:
    defs = tuple(int(c) for c in union.columns)
    tables: dict[str, np.ndarray] = {
        "stats": card_stats_and_sources(union),
    }
    if rl_path is not None and rl_path.is_file():
        tables["rl-scene"] = extract_frozen_rl_card_embeddings(
            rl_path, defs, device=device
        )
    elif smoke:
        rng = np.random.default_rng(11)
        tables["rl-scene"] = rng.normal(size=(len(defs), 32)).astype(np.float32)

    for key, path, fallback_seed in (
        ("deck-jepa", deck_jepa_path, 22),
        ("deck-dyn-jepa", deck_dyn_jepa_path, 33),
    ):
        if path is not None and path.is_file():
            enc, _ = load_card_encoder(path, device=device)
            tables[key] = enc.encode_all(defs)
            del enc
        elif smoke:
            rng = np.random.default_rng(fallback_seed)
            tables[key] = rng.normal(size=(len(defs), 32)).astype(np.float32)
    return tables


def _fit_e0_arm(
    arm: str,
    cards: FormatCards,
    train_decks: dict[str, tuple[DeckExample, ...]],
    *,
    members: Sequence[MemberFormat],
    source_mean: np.ndarray,
    unseen_member: int | None,
    rep_tables: Mapping[str, np.ndarray],
    config: E0ProbeConfig,
    tracker: TrainingRun | None,
    progress: int,
) -> tuple[OpponentDeckHypothesizer, int]:
    is_native = arm == "target-native"
    is_scratch = arm in ("format", "color-bridge", "target-native")
    archetypes = None if arm in ("format", "target-native") else E0_COLOR_BRIDGE

    if is_scratch:
        trainer = e0.prepare_fit(
            cards,
            train_decks,
            seed=config.optimizer_seed,
            device=config.device,
            smoke=config.smoke,
            members=() if is_native else members,
            archetypes=archetypes,
            source_mean=source_mean,
            unseen_member=unseen_member,
        )
    else:
        rep_key, mode_str = arm.rsplit("-", 1)
        readout_mode: ReadoutMode = "cross_attn" if mode_str == "xattn" else "dot"
        n_decks = sum(len(ex) for ex in train_decks.values())
        fit_cfg = DeckBeliefTraining(
            max_games_buffer=max(16, n_decks),
            batch_size=16 if config.smoke else 128,
            sem_dim=16 if config.smoke else 64,
            card_dim=32 if config.smoke else 128,
            hidden_dim=64 if config.smoke else 512,
            context_dim=16 if config.smoke else 64,
            trajectory_fraction=0.0,
        )
        trainer = create_external_deck_hypothesis_trainer(
            fit_cfg,
            rep_tables[rep_key],
            readout_mode=readout_mode,
            seed=config.optimizer_seed,
            device=config.device,
            fmt=cards.format,
            members=members,
            archetypes=archetypes,
        )
        names = tuple(m.name for m in members)
        for m_idx, name in enumerate(names):
            examples = train_decks[name]
            if not examples:
                continue
            counts = np.stack([cards.counts(row.main) for row in examples], dtype=np.int32)
            trainer.model.record_decks(counts, member=m_idx)
            for row, deck_arr in zip(examples, counts, strict=True):
                trainer.buffer.append(
                    GameTrajectory(row.pool_id, (deck_arr, deck_arr), (), m_idx)
                )
        if unseen_member is not None:
            assert trainer.model.seen_total_copies[unseen_member].item() == 0

    supervised = archetypes is not None
    scheduler = torch.optim.lr_scheduler.CosineAnnealingLR(
        trainer.optimizer, T_max=config.steps, eta_min=1e-4
    )
    chunk_size = 10 if config.smoke else 250
    while trainer.steps < config.steps:
        _check_stop(tracker)
        count = min(chunk_size, config.steps - trainer.steps)
        metrics = train_steps(
            trainer,
            steps=count,
            balance_members=not is_native,
            scheduler=scheduler,
            stats_weight=STATS_WEIGHT if supervised else 0.0,
            balance_weight=BALANCE_WEIGHT if supervised else 0.0,
        )
        progress += count
        if tracker is not None:
            tracker.log(
                {**metrics, "e0/arm_steps": float(trainer.steps)}, fit_steps=progress
            )
    return trainer.model.eval(), progress


def run_e0_probe(
    config: E0ProbeConfig,
    out: Path,
    *,
    rl_path: Path | None = None,
    deck_jepa_path: Path | None = None,
    deck_dyn_jepa_path: Path | None = None,
    tracker: TrainingRun | None = None,
) -> dict[str, dict[str, float]]:
    torch.set_num_threads(config.threads)
    populations = (
        e0.smoke_populations()
        if config.smoke
        else e0.corpus_populations(os.environ.get("ETUDE_INPUTS_DIR"))
    )
    union = format_cards(managym.format.Limited.of_boosters(list(e0.SETS)))
    members = tuple(member_format(name, p.cards.format) for name, p in populations.items())
    target = config.target
    target_index = tuple(populations).index(target)

    fit, _ = e0.fold_splits(populations, target, smoke=config.smoke)
    train_union = {name: ex if name != target else () for name, ex in fit.items()}
    mean = e0.source_profile(populations, train_union)
    native = populations[target]
    held_out = e0.reveal_rows(native.held_out(), native.cards)

    rep_tables = _extract_representation_tables(
        union,
        rl_path=rl_path,
        deck_jepa_path=deck_jepa_path,
        deck_dyn_jepa_path=deck_dyn_jepa_path,
        device=config.device,
        smoke=config.smoke,
    )

    scores: e0.ArmScores = {}
    progress = 0
    for arm in E0_ARMS:
        _check_stop(tracker)
        is_native = arm == "target-native"
        cards = native.cards if is_native else union
        model, progress = _fit_e0_arm(
            arm,
            cards,
            {target: fit[target]} if is_native else train_union,
            members=members,
            source_mean=mean,
            unseen_member=None if is_native else target_index,
            rep_tables=rep_tables,
            config=config,
            tracker=tracker,
            progress=progress,
        )
        score = e0.score_model(
            model,
            held_out,
            native.cards,
            perms=config.perms,
            member_index=None if is_native else target_index,
        )
        scores.setdefault(arm, {})[config.optimizer_seed] = score
        e0.record_scores(
            out / "held-out" / target / arm / f"seed-{config.optimizer_seed}.npz",
            held_out,
            score,
        )
        del model

    e0.publish_held_out(target, held_out, native.cards, scores, {}, tracker, progress)

    # Compact JSON summary for cross-fold aggregation.
    remaining = np.stack([r.remaining for r in held_out.values()])
    basic_draws = np.stack([r.basic_draws for r in held_out.values()])
    nonbasic_draws = remaining - basic_draws
    summary: dict[str, dict[str, float]] = {}
    fmt_iwae = float(scores["format"][config.optimizer_seed].iwae_nll.sum() / remaining.sum())
    nat_iwae = float(scores["target-native"][config.optimizer_seed].iwae_nll.sum() / remaining.sum())
    gap = fmt_iwae - nat_iwae
    for arm in E0_ARMS:
        sc = scores[arm][config.optimizer_seed]
        iwae = float(sc.iwae_nll.sum() / remaining.sum())
        basic = float(sc.iwae_draws.basic.sum() / max(1, basic_draws.sum()))
        nonbasic = float(sc.iwae_draws.nonbasic.sum() / max(1, nonbasic_draws.sum()))
        summary[arm] = {
            "iwae": iwae,
            "basic": basic,
            "nonbasic": nonbasic,
            "gap_closed": float((fmt_iwae - iwae) / gap) if gap > 0 else 0.0,
        }
    atomic_json(out / "e0_summary.json", summary)
    return summary


def train_e0_probe(config: E0ProbeConfig) -> None:
    with track(clocks=("fit_steps",), config=config, strict=True) as tracker:
        rl_path = None if config.smoke else _input_file("rl_scene.safetensors")
        deck_path = None if config.smoke else _input_file("deck_jepa.safetensors")
        dyn_path = None if config.smoke else _input_file("deck_dyn_jepa.safetensors")
        run_e0_probe(
            config,
            tracker.out,
            rl_path=rl_path,
            deck_jepa_path=deck_path,
            deck_dyn_jepa_path=dyn_path,
            tracker=tracker,
        )


# ---------------------------------------------------------------------------
# Stage 2b: Probe 2 (CardSetModel Swap Ranker) + Probe 3 (Role Coherence)


def _smoke_pools_for_swaps(pop: Population, count: int, seed: int) -> tuple[Pool, ...]:
    collation = managym.format.BoosterCollation.of_set(pop.lower())
    fmt = managym.format.Limited.of_boosters([pop.lower()])

    pools: list[Pool] = []
    for i in range(count):
        s = seed + i
        cp = collation.open_sealed(s)
        deck_cfg = build_sealed_auto_deck(pop.lower(), s)
        main = dict(deck_cfg.decklist)
        if fmt.issues(managym.Deck(main), pool=cp):
            continue
        # Remove basics from pool.cards to match Pool schema.
        basics = {"Plains", "Island", "Swamp", "Mountain", "Forest"}
        cards = {k: v for k, v in dict(cp.cards).items() if k not in basics and v > 0}
        pools.append(Pool(id=f"{pop.lower()}-smoke-{i}", cards=cards, human_build=main, split="held_out"))
    return tuple(pools)


@cache
def held_out_swap_schedule(
    population: Population,
    *,
    count: int = SWAPS_PER_SET,
    smoke: bool = False,
) -> tuple[SwapPair, ...]:
    pools = (
        _smoke_pools_for_swaps(population, max(count + 8, 12), SWAP_GEN_SEED)
        if smoke
        else _load_population_pools(population, "held_out")
    )
    pop_offset = SWAP_SETS.index(population) if population in SWAP_SETS else 0
    return legal_one_card_swaps(
        pools,
        population,
        count=count,
        seed=SWAP_GEN_SEED + pop_offset * 1000,
        on_color_fraction=0.75,
        verify_with_build=True,
    )


def run_rank_role_probe(
    config: RankRoleProbeConfig,
    out: Path,
    *,
    rl_path: Path | None = None,
    deck_jepa_path: Path | None = None,
    deck_dyn_jepa_path: Path | None = None,
    tracker: TrainingRun | None = None,
) -> dict[str, object]:
    torch.set_num_threads(config.threads)
    n_defs = _eligible_def_count()
    name_to_def = _world_name_to_def()

    # Build swap splits first so we only encode cards needed for Probe 2 + Probe 3.
    train_sets = JEPA_PRETRAIN_SETS[:2] if config.smoke else JEPA_PRETRAIN_SETS
    eval_sets = SWAP_SETS[:2] if config.smoke else SWAP_SETS
    train_swaps: list[SwapPair] = []
    for i, pop in enumerate(train_sets):
        pools = (
            _smoke_pools_for_swaps(pop, 24, 55000 + i * 100)
            if config.smoke
            else _load_population_pools(pop, "train")
        )
        train_swaps.extend(
            legal_one_card_swaps(
                pools,
                pop,
                count=20 if config.smoke else SWAP_TRAIN_PER_SET,
                seed=config.pretrain_seed + i * 1000,
                on_color_fraction=0.75,
                verify_with_build=config.smoke,
            )
        )

    eval_swaps: list[SwapPair] = []
    for pop in eval_sets:
        eval_swaps.extend(
            held_out_swap_schedule(
                pop,
                count=4 if config.smoke else config.swaps_per_set,
                smoke=config.smoke,
            )
        )

    unseen_ids, role_ids, *_ = _probe3_eval_ids(smoke=config.smoke)
    swap_card_defs = {
        name_to_def[name]
        for s in (*train_swaps, *eval_swaps)
        for name in (*s.base_main, *s.alt_main)
        if name in name_to_def
    }
    needed_defs = sorted(set(unseen_ids) | set(role_ids) | swap_card_defs)

    rep_embeddings: dict[str, np.ndarray] = {
        "deck-stats+sources": catalog_card_features(),
    }
    if rl_path is not None and rl_path.is_file():
        rl_vecs = extract_frozen_rl_card_embeddings(
            rl_path, needed_defs, device=config.device
        )
        rl_table = np.zeros((n_defs, rl_vecs.shape[1]), dtype=np.float32)
        rl_table[needed_defs] = rl_vecs
        rep_embeddings["frozen-rl-scene"] = rl_table
    elif config.smoke:
        rep_embeddings["frozen-rl-scene"] = np.random.default_rng(101).normal(
            size=(n_defs, 32)
        ).astype(np.float32)

    for key, path, fallback in (
        ("deck-jepa", deck_jepa_path, 202),
        ("deck+dynamics-jepa", deck_dyn_jepa_path, 303),
    ):
        if path is not None and path.is_file():
            enc, _ = load_card_encoder(path, device=config.device)
            rep_embeddings[key] = _encode_subset_table(
                enc.encode_all, needed_defs, n_defs, enc.config.width
            )
            del enc
        elif config.smoke:
            rep_embeddings[key] = np.random.default_rng(fallback).normal(
                size=(n_defs, 32)
            ).astype(np.float32)

    # Probe 3: Unseen Standard / Cube Role Coherence + Collapse Diagnostics.
    role_rows: list[dict[str, object]] = []
    role_summary: dict[str, dict[str, float]] = {}
    for rep_name, embs in rep_embeddings.items():
        metrics = _eval_role_and_collapse(embs, smoke=config.smoke)
        role_summary[rep_name] = metrics
        role_rows.append({"representation": rep_name, **metrics})
        print(
            f"[Probe 3] {rep_name:20s} eff_rank={metrics['collapse/eff_rank']:5.1f} "
            f"std_min={metrics['collapse/dim_std_min']:.3f} "
            f"knn5={metrics['role_all/knn5_acc']:.3f} "
            f"macro_f1={metrics['role_all/knn5_macro_f1']:.3f} "
            f"sil={metrics['role_all/cosine_silhouette']:+.3f}",
            flush=True,
        )
    atomic_json(out / "role_coherence.json", role_summary)

    cards_by_pop = {
        pop: format_cards(managym.format.Limited.of_boosters([pop.lower()]))
        for pop in (*train_sets, *eval_sets)
    }

    swap_preds: dict[str, list[float]] = {}
    rank_stats: dict[str, dict[str, float]] = {}

    # 1. Deck-level 20D deck_stats + colored_sources MLP baseline.
    deltas_mlp, stats_mlp = fit_and_score_deck_stats_ranker(
        train_swaps,
        eval_swaps,
        cards_by_pop,
        steps=config.rank_steps,
        batch_size=config.rank_batch_size,
        seed=config.pretrain_seed,
        device=config.device,
    )
    swap_preds["deck-stats+sources-mlp"] = [float(x) for x in deltas_mlp]
    rank_stats["deck-stats+sources-mlp"] = stats_mlp

    # 2. CardSetModel(e_c) for all 4 per-card representations (matched architecture!).
    for rep_name, embs in rep_embeddings.items():
        _check_stop(tracker)
        deltas, stats = fit_and_score_card_set_ranker(
            train_swaps,
            eval_swaps,
            embs,
            name_to_def,
            steps=config.rank_steps,
            batch_size=config.rank_batch_size,
            seed=config.pretrain_seed,
            device=config.device,
            width=32 if config.smoke else 128,
            heads=4,
            depth=1 if config.smoke else 2,
        )
        swap_preds[rep_name] = [float(x) for x in deltas]
        rank_stats[rep_name] = stats
        print(
            f"[Probe 2] {rep_name:22s} train_loss={stats['train_loss_end']:.4f} "
            f"held_out_human_recovery={100 * stats['human_recovery_acc']:.1f}%",
            flush=True,
        )

    swap_meta = [
        {
            "swap_id": s.swap_id,
            "population": s.population,
            "pool_id": s.pool_id,
            "cut_card": s.cut_card,
            "add_card": s.add_card,
            "on_color": s.on_color,
        }
        for s in eval_swaps
    ]
    payload = {
        "pretrain_seed": config.pretrain_seed,
        "swaps": swap_meta,
        "predictions": swap_preds,
        "rank_stats": rank_stats,
        "role_coherence": role_summary,
    }
    atomic_json(out / "swap_predictions.json", payload)

    if tracker is not None:
        tracker.log(
            {
                **{
                    f"probe3/{rep}/knn5_acc": m["role_all/knn5_acc"]
                    for rep, m in role_summary.items()
                },
                **{
                    f"probe3/{rep}/eff_rank": m["collapse/eff_rank"]
                    for rep, m in role_summary.items()
                },
                **{
                    f"probe2/{rep}/human_recovery": s["human_recovery_acc"]
                    for rep, s in rank_stats.items()
                },
            },
            fit_steps=config.rank_steps,
        )
        tracker.log_table("eval/role_coherence", role_rows, fit_steps=config.rank_steps)
    return payload


def train_rank_role_probe(config: RankRoleProbeConfig) -> None:
    with track(clocks=("fit_steps",), config=config, strict=True) as tracker:
        rl_path = None if config.smoke else _input_file("rl_scene.safetensors")
        deck_path = None if config.smoke else _input_file("deck_jepa.safetensors")
        dyn_path = None if config.smoke else _input_file("deck_dyn_jepa.safetensors")
        run_rank_role_probe(
            config,
            tracker.out,
            rl_path=rl_path,
            deck_jepa_path=deck_path,
            deck_dyn_jepa_path=dyn_path,
            tracker=tracker,
        )


# ---------------------------------------------------------------------------
# Stage 3: Probe 2 Real-Game Swap Scoring (`eval_jobs`, $0 local M4 Max MLX)


def _swap_pairing(match: Match[SwapDeal]) -> PairingSpec:
    deal = SwapDeal.model_validate(match.config)
    pop = deal.population
    pools = _load_population_pools(pop, "held_out")
    swaps = held_out_swap_schedule(pop, count=SWAPS_PER_SET, smoke=False)
    swap = swaps[deal.swap_index]
    opp_pool = pools[deal.opp_index % len(pools)]
    if opp_pool.id == swap.pool_id:
        opp_pool = pools[(deal.opp_index + 1) % len(pools)]
    hero_deck = (
        managym.Deck(swap.base_main, swap.base_sideboard)
        if deal.variant == "base"
        else managym.Deck(swap.alt_main, swap.alt_sideboard)
    )
    opp_deck = deck(opp_pool)
    matchup = DeckMatchup(
        population_sha256=corpus_input(pop).sha256,
        entries=(f"{swap.swap_id}:{deal.variant}", opp_pool.id),
        lists=(hero_deck, opp_deck),
        decklists="closed",
    )
    return PairingSpec(
        matchup=matchup,
        deal=deal.deal_seed,
        matchup_mode="cross",
        game_seconds=120,
        arena=EVAL_ARENA,
        precision=deal.precision,
        # Leg 0: candidate plays hero_deck on play; leg 3: candidate plays hero_deck on draw.
        leg_indices=(0, 3),
    )


def play_swap_batch(matches: Sequence[Match[SwapDeal]], emit: Emit[SwapDeal]) -> None:
    play_deals(matches, emit, _swap_pairing)


def _swap_environment(pop: Population) -> Environment:
    return Environment(
        name=f"{EVAL_ARENA}-{pop.lower()}",
        files=source_bundle_sha256([*scoring_sources(), Path(__file__)]),
        config={
            "population": pop,
            "pools": corpus_input(pop).sha256,
            "pilot": RL_SHA256,
            "card_digest": managym.world_identity()["card_digest"],
        },
    )


# Completed Stage 1 encoder checkpoints pinned from `r2://manabot/jobs/card_jepa/`
# so `training_jobs()` declares Stage 2 jobs deterministically even when `state=None`.
STAGE1_PINS: dict[tuple[str, int], tuple[str, int]] = {
    (
        "jepa-deck",
        79201,
    ): (
        "bc44cfd04ebcf7f0afb31a78c66797826141011c5795aad4522e2c253325bea1",
        18_531_880,
    ),
    (
        "jepa-deck",
        79202,
    ): (
        "6908ecf741653aeec2f4af2ec16415e05eb09bb264476ef674ba9e54b687c405",
        18_531_880,
    ),
    (
        "jepa-deck-dyn",
        79201,
    ): (
        "ab70619307dff24dfbb0ba30c385466d3eae4412da729e03ef1ee1292714409c",
        18_531_888,
    ),
    (
        "jepa-deck-dyn",
        79202,
    ): (
        "017b8baa3d58c4afd6ca08811813e4ffa09621a49d8d89c7dd0305fe57d69240",
        18_531_888,
    ),
}


def _finished_stage1_checkpoints(
    state: ExperimentState | None,
) -> dict[tuple[str, int], CheckpointRecord]:
    found: dict[tuple[str, int], CheckpointRecord] = {}
    for (launch, seed), (digest, size_bytes) in STAGE1_PINS.items():
        run = f"{launch}@{seed}"
        file = "out/card_encoder_ema.safetensors"
        found[(launch, seed)] = CheckpointRecord(
            experiment="card_jepa",
            run=run,
            ordinal=1,
            file=file,
            at={"fit_steps": 10_000.0},
            role="encoder",
            artifact=ArtifactRef(
                uri=f"r2://manabot/jobs/card_jepa/{run}/{file}",
                sha256=digest,
                size_bytes=size_bytes,
            ),
        )
    if state is not None:
        for run in state.runs:
            if run.launch in ("jepa-deck", "jepa-deck-dyn") and run.final is not None:
                found[(run.launch, int(run.seed))] = run.final
    return found


def training_jobs(
    state: ExperimentState | None = None,
    revision: str | None = None,
) -> list[TrainingJob]:
    """Stage 1 JEPA pretraining, plus Stage 2 E0 & Swap/Role probes once Stage 1 finishes."""
    jepa_inputs = tuple(corpus_input(pop) for pop in JEPA_PRETRAIN_SETS)
    # `e0.corpus_populations` reads `{set}_pools.json` (including `tla_pools.json`).
    e0_inputs = tuple(
        corpus_input(pop).model_copy(update={"name": e0.corpus_input_name(pop.lower())})
        for pop in E0_SETS
    )
    swap_inputs = tuple(corpus_input(pop) for pop in SWAP_SETS)
    env_vars = (
        Variable(name="OMP_NUM_THREADS", value="1"),
        Variable(name="MKL_NUM_THREADS", value="1"),
    )
    setup = machine_setup(" --extra artifacts")
    smoke_model = CardJepaConfig(
        width=32, heads=4, program_depth=1, mlp_mult=2, deck_depth=1, board_depth=1
    )

    jobs: list[TrainingJob] = [
        TrainingJob(
            name="jepa-deck",
            train=train_pretrain,
            config=PretrainConfig(mode="deck-jepa"),
            smoke=PretrainConfig(
                mode="deck-jepa",
                smoke=True,
                device="cpu",
                steps=4,
                batch_size=8,
                log_every=2,
                checkpoint_every=4,
                model=smoke_model,
            ),
            seeds=PRETRAIN_SEEDS,
            repo=str(ROOT),
            revision=revision,
            setup=setup,
            inputs=jepa_inputs,
            extras=("artifacts",),
            environment=env_vars,
            resources=PRETRAIN_RESOURCES,
            max_hours=COLAB_LEASE_HOURS,
            max_usd=Decimal("1.25"),
            max_attempts=3,
        ),
        TrainingJob(
            name="jepa-deck-dyn",
            train=train_pretrain,
            config=PretrainConfig(mode="deck+dynamics-jepa"),
            smoke=PretrainConfig(
                mode="deck+dynamics-jepa",
                smoke=True,
                device="cpu",
                steps=4,
                batch_size=8,
                dynamics_games_per_set=2,
                log_every=2,
                checkpoint_every=4,
                model=smoke_model,
            ),
            seeds=PRETRAIN_SEEDS,
            repo=str(ROOT),
            revision=revision,
            setup=setup,
            inputs=jepa_inputs,
            extras=("artifacts",),
            environment=env_vars,
            resources=PRETRAIN_RESOURCES,
            max_hours=COLAB_LEASE_HOURS,
            max_usd=Decimal("1.25"),
            max_attempts=3,
        ),
    ]

    stage1 = _finished_stage1_checkpoints(state)
    rl_in = _rl_scene_input()
    for opt_seed, pre_seed in zip(E0_SEEDS, PRETRAIN_SEEDS, strict=True):
        deck_ckpt = stage1.get(("jepa-deck", pre_seed))
        dyn_ckpt = stage1.get(("jepa-deck-dyn", pre_seed))
        if deck_ckpt is None or dyn_ckpt is None:
            continue
        encoder_inputs = (
            rl_in,
            _checkpoint_to_input("deck_jepa.safetensors", deck_ckpt),
            _checkpoint_to_input("deck_dyn_jepa.safetensors", dyn_ckpt),
        )
        for target in ("tla", "fdn", "vow", "fra"):
            jobs.append(
                TrainingJob(
                    name=f"e0-{target}-s{opt_seed}",
                    train=train_e0_probe,
                    config=E0ProbeConfig(
                        target=target,
                        optimizer_seed=opt_seed,
                        pretrain_seed=pre_seed,
                    ),
                    smoke=E0ProbeConfig(
                        target=target,
                        optimizer_seed=opt_seed,
                        pretrain_seed=pre_seed,
                        smoke=True,
                        device="cpu",
                        steps=10,
                        perms=2,
                    ),
                    seeds=(0,),
                    repo=str(ROOT),
                    revision=revision,
                    setup=setup,
                    inputs=(*e0_inputs, *encoder_inputs),
                    extras=("artifacts",),
                    environment=env_vars,
                    resources=PROBE_RESOURCES,
                    max_hours=COLAB_LEASE_HOURS,
                    max_usd=Decimal("1.00"),
                    max_attempts=3,
                )
            )
        dedup_corpora = tuple({inp.name: inp for inp in (*jepa_inputs, *swap_inputs)}.values())
        jobs.append(
            TrainingJob(
                name=f"probe-rank-role-s{opt_seed}",
                train=train_rank_role_probe,
                config=RankRoleProbeConfig(pretrain_seed=pre_seed),
                smoke=RankRoleProbeConfig(
                    pretrain_seed=pre_seed,
                    smoke=True,
                    device="cpu",
                    rank_steps=10,
                    rank_batch_size=8,
                    swaps_per_set=4,
                ),
                seeds=(0,),
                repo=str(ROOT),
                revision=revision,
                setup=setup,
                inputs=(*dedup_corpora, *encoder_inputs),
                extras=("artifacts",),
                environment=env_vars,
                resources=PROBE_RESOURCES,
                max_hours=COLAB_LEASE_HOURS,
                max_usd=Decimal("0.75"),
                max_attempts=3,
            )
        )
    return jobs


def eval_jobs(state: ExperimentState | None = None) -> list[EvalJob]:
    """Stage 3: $0 local M4 Max MLX paired real-game swap scoring under 9-set champion."""
    del state
    hero = CheckpointPlayer(
        name="champion-hero",
        checkpoint=RL_CHECKPOINT,
        config={"allow_deck_repetition": True},
    )
    field = CheckpointPlayer(
        name="champion-field",
        checkpoint=RL_CHECKPOINT,
        config={"allow_deck_repetition": True},
    )
    jobs: list[EvalJob] = []
    for pop_idx, pop in enumerate(SWAP_SETS):
        seats: list[Seating[SwapDeal]] = []
        for swap_i in range(SWAPS_PER_SET):
            for opp_k in range(OPP_DEALS_PER_SWAP):
                opp_index = swap_i * 3 + opp_k + 1
                deal_seed = 792_000 + pop_idx * 100_000 + swap_i * 100 + opp_k
                for variant in ("base", "alt"):
                    seats.append(
                        Seating(
                            name=f"{pop.lower()}-swap-{swap_i:03d}-{variant}-opp-{opp_k:02d}",
                            players=(hero, field),
                            config=SwapDeal(
                                population=pop,
                                swap_index=swap_i,
                                variant=variant,
                                opp_index=opp_index,
                                deal_seed=deal_seed,
                                precision="bf16",
                            ),
                            games=1,
                            tags=(
                                f"swap-{pop.lower()}",
                                f"swap-{pop.lower()}-{swap_i:03d}",
                                f"swap-{pop.lower()}-{swap_i:03d}-{variant}",
                            ),
                        )
                    )
        jobs.append(
            EvalJob(
                play_batch=play_swap_batch,
                workers=1,
                tournament=Benchmark(
                    name=f"swap-games-{pop.lower()}",
                    environment=_swap_environment(pop),
                    seatings=tuple(seats),
                ),
                inputs=(corpus_input(pop),),
                max_hours=4.0,
                max_usd=Decimal("0.15"),
            )
        )
    return jobs


def report() -> Report:
    return Report(
        title="Card-JEPA vs frozen RL Scene and deck_stats across belief, swap ranking, and role coherence",
        verdict="rejected",
        summary=(
            "Offline Card-JEPA (deck-jepa and deck+dynamics-jepa) failed all three downstream probes "
            "despite non-collapsed 256D representations (eff_rank ~235). Compact 21D deck_stats+colored_sources "
            "closed 64.3% of the 4-fold E0 zero-shot gap vs 44.7% for scratch color-bridge (-0.131 to -0.191 nats/draw "
            "on every fold, improving basic-land IWAE) and led 72-swap real-game ranking (66.7%/68.3% ens, 70.6% unseen DFT), "
            "while frozen 9-set RL Scene encode_card_rules dominated unseen Standard/Cube role coherence (94.4% kNN-1, 88.2% Macro-F1). "
            "Card-file cross-attention tied dot-product across all representations and folds (~$4.24 total)."
        ),
        tier="experiment",
        tags=("belief", "card-jepa", "scene", "deck-ranking", "e0", "tla", "fdn", "dft"),
        revisit=(
            "Follow up with 21D deck_stats+colored_sources as the structured card encoder in OpponentDeckHypothesizer and test a low-rank/regularized hybrid with frozen-rl-scene",
            "Revisit JEPA only with millions of neural self-play trajectories and explicit functional/action-effect targets rather than deck co-occurrence",
        ),
        body=markdown_file("reports/card_jepa.md"),
        clock="fit_steps",
        evals=(),
        perf=(),
        ml=(
            Series(
                title="Card-JEPA pretraining loss",
                keys=(
                    "jepa/total_loss",
                    "jepa/deck_pred_loss",
                    "jepa/dyn_pred_loss",
                    "jepa/var_loss",
                    "jepa/cov_loss",
                ),
            ),
            Series(
                title="Card-JEPA cosine alignment & effective rank",
                keys=(
                    "jepa/deck_cos_sim",
                    "jepa/dyn_cos_sim",
                    "collapse/eff_rank_ratio",
                    "role_all/knn5_acc",
                ),
            ),
            Series(
                title="E0 held-out IWAE (TLA / FDN / VOW / FRA)",
                unit="nats/draw",
                keys=tuple(
                    f"eval/held_out_nats/{target}/{arm}"
                    for target in ("tla", "fdn", "vow", "fra")
                    for arm in (
                        "color-bridge",
                        "rl-scene-dot",
                        "rl-scene-xattn",
                        "deck-jepa-dot",
                        "deck-jepa-xattn",
                        "deck-dyn-jepa-dot",
                        "deck-dyn-jepa-xattn",
                    )
                ),
            ),
        ),
    )


def summarize(source: str, experiment: str = "card_jepa") -> None:
    """Aggregate completed E0, real-game swap, CardSetModel, and Role Coherence results."""
    from etude.eval.query import statsdb
    from etude.run import RunListing
    from etude.storage import storage_from_uri

    store = storage_from_uri(source)
    listing = RunListing.read(store, experiments=(experiment,))

    # 1. E0 summaries.
    e0_runs: dict[str, list[dict[str, dict[str, float]]]] = {}
    for run_name, folders in sorted(listing.folders.items()):
        key = folders[0] + "out/e0_summary.json"
        if key in listing.objects:
            target = run_name.split("-")[1]
            e0_runs.setdefault(target, []).append(json.loads(store.get(key)))
    if e0_runs:
        print("\n## Probe 1: E0 Cross-Set Deck Belief (Mean Across Seeds)")
        for target, runs in sorted(e0_runs.items()):
            print(f"\n### {target.upper()} ({len(runs)} seed(s))")
            print("| Arm | IWAE | Basic | Nonbasic | Gap Closed |")
            print("| --- | ---: | ---: | ---: | ---: |")
            for arm in E0_ARMS:
                iwae = float(np.mean([r[arm]["iwae"] for r in runs]))
                basic = float(np.mean([r[arm]["basic"] for r in runs]))
                nonbasic = float(np.mean([r[arm]["nonbasic"] for r in runs]))
                gap = float(np.mean([r[arm]["gap_closed"] for r in runs]))
                print(
                    f"| `{arm}` | {iwae:.4f} | {basic:.4f} | {nonbasic:.4f} | {100 * gap:.1f}% |"
                )

    # 2. Real-game swap win-rate deltas from Stage 3 evals (seat=0 always pilots hero_deck).
    win_deltas: dict[str, float] = {}
    with closing(statsdb(experiment, listing)) as db:
        rows = db.execute(
            """
            SELECT deck, AVG(score) AS mean_score, COUNT(*) AS n
            FROM plays
            WHERE valid AND seat = 0 AND deck LIKE '%-swap-%'
            GROUP BY deck
            """
        ).fetchall()
    by_swap_variant: dict[tuple[str, str], float] = {}
    for deck_name, mean_score, _ in rows:
        if mean_score is None or ":" not in str(deck_name):
            continue
        swap_id, variant = str(deck_name).rsplit(":", 1)
        by_swap_variant[(swap_id, variant)] = float(mean_score)
    swap_ids = sorted({sid for sid, _ in by_swap_variant})
    for sid in swap_ids:
        b = by_swap_variant.get((sid, "base"))
        a = by_swap_variant.get((sid, "alt"))
        if b is not None and a is not None:
            win_deltas[sid] = float(a - b)

    # 3. Probe 2 & Probe 3 from Stage 2b outputs.
    probe_payloads: list[dict[str, object]] = []
    for _, folders in sorted(listing.folders.items()):
        key = folders[0] + "out/swap_predictions.json"
        if key in listing.objects:
            probe_payloads.append(json.loads(store.get(key)))
    if probe_payloads:
        print(f"\n## Probe 3: Unseen Standard & Cube Role Coherence ({len(probe_payloads)} seed(s))")
        print("| Representation | Eff Rank | Std Min | Dead % | kNN-1 | kNN-5 | Macro-F1 | Silhouette |")
        print("| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |")
        for rep in REPRESENTATIONS:
            ms = [p["role_coherence"][rep] for p in probe_payloads if rep in p["role_coherence"]]
            if not ms:
                continue
            print(
                f"| `{rep}` | {np.mean([m['collapse/eff_rank'] for m in ms]):.1f} "
                f"| {np.mean([m['collapse/dim_std_min'] for m in ms]):.3f} "
                f"| {100 * np.mean([m['collapse/dead_dim_fraction'] for m in ms]):.1f}% "
                f"| {100 * np.mean([m['role_all/knn1_acc'] for m in ms]):.1f}% "
                f"| {100 * np.mean([m['role_all/knn5_acc'] for m in ms]):.1f}% "
                f"| {100 * np.mean([m['role_all/knn5_macro_f1'] for m in ms]):.1f}% "
                f"| {np.mean([m['role_all/cosine_silhouette'] for m in ms]):+.3f} |"
            )

        if win_deltas:
            print(f"\n## Probe 2: Real-Game One-Card-Swap Ranking ({len(win_deltas)} scored swaps)")
            swaps_meta = probe_payloads[0]["swaps"]
            matched_idx = [i for i, s in enumerate(swaps_meta) if s["swap_id"] in win_deltas]
            wd = np.array([win_deltas[swaps_meta[i]["swap_id"]] for i in matched_idx])
            on_mask = np.array([bool(swaps_meta[i]["on_color"]) for i in matched_idx])
            print("| Model | Sign Acc (All) | Sign Acc (On-Color) | Clear Margin Acc | Spearman ρ | Exp Win Gain |")
            print("| --- | ---: | ---: | ---: | ---: | ---: |")
            for rep in ("deck-stats+sources-mlp", *REPRESENTATIONS):
                preds = [
                    np.array([p["predictions"][rep][i] for i in matched_idx])
                    for p in probe_payloads
                    if rep in p["predictions"]
                ]
                if not preds:
                    continue
                mean_sd = np.mean(preds, axis=0)
                m_all = swap_ranking_metrics(mean_sd, wd)
                m_on = (
                    swap_ranking_metrics(mean_sd[on_mask], wd[on_mask])
                    if on_mask.any()
                    else m_all
                )
                print(
                    f"| `{rep}` | {100 * m_all['swap_sign_acc']:.1f}% "
                    f"| {100 * m_on['swap_sign_acc']:.1f}% "
                    f"| {100 * m_all['clear_swap_sign_acc']:.1f}% "
                    f"| {m_all['spearman_rho']:+.3f} "
                    f"| {100 * m_all['expected_win_gain']:+.2f} pp |"
                )


def run_local_smoke() -> None:
    """Bounded CPU end-to-end smoke of Stage 1, Stage 2a, Stage 2b, and Stage 3 swaps."""
    smoke_model = CardJepaConfig(
        width=32, heads=4, program_depth=1, mlp_mult=2, deck_depth=1, board_depth=1
    )
    with TemporaryDirectory(prefix="card-jepa-smoke-") as tmp:
        root = Path(tmp)
        deck_ckpt = run_pretrain(
            PretrainConfig(
                mode="deck-jepa",
                smoke=True,
                device="cpu",
                steps=4,
                batch_size=8,
                log_every=2,
                checkpoint_every=4,
                model=smoke_model,
            ),
            seed=79201,
            out=root / "jepa-deck",
        )
        dyn_ckpt = run_pretrain(
            PretrainConfig(
                mode="deck+dynamics-jepa",
                smoke=True,
                device="cpu",
                steps=4,
                batch_size=8,
                dynamics_games_per_set=2,
                log_every=2,
                checkpoint_every=4,
                model=smoke_model,
            ),
            seed=79201,
            out=root / "jepa-deck-dyn",
        )
        e0_summary = run_e0_probe(
            E0ProbeConfig(
                target="tla",
                optimizer_seed=0,
                pretrain_seed=79201,
                smoke=True,
                device="cpu",
                steps=6,
                perms=2,
            ),
            out=root / "e0-tla",
            deck_jepa_path=deck_ckpt,
            deck_dyn_jepa_path=dyn_ckpt,
        )
        assert set(e0_summary) == set(E0_ARMS)
        probe_out = run_rank_role_probe(
            RankRoleProbeConfig(
                pretrain_seed=79201,
                smoke=True,
                device="cpu",
                rank_steps=8,
                rank_batch_size=8,
                swaps_per_set=4,
            ),
            out=root / "probe-rank-role",
            deck_jepa_path=deck_ckpt,
            deck_dyn_jepa_path=dyn_ckpt,
        )
        assert len(probe_out["swaps"]) == 8
        print("\nCard-JEPA local CPU smoke passed cleanly.", flush=True)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--smoke", action="store_true", help="run bounded CPU smoke")
    parser.add_argument(
        "--summarize",
        action="store_true",
        help="summarize stored Stage 1/2/3 runs from --source",
    )
    parser.add_argument("--source", default="r2://manabot/jobs")
    parser.add_argument("--experiment", default="card_jepa")
    args = parser.parse_args()
    if args.smoke:
        run_local_smoke()
    elif args.summarize:
        summarize(args.source, args.experiment)
    else:
        parser.print_help()


if __name__ == "__main__":
    main()
