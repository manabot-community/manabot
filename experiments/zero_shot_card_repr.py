"""Zero-shot cross-set card representations for opponent deck belief.

Tests two sharp follow-up hypotheses on strictly held-out sets (`Colab ONLY`,
hard ceiling `<= $8.00` / `80 CU`, zero `MSH`):
1. Bitter-Lesson Purely Learned (`CatalogTokens` only, zero hand-crafted
   `deck_stats` / mana regexes, zero VICReg):
   - `wubrg-infonce-d32` & `wubrg-infonce-d64`: compact bottleneck encoders
     trained on 5 disjoint sets (`FIN, SPM, SOS, HOB, TMT`) with masked-deck
     legal-card-file InfoNCE and exact `5! = 120` WUBRG color-permutation
     augmentation.
   - `rl-init-wubrg-infonce-d32`: same `5!` WUBRG legal-card-file InfoNCE +
     `d=32` bottleneck initialized from `geo-fast u2500-ema`'s `BoardEncoder`
     with differential learning rates to preserve gameplay semantics.
2. Pragmatic Hybrid Baseline (MTG-792 Recommendation #4):
   - `hybrid-21d-rl-pca12`: 21D `deck_stats + colored_sources` concatenated
     with source-fit `PCA-12 + LayerNorm + Dropout(0.3)` of frozen RL Scene.
   - `hybrid-21d-rl-lin12`: 21D `deck_stats + colored_sources` concatenated
     with trainable `Linear(384->12) + LayerNorm + Dropout(0.3)` of RL Scene.
3. Matched Controls: `stats-21d` (`deck_stats + colored_sources`),
   `rl-scene-384d` (raw 384D frozen RL Scene), `rl-scene-pca16` (source-fit
   `PCA-16 + LayerNorm + Dropout(0.3)`), plus `format`, `color-bridge`, and
   `target-native` anchors.

Evaluated strictly zero-shot across 2 independent seeds on:
- 4-fold E0 cross-set deck belief (`FDN, VOW, FRA, TLA`, `4,171` held-out pools)
- Strictly unseen `DFT` zero-shot E0 (both full `DFT` held-out split and the
  deterministic first-100 slice matching `c6186e`)
- Unseen Standard (`DFT, EOE, TDM, ECL`) + Cube functional role clustering
  and effective-rank collapse diagnostics.

    uv run etude check experiments/zero_shot_card_repr.py
    uv run --extra artifacts python -m experiments.zero_shot_card_repr --smoke
    doppler run -p manabot -c prd -- uv run etude limit set zero_shot_card_repr --max-usd 8
    doppler run -p manabot -c prd -- uv run etude launch experiments/zero_shot_card_repr.py \\
      --revision COMMIT --rent colab-g4-s8 --source r2://manabot/jobs --quote
"""

from __future__ import annotations

import argparse
from collections.abc import Mapping, Sequence
from contextlib import nullcontext
from decimal import Decimal
from hashlib import sha256
import json
import math
import os
from pathlib import Path
from tempfile import TemporaryDirectory
from time import perf_counter
from typing import Literal

from etude import Resources
from etude.checkpoints import CheckpointRecord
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
from manabot.backends.torch.card_repr_infonce import (
    CardInfoNceSystem,
    FormatDeckBank,
    InfoNceConfig,
    ProjectionMode,
    build_format_deck_bank,
    create_external_card_hypothesizer_trainer,
    extract_frozen_rl_card_embeddings,
    load_infonce_encoder,
    load_rl_board_encoder,
    sample_masked_deck_batch,
    save_infonce_encoder,
)
from manabot.backends.torch.deck_hypothesis import OpponentDeckHypothesizer
from manabot.backends.torch.deck_hypothesis_fit import (
    BALANCE_WEIGHT,
    STATS_WEIGHT,
    train_steps,
)
from manabot.belief.card_repr_probes import (
    NUM_WUBRG_PERMS,
    PcaBasis,
    catalog_card_features,
    collapse_diagnostics,
    fit_pca_basis,
    project_pca,
    read_cube_staple_names,
    role_coherence_metrics,
    set_card_definitions,
    unseen_role_examples,
)
from manabot.belief.deck_belief import FormatCards, format_cards
from manabot.belief.deck_data import DeckExample, corpus_decks, validation_ids
from manabot.belief.deck_eval import paired_bootstrap_delta
from manabot.belief.deck_gameplay import GameTrajectory
from manabot.belief.deck_hypothesis import (
    ArchetypeSettings,
    DeckBeliefTraining,
    MemberFormat,
    member_format,
)
from manabot.data import load_manifest
from manabot.experiment.setup import machine_setup
from manabot.infra.files import atomic_json
from manabot.infra.identity import StrictModel
from manabot.policy.input import program_catalog
from manabot.pools import PoolCorpus, Population, corpus_relpath, salted_pool_ids
from manabot.recipes.limited_pools import corpus_input
import managym

ROOT = Path(__file__).resolve().parents[1]
CUBE_STAPLES_PATH = ROOT / ".lf/wave/coverage/targets/cube-staples.tsv"

# Strict zero-leakage set splits (zero MSH everywhere).
PRETRAIN_SETS: tuple[Population, ...] = ("FIN", "SPM", "SOS", "HOB", "TMT")
E0_SETS: tuple[Population, ...] = ("FDN", "VOW", "FRA", "TLA")
DFT_SET: Population = "DFT"
UNSEEN_STANDARD_SETS: tuple[Population, ...] = ("DFT", "EOE", "TDM", "ECL")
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

PRETRAIN_SEEDS: tuple[int, ...] = (93001, 93002)
E0_SEEDS: tuple[int, ...] = (0, 1)

# Colab ONLY: keep max_hours=11.9 on every Colab job to protect shared G4 leases.
COLAB_LEASE_HOURS = 11.9
PRETRAIN_RESOURCES = Resources(vram_gb=8, ram_gb=10, vcpus=2)
PROBE_RESOURCES = Resources(vram_gb=6, ram_gb=10, vcpus=2)

E0_COLOR_BRIDGE = ArchetypeSettings(color=True, bridge="color")
E0_TARGET_SET = Literal["fdn", "vow", "fra", "tla", "dft"]
STAGE1_JOBS: tuple[str, ...] = (
    "wubrg-infonce-d32",
    "wubrg-infonce-d64",
    "rl-init-wubrg-infonce-d32",
)

E0_ARMS: tuple[str, ...] = (
    "format",
    "color-bridge",
    "stats-21d",
    "rl-scene-384d",
    "rl-scene-pca16",
    "hybrid-21d-rl-pca12",
    "hybrid-21d-rl-lin12",
    "wubrg-infonce-d32",
    "wubrg-infonce-d64",
    "rl-init-wubrg-infonce-d32",
    "target-native",
)

# Completed Stage 1 checkpoints (revision `09b3c3e45cf8e45521c94f2a3e9a7a63f7f16898`).
# Maps `(job_name, seed)` -> `(run_name, file_relpath, sha256, size_bytes)`.
STAGE1_PINS: dict[tuple[str, int], tuple[str, str, str, int]] = {
    ("wubrg-infonce-d32", 93001): (
        "wubrg-infonce-d32@93001",
        "out/encoder.safetensors",
        "cd4adb3a59918d84e8a40234b3ca9562116cec8a2144b1f38b92fb02eb9541c3",
        18_905_032,
    ),
    ("wubrg-infonce-d32", 93002): (
        "wubrg-infonce-d32@93002",
        "out/encoder.safetensors",
        "aab517717aec41f5cf06a4fb3cc08602047b78100efba6b42c6b57c0bb00a40b",
        18_905_032,
    ),
    ("wubrg-infonce-d64", 93001): (
        "wubrg-infonce-d64@93001",
        "out/encoder.safetensors",
        "40a3008665004aa13c952f439a58563d3bdd4b9fb5582383941b0e83abed1ed4",
        18_938_184,
    ),
    ("wubrg-infonce-d64", 93002): (
        "wubrg-infonce-d64@93002",
        "out/encoder.safetensors",
        "05e2cfadf014d48e1c913fd31d1bfaaaa4bace3b07e7c9e0ab988348d7387dd5",
        18_938_184,
    ),
    ("rl-init-wubrg-infonce-d32", 93001): (
        "rl-init-wubrg-infonce-d32@93001",
        "out/encoder.safetensors",
        "83d3e285c04fcf9080474d76390f1e4290b12d588562a4d38020abb7d374741b",
        44_497_128,
    ),
    ("rl-init-wubrg-infonce-d32", 93002): (
        "rl-init-wubrg-infonce-d32@93002",
        "out/encoder.safetensors",
        "2a8c963c8758c67d841c7354635c3b73b0da7cb00364e2a566d46e309f273041",
        44_497_128,
    ),
}


# ---------------------------------------------------------------------------
# Configs


class PretrainConfig(StrictModel):
    """Stage 1: purely-learned `5!` WUBRG legal-card-file InfoNCE pretraining."""

    arm: Literal["wubrg-infonce-d32", "wubrg-infonce-d64", "rl-init-wubrg-infonce-d32"]
    smoke: bool = False
    device: str = "cuda"
    threads: int = Field(default=1, gt=0)
    steps: int = Field(default=6000, gt=0)
    sets_per_step: int = Field(default=2, gt=0)
    batch_size: int = Field(default=64, gt=0)
    lr: float = Field(default=1e-3, gt=0.0)
    backbone_lr: float | None = Field(default=None, gt=0.0)
    warmup_steps: int = Field(default=200, ge=0)
    weight_decay: float = Field(default=1e-2, ge=0.0)
    log_every: int = Field(default=250, gt=0)
    checkpoint_every: int = Field(default=2000, gt=0)
    model: InfoNceConfig = Field(default_factory=InfoNceConfig)


class E0ProbeConfig(StrictModel):
    """Stage 2: zero-shot 4-fold E0, strictly unseen `DFT` E0, and Probe 3 roles."""

    target: E0_TARGET_SET
    optimizer_seed: int = Field(default=0, ge=0)
    pretrain_seed: int = Field(default=93001, ge=0)
    smoke: bool = False
    device: str = "cuda"
    threads: int = Field(default=1, gt=0)
    steps: int = Field(default=3000, gt=0)
    perms: int = Field(default=8, gt=0)
    aux_dropout: float = Field(default=0.3, ge=0.0, lt=1.0)
    pca_hybrid_rank: int = Field(default=12, gt=0)
    pca_standalone_rank: int = Field(default=16, gt=0)

    @property
    def milestones(self) -> tuple[int, ...]:
        interval = 5 if self.smoke else 1000
        return (*range(interval, self.steps, interval), self.steps)


# ---------------------------------------------------------------------------
# Input staging & corpus helpers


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
    return ROOT / name


def _load_population(pop: Population, staged_inputs: str | None) -> e0.Population:
    manifest = load_manifest()
    rel = corpus_relpath(pop)
    input_name = f"{pop.lower()}_pools.json"
    path = Path(staged_inputs) / input_name if staged_inputs else ROOT / rel
    if not path.is_file() and staged_inputs:
        fallback = Path(staged_inputs) / corpus_input(pop).name
        if fallback.is_file():
            path = fallback
    data = path.read_bytes()
    entry = manifest.files[rel]
    if len(data) != entry.bytes or sha256(data).hexdigest() != entry.sha256:
        raise ValueError(
            f"{pop} deck corpus does not match experiments/data.manifest.json"
        )
    corpus = PoolCorpus.model_validate_json(data)
    cards = format_cards(managym.format.Limited.of_boosters([pop.lower()]))
    return e0.Population(cards, corpus_decks(corpus, "train"), corpus)


def _smoke_populations(sets: Sequence[str]) -> dict[str, e0.Population]:
    rng = np.random.default_rng(7)
    populations: dict[str, e0.Population] = {}
    basics = ("Plains", "Island", "Swamp", "Mountain", "Forest")
    for name in sets:
        cards = format_cards(managym.format.Limited.of_boosters([name]))
        table = catalog_card_features()[cards.columns]
        rows: list[DeckExample] = []
        for i in range(48):
            colors = rng.choice(5, size=2, replace=False)
            pips = table[:, :5]
            eligible = (pips[:, colors].sum(axis=1) == pips.sum(axis=1)) & (
                table[:, 5] == 0
            )
            pool_idx = np.flatnonzero(eligible)
            if len(pool_idx) < 23:
                pool_idx = np.flatnonzero(~cards.basics)
            spells = rng.choice(pool_idx, size=min(23, len(pool_idx)), replace=False)
            main = {cards.names[int(j)]: 1 for j in spells}
            main[basics[int(colors[0])]] = 9
            main[basics[int(colors[1])]] = 8
            rows.append(DeckExample(f"{name}-smoke-{i:03d}", main))
        populations[name] = e0.Population(cards, tuple(rows[:32]), tuple(rows[32:]))
    return populations


def _configure_threads(threads: int) -> None:
    os.environ["OMP_NUM_THREADS"] = str(threads)
    os.environ["MKL_NUM_THREADS"] = str(threads)
    torch.set_num_threads(threads)


def _check_stop(tracker: TrainingRun | None) -> None:
    if tracker is not None and tracker.should_stop:
        raise Stopped("stop requested")


def _cosine_lr_multiplier(step: int, total_steps: int, warmup_steps: int) -> float:
    if warmup_steps > 0 and step < warmup_steps:
        return float(step + 1) / float(warmup_steps)
    denom = max(1, total_steps - warmup_steps)
    progress = min(1.0, max(0.0, float(step - warmup_steps) / float(denom)))
    return 0.05 + 0.95 * 0.5 * (1.0 + math.cos(math.pi * progress))


# ---------------------------------------------------------------------------
# Probe 3 helper (281 unseen Standard + Cube role coherence & collapse)


def _eval_role_probe(
    embeddings_by_name: Mapping[str, np.ndarray],
    labels: Sequence[str],
    sources: Sequence[str],
) -> dict[str, dict[str, float]]:
    out: dict[str, dict[str, float]] = {}
    std_idx = [i for i, src in enumerate(sources) if src in ("standard", "both")]
    cube_idx = [i for i, src in enumerate(sources) if src in ("cube", "both")]
    std_labels = [labels[i] for i in std_idx]
    cube_labels = [labels[i] for i in cube_idx]

    for name, emb in embeddings_by_name.items():
        row: dict[str, float] = {}
        row.update({f"collapse/{k}": v for k, v in collapse_diagnostics(emb).items()})
        row.update(
            {f"role_all/{k}": v for k, v in role_coherence_metrics(emb, labels).items()}
        )
        if len(std_idx) >= 5 and len(set(std_labels)) >= 2:
            row.update(
                {
                    f"role_std/{k}": v
                    for k, v in role_coherence_metrics(emb[std_idx], std_labels).items()
                }
            )
        if len(cube_idx) >= 5 and len(set(cube_labels)) >= 2:
            row.update(
                {
                    f"role_cube/{k}": v
                    for k, v in role_coherence_metrics(
                        emb[cube_idx], cube_labels
                    ).items()
                }
            )
        out[name] = row
    return out


# ---------------------------------------------------------------------------
# Stage 1: Purely-learned 5! WUBRG Legal-Card-File InfoNCE Pretraining


def run_pretrain(
    config: PretrainConfig,
    seed: int,
    out_dir: Path,
    tracker: TrainingRun | None = None,
) -> Path:
    _configure_threads(config.threads)
    device = torch.device(config.device)
    use_bf16 = device.type == "cuda"
    rng = np.random.default_rng(seed)
    torch.manual_seed(seed)
    if device.type == "cuda":
        torch.cuda.manual_seed_all(seed)

    staged = os.environ.get("ETUDE_INPUTS_DIR")
    catalog = program_catalog()
    banks: list[FormatDeckBank] = []
    if config.smoke:
        pops = _smoke_populations([p.lower() for p in PRETRAIN_SETS[:2]])
        for name, pop in pops.items():
            banks.append(
                build_format_deck_bank(name, pop.cards, pop.train, catalog, device)
            )
    else:
        for pop_code in PRETRAIN_SETS:
            pop = _load_population(pop_code, staged)
            banks.append(
                build_format_deck_bank(
                    pop_code.lower(), pop.cards, pop.train, catalog, device
                )
            )

    model_cfg = config.model
    rl_board = None
    if model_cfg.rl_init and not config.smoke:
        rl_path = _input_file("rl_scene.safetensors")
        if rl_path.is_file():
            rl_board = load_rl_board_encoder(rl_path, device=device)
            model_cfg = model_cfg.model_copy(
                update={
                    "width": rl_board.config.width,
                    "heads": rl_board.config.heads,
                    "program_depth": rl_board.config.program_depth,
                    "backbone": rl_board.config.backbone,
                }
            )
        else:
            raise FileNotFoundError(
                f"rl_init=True requires rl_scene.safetensors at {rl_path}"
            )

    system = CardInfoNceSystem(model_cfg, catalog=catalog).to(device)
    if rl_board is not None:
        system.encoder.init_from_board_encoder(rl_board)
        del rl_board

    backbone_lr = config.backbone_lr if config.backbone_lr is not None else config.lr
    head_params = [
        *system.encoder.head_parameters(),
        *system.context.parameters(),
        system.log_logit_scale,
    ]
    param_groups = [
        {"params": system.encoder.backbone_parameters(), "lr": backbone_lr},
        {"params": head_params, "lr": config.lr},
    ]
    optimizer = torch.optim.AdamW(param_groups, weight_decay=config.weight_decay)

    # Diagnostic Probe 3 examples (logged only, never used for training or selection).
    cube_names = read_cube_staple_names(CUBE_STAPLES_PATH)
    role_examples = unseen_role_examples(
        excluded_sets=PROBE3_EXCLUDED_SETS,
        standard_sets=UNSEEN_STANDARD_SETS,
        cube_names=cube_names,
    )
    if config.smoke:
        role_examples = role_examples[:32]
    role_defs = [ex.card_def_id for ex in role_examples]
    role_labels = [ex.role for ex in role_examples]
    role_sources = [ex.source for ex in role_examples]

    ckpt_path = out_dir / "encoder.safetensors"
    started = perf_counter()
    running: dict[str, list[float]] = {
        "infonce/loss": [],
        "infonce/basic_loss": [],
        "infonce/nonbasic_loss": [],
        "infonce/logit_scale": [],
        "infonce/top10_recall": [],
    }

    for step in range(1, config.steps + 1):
        _check_stop(tracker)
        mult = _cosine_lr_multiplier(step - 1, config.steps, config.warmup_steps)
        optimizer.param_groups[0]["lr"] = backbone_lr * mult
        optimizer.param_groups[1]["lr"] = config.lr * mult

        system.train()
        optimizer.zero_grad(set_to_none=True)
        amp_ctx = (
            torch.amp.autocast("cuda", dtype=torch.bfloat16)
            if use_bf16
            else nullcontext()
        )
        n_draws = config.sets_per_step
        chosen_banks = rng.choice(
            len(banks), size=n_draws, replace=(n_draws > len(banks))
        )
        step_metrics: dict[str, float] = {k: 0.0 for k in running}
        for b_idx in chosen_banks.tolist():
            bank = banks[b_idx]
            perm_id = (
                int(rng.integers(0, NUM_WUBRG_PERMS)) if model_cfg.wubrg_symmetry else 0
            )
            batch = sample_masked_deck_batch(
                bank.decks,
                rng,
                batch_size=config.batch_size,
                mask_min_frac=model_cfg.mask_min_frac,
                mask_max_frac=model_cfg.mask_max_frac,
            )
            with amp_ctx:
                loss, m = system.forward_loss(bank, batch, perm_id=perm_id)
                scaled_loss = loss / float(n_draws)
            scaled_loss.backward()
            for k, v in m.items():
                step_metrics[k] += v / float(n_draws)

        grad_norm = float(nn.utils.clip_grad_norm_(system.parameters(), 2.0).item())
        optimizer.step()

        for k, v in step_metrics.items():
            running[k].append(v)

        is_final = step == config.steps
        if step % config.log_every == 0 or is_final:
            log_row: dict[str, float] = {
                k: float(np.mean(vals)) for k, vals in running.items() if vals
            }
            for vals in running.values():
                vals.clear()
            log_row["train/grad_norm"] = grad_norm
            log_row["train/lr_head"] = float(optimizer.param_groups[1]["lr"])
            log_row["train/lr_backbone"] = float(optimizer.param_groups[0]["lr"])
            log_row["time/elapsed_s"] = perf_counter() - started

            if is_final or step % config.checkpoint_every == 0:
                embs = system.encoder.encode_definitions(role_defs, perm_id=0)
                probe = _eval_role_probe({"enc": embs}, role_labels, role_sources)[
                    "enc"
                ]
                log_row.update(probe)

            if tracker is not None:
                tracker.log(log_row, fit_steps=step)
            print(
                f"[{config.arm}@{seed}] step {step}/{config.steps} "
                f"loss={log_row['infonce/loss']:.4f} "
                f"basic={log_row['infonce/basic_loss']:.3f} "
                f"nonbasic={log_row['infonce/nonbasic_loss']:.3f} "
                f"scale={log_row['infonce/logit_scale']:.2f} "
                f"top10={log_row['infonce/top10_recall']:.3f}"
                + (
                    f" eff_rank={log_row['collapse/eff_rank']:.1f} "
                    f"role_f1={log_row['role_all/knn5_macro_f1']:.3f}"
                    if "role_all/knn5_macro_f1" in log_row
                    else ""
                ),
                flush=True,
            )

        if step % config.checkpoint_every == 0 or is_final:
            save_infonce_encoder(
                system.encoder,
                ckpt_path,
                extra={
                    "arm": config.arm,
                    "seed": seed,
                    "step": step,
                    "pretrain_sets": list(PRETRAIN_SETS),
                },
            )
            if tracker is not None and is_final:
                tracker.checkpoint(
                    ckpt_path,
                    {"fit_steps": step},
                    role="encoder",
                    tags=(config.arm, f"step-{step}"),
                )

    return ckpt_path


def train_pretrain(config: PretrainConfig) -> None:
    with track(clocks=("fit_steps",), config=config, strict=True) as tracker:
        run_pretrain(config, tracker.seed, tracker.out, tracker)


# ---------------------------------------------------------------------------
# Stage 2: Zero-Shot E0 (4 Folds) + Strictly Unseen DFT E0 + Probe 3 Roles


def _fit_source_pca_bases(
    rl_path: Path | None,
    *,
    device: str,
    smoke: bool,
    hybrid_rank: int,
    standalone_rank: int,
) -> tuple[PcaBasis, PcaBasis]:
    """Fit PCA bases strictly on the 5 disjoint `PRETRAIN_SETS` (zero target leakage)."""
    source_defs = set_card_definitions(PRETRAIN_SETS[:2] if smoke else PRETRAIN_SETS)
    if rl_path is not None and rl_path.is_file():
        source_rl = extract_frozen_rl_card_embeddings(
            rl_path, source_defs, device=device
        )
    else:
        rng = np.random.default_rng(19)
        source_rl = rng.normal(size=(len(source_defs), 32)).astype(np.float32)
    return (
        fit_pca_basis(source_rl, hybrid_rank),
        fit_pca_basis(source_rl, standalone_rank),
    )


def _extract_tables_for_defs(
    defs: Sequence[int],
    *,
    rl_path: Path | None,
    infonce_paths: Mapping[str, Path | None],
    pca_hybrid: PcaBasis,
    pca_standalone: PcaBasis,
    device: str,
    smoke: bool,
) -> dict[str, np.ndarray]:
    def_tuple = tuple(int(d) for d in defs)
    tables: dict[str, np.ndarray] = {
        "stats-21d": catalog_card_features()[
            np.asarray(def_tuple, dtype=np.int64)
        ].copy()
    }
    if rl_path is not None and rl_path.is_file():
        rl_emb = extract_frozen_rl_card_embeddings(rl_path, def_tuple, device=device)
    elif smoke:
        rng = np.random.default_rng(29)
        rl_emb = rng.normal(size=(len(def_tuple), 32)).astype(np.float32)
    else:
        raise FileNotFoundError(f"missing rl_scene.safetensors: {rl_path}")

    tables["rl-scene-384d"] = rl_emb
    tables["rl-scene-pca12"] = project_pca(rl_emb, pca_hybrid)
    tables["rl-scene-pca16"] = project_pca(rl_emb, pca_standalone)

    for arm_name, fallback_seed, dim in (
        ("wubrg-infonce-d32", 31, 32),
        ("wubrg-infonce-d64", 37, 64),
        ("rl-init-wubrg-infonce-d32", 41, 32),
    ):
        path = infonce_paths.get(arm_name)
        if path is not None and path.is_file():
            enc, _ = load_infonce_encoder(path, device=device)
            tables[arm_name] = enc.encode_definitions(def_tuple, perm_id=0)
            del enc
        elif smoke:
            rng = np.random.default_rng(fallback_seed)
            tables[arm_name] = rng.normal(size=(len(def_tuple), dim)).astype(np.float32)
        else:
            raise FileNotFoundError(
                f"missing Stage 1 checkpoint for {arm_name}: {path}"
            )
    return tables


def _ln_numpy(x: np.ndarray) -> np.ndarray:
    x64 = x.astype(np.float64)
    mean = x64.mean(axis=-1, keepdims=True)
    var = ((x64 - mean) ** 2).mean(axis=-1, keepdims=True)
    return ((x64 - mean) / np.sqrt(var + 1e-5)).astype(np.float32)


def _fit_arm_model(
    arm: str,
    cards: FormatCards,
    train_decks: dict[str, tuple[DeckExample, ...]],
    *,
    members: Sequence[MemberFormat],
    source_mean: np.ndarray,
    unseen_member: int | None,
    rep_tables: Mapping[str, np.ndarray],
    config: E0ProbeConfig,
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
        mode: ProjectionMode = "single"
        aux_emb: np.ndarray | None = None
        feat_drop = 0.0
        if arm == "rl-scene-pca16":
            ext_emb = rep_tables["rl-scene-pca16"]
            feat_drop = config.aux_dropout
        elif arm == "hybrid-21d-rl-pca12":
            ext_emb = rep_tables["stats-21d"]
            aux_emb = rep_tables["rl-scene-pca12"]
            mode = "hybrid_pca"
        elif arm == "hybrid-21d-rl-lin12":
            ext_emb = rep_tables["stats-21d"]
            aux_emb = rep_tables["rl-scene-384d"]
            mode = "hybrid_linear"
        else:
            ext_emb = rep_tables[arm]

        trainer = create_external_card_hypothesizer_trainer(
            fit_cfg,
            ext_emb,
            aux_embeddings=aux_emb,
            projection_mode=mode,
            aux_rank=config.pca_hybrid_rank,
            feat_dropout=feat_drop,
            aux_dropout=config.aux_dropout,
            seed=config.optimizer_seed,
            device=config.device,
            fmt=cards.format,
            members=members,
            archetypes=archetypes,
        )
        head = trainer.model.archetype_head
        if head is not None and head.macro_mean is not None:
            head.macro_mean.copy_(torch.from_numpy(source_mean[e0.MACRO_START :]))
        for m_idx, member in enumerate(members):
            examples = train_decks[member.name]
            if not examples:
                continue
            counts = np.stack(
                [cards.counts(row.main) for row in examples], dtype=np.int32
            )
            trainer.model.record_decks(counts, member=m_idx)
            for row, deck_vec in zip(examples, counts, strict=True):
                trainer.buffer.append(
                    GameTrajectory(row.pool_id, (deck_vec, deck_vec), (), m_idx)
                )
        if unseen_member is not None:
            assert trainer.model.seen_total_copies[unseen_member].item() == 0, (
                "zero-shot target member must have 0 training copies"
            )

    return trainer, 0


def _dft_fold_splits(
    populations: Mapping[str, e0.Population], *, smoke: bool
) -> tuple[dict[str, tuple[DeckExample, ...]], dict[str, tuple[DeckExample, ...]]]:
    """Fit/dev splits for strictly unseen `DFT`: source dev only, zero `DFT` overlap."""
    fit: dict[str, tuple[DeckExample, ...]] = {}
    dev: dict[str, tuple[DeckExample, ...]] = {}
    for name, pop in populations.items():
        ids = [row.pool_id for row in pop.train]
        if name == "tla":
            reserved = salted_pool_ids(
                ids, 6 if smoke else 900, salt="e0-tla-train-dev-v1"
            )
        else:
            reserved = validation_ids(ids)
        fit[name] = tuple(row for row in pop.train if row.pool_id not in reserved)
        if reserved:
            dev[name] = tuple(row for row in pop.train if row.pool_id in reserved)
    return fit, dev


def _summarize_contrasts(
    rows: Mapping[int, e0.RevealRows],
    arm_scores: Mapping[str, object],
    *,
    baselines: Sequence[str] = ("format", "color-bridge", "stats-21d"),
) -> list[dict[str, object]]:
    remaining = np.stack([r.remaining for r in rows.values()])
    nonbasic = np.stack([r.remaining - r.basic_draws for r in rows.values()])
    basic = np.stack([r.basic_draws for r in rows.values()])
    ids = rows[0].pool_ids * len(rows)

    out: list[dict[str, object]] = []
    gap_den = None
    if "format" in arm_scores and "target-native" in arm_scores:
        gap_den = float(
            (arm_scores["format"].iwae_nll - arm_scores["target-native"].iwae_nll).sum()  # type: ignore[attr-defined]
            / remaining.sum()
        )
    nb_gap_den = None
    if "format" in arm_scores and "target-native" in arm_scores and nonbasic.sum() > 0:
        nb_gap_den = float(
            (
                arm_scores["format"].iwae_draws.nonbasic  # type: ignore[attr-defined]
                - arm_scores["target-native"].iwae_draws.nonbasic  # type: ignore[attr-defined]
            ).sum()
            / nonbasic.sum()
        )

    for baseline in baselines:
        if baseline not in arm_scores:
            continue
        base_s = arm_scores[baseline]
        for arm, cand_s in arm_scores.items():
            if arm == baseline:
                continue
            diff = (cand_s.iwae_nll - base_s.iwae_nll).ravel()  # type: ignore[attr-defined]
            delta = paired_bootstrap_delta(diff, remaining.ravel(), ids)
            nb_diff = (cand_s.iwae_draws.nonbasic - base_s.iwae_draws.nonbasic).ravel()  # type: ignore[attr-defined]
            nb_delta = paired_bootstrap_delta(nb_diff, nonbasic.ravel(), ids)
            b_diff = (cand_s.iwae_draws.basic - base_s.iwae_draws.basic).ravel()  # type: ignore[attr-defined]
            b_delta = paired_bootstrap_delta(b_diff, basic.ravel(), ids)
            row: dict[str, object] = {
                "arm": arm,
                "baseline": baseline,
                "delta_iwae": delta.nats_per_draw,
                "ci95_low": delta.ci95[0],
                "ci95_high": delta.ci95[1],
                "delta_basic": b_delta.nats_per_draw,
                "basic_ci95_low": b_delta.ci95[0],
                "basic_ci95_high": b_delta.ci95[1],
                "delta_nonbasic": nb_delta.nats_per_draw,
                "nonbasic_ci95_low": nb_delta.ci95[0],
                "nonbasic_ci95_high": nb_delta.ci95[1],
            }
            if baseline == "format" and gap_den and gap_den > 0:
                row["gap_closed"] = float(-delta.nats_per_draw / gap_den)
            if baseline == "format" and nb_gap_den and nb_gap_den > 0:
                row["nonbasic_gap_closed"] = float(-nb_delta.nats_per_draw / nb_gap_den)
            out.append(row)
    return out


def _slice_ordered_scores(score, limit: int):
    from manabot.backends.torch.deck_hypothesis import DrawLossSplit, OrderedDeckScores

    return OrderedDeckScores(
        score.rb_nll[:, :limit],
        score.iwae_nll[:, :limit],
        DrawLossSplit(
            score.iwae_draws.basic[:, :limit],
            score.iwae_draws.nonbasic[:, :limit],
        ),
        score.order_kl[:, :limit],
        DrawLossSplit(
            score.first_draw.basic[:, :limit],
            score.first_draw.nonbasic[:, :limit],
        ),
    )


def _slice_reveal_rows(
    rows: Mapping[int, e0.RevealRows], limit: int
) -> dict[int, e0.RevealRows]:
    return {
        k: e0.RevealRows(
            row.pool_ids[:limit],
            row.pairs[:limit],
            row.known[:limit],
            row.residual[:limit],
            row.remaining[:limit],
            row.basic_draws[:limit],
        )
        for k, row in rows.items()
    }


def run_e0_probe(
    config: E0ProbeConfig,
    out_dir: Path,
    tracker: TrainingRun | None = None,
    *,
    encoder_overrides: Mapping[str, Path | None] | None = None,
) -> dict[str, object]:
    """Run one zero-shot fold (`fdn/vow/fra/tla` or strictly unseen `dft`) + Probe 3."""
    _configure_threads(config.threads)
    staged = os.environ.get("ETUDE_INPUTS_DIR")
    target = config.target
    is_dft = target == "dft"
    fold_sets: tuple[Population, ...] = (*E0_SETS, DFT_SET) if is_dft else E0_SETS
    fold_names = tuple(p.lower() for p in fold_sets)

    if config.smoke:
        populations = _smoke_populations(fold_names)
    else:
        populations = {pop.lower(): _load_population(pop, staged) for pop in fold_sets}

    if is_dft:
        fit, dev = _dft_fold_splits(populations, smoke=config.smoke)
        dev_panels = e0.development_examples(dev, "dft")
        sources = tuple(p.lower() for p in E0_SETS)
    else:
        fit, dev = e0.fold_splits(populations, target, smoke=config.smoke)
        dev_panels = e0.development_examples(dev, target)
        sources = tuple(s for s in fold_names if s != target)

    union_fmt = managym.format.Limited.of_boosters(list(fold_names))
    union_cards = format_cards(union_fmt)
    member_names = (*sources, target)
    members = tuple(
        member_format(name, managym.format.Limited.of_boosters([name]))
        for name in member_names
    )
    target_member = len(sources)
    union_train = {
        name: (fit[name] if name in sources else ()) for name in member_names
    }
    source_mean = e0.source_profile(populations, union_train)

    rl_path = None if config.smoke else _input_file("rl_scene.safetensors")
    infonce_paths: dict[str, Path | None] = {
        "wubrg-infonce-d32": _input_file("wubrg_infonce_d32.safetensors"),
        "wubrg-infonce-d64": _input_file("wubrg_infonce_d64.safetensors"),
        "rl-init-wubrg-infonce-d32": _input_file(
            "rl_init_wubrg_infonce_d32.safetensors"
        ),
    }
    if encoder_overrides:
        infonce_paths.update(encoder_overrides)

    rl_file = rl_path if (rl_path is not None and rl_path.is_file()) else None
    pca_hybrid, pca_standalone = _fit_source_pca_bases(
        rl_file,
        device=config.device,
        smoke=config.smoke,
        hybrid_rank=config.pca_hybrid_rank,
        standalone_rank=config.pca_standalone_rank,
    )
    rep_tables = _extract_tables_for_defs(
        [int(c) for c in union_cards.columns],
        rl_path=rl_file,
        infonce_paths=infonce_paths,
        pca_hybrid=pca_hybrid,
        pca_standalone=pca_standalone,
        device=config.device,
        smoke=config.smoke,
    )

    # Development selection panels (zero target data for rotation folds and DFT!).
    dev_sets = (target,) if target == "tla" else sources
    dev_rows = {
        name: e0.reveal_rows(dev_panels[name], populations[name].cards)
        for name in dev_sets
        if name in dev_panels
    }
    native_dev_rows = (
        e0.reveal_rows(dev_panels[target], populations[target].cards)
        if target in dev_panels
        else {}
    )
    held_examples = populations[target].held_out()
    if config.smoke:
        held_examples = held_examples[:8]
    held_rows = e0.reveal_rows(held_examples, populations[target].cards)
    dev_perms = 2 if config.smoke else 4

    arm_scores: dict[str, object] = {}
    selected_steps: dict[str, int] = {}
    progress = 0

    for arm in E0_ARMS:
        _check_stop(tracker)
        is_native = arm == "target-native"
        cards = populations[target].cards if is_native else union_cards
        train_map = {target: fit[target]} if is_native else union_train
        trainer, _ = _fit_arm_model(
            arm,
            cards,
            train_map,
            members=() if is_native else members,
            source_mean=source_mean,
            unseen_member=None if is_native else target_member,
            rep_tables=rep_tables,
            config=config,
        )
        scheduler = torch.optim.lr_scheduler.CosineAnnealingLR(
            trainer.optimizer, T_max=config.steps, eta_min=1e-4
        )
        supervised = arm not in ("format", "target-native")
        best_loss = float("inf")
        best_step = config.steps
        best_state: dict[str, torch.Tensor] | None = None
        last_step = 0

        for milestone in config.milestones:
            while last_step < milestone:
                _check_stop(tracker)
                chunk = min(200, milestone - last_step)
                train_steps(
                    trainer,
                    steps=chunk,
                    balance_weight=BALANCE_WEIGHT if supervised else 0.0,
                    stats_weight=STATS_WEIGHT if supervised else 0.0,
                    balance_members=not is_native,
                    scheduler=scheduler,
                )
                last_step += chunk
                progress += chunk

            if is_native:
                eval_sets = (target,) if target in native_dev_rows else ()
                eval_rows_map = native_dev_rows
            else:
                eval_sets = tuple(dev_rows)
                eval_rows_map = dev_rows

            if eval_sets:
                losses = []
                for name in eval_sets:
                    m_idx = None if is_native else member_names.index(name)
                    s = e0.score_model(
                        trainer.model,
                        eval_rows_map[name],
                        populations[name].cards,
                        perms=dev_perms,
                        member_index=m_idx,
                    )
                    rem = np.stack([r.remaining for r in eval_rows_map[name].values()])
                    losses.append(float(s.iwae_nll.sum() / max(int(rem.sum()), 1)))
                dev_iwae = float(np.mean(losses))
            else:
                dev_iwae = trainer.last_loss

            if dev_iwae < best_loss:
                best_loss = dev_iwae
                best_step = milestone
                best_state = {
                    k: v.detach().cpu().clone()
                    for k, v in trainer.model.state_dict().items()
                }

        if best_state is not None:
            trainer.model.load_state_dict(best_state)
        selected_steps[arm] = best_step

        scores = e0.score_model(
            trainer.model,
            held_rows,
            populations[target].cards,
            perms=config.perms,
            member_index=None if is_native else target_member,
        )
        arm_scores[arm] = scores
        arm_dir = out_dir / "held-out" / target / arm
        arm_dir.mkdir(parents=True, exist_ok=True)
        e0.record_scores(
            arm_dir / f"seed-{config.optimizer_seed}.npz", held_rows, scores
        )
        pooled = e0.readout(scores, held_rows)[-1]
        print(
            f"[{target.upper()} s{config.optimizer_seed}] {arm:<26} "
            f"step={best_step:4d} IWAE={pooled['iwae_nats_per_draw']:.4f} "
            f"basic={pooled['basic_nats_per_basic']:.4f} "
            f"nonbasic={pooled['nonbasic_nats_per_nonbasic']:.4f}",
            flush=True,
        )
        if tracker is not None:
            tracker.log(
                {
                    f"e0/{arm}/iwae": float(pooled["iwae_nats_per_draw"]),  # type: ignore[arg-type]
                    f"e0/{arm}/basic": float(pooled["basic_nats_per_basic"]),  # type: ignore[arg-type]
                    f"e0/{arm}/nonbasic": float(pooled["nonbasic_nats_per_nonbasic"]),  # type: ignore[arg-type]
                    f"e0/{arm}/selected_step": float(best_step),
                },
                fit_steps=progress,
            )

    summary_rows: dict[str, list[dict[str, object]]] = {
        arm: e0.readout(arm_scores[arm], held_rows)
        for arm in E0_ARMS  # type: ignore[arg-type]
    }
    contrasts = _summarize_contrasts(held_rows, arm_scores)

    result: dict[str, object] = {
        "target": target,
        "optimizer_seed": config.optimizer_seed,
        "pretrain_seed": config.pretrain_seed,
        "pools": len(held_examples),
        "selected_steps": selected_steps,
        "pca_hybrid_var_ratio": pca_hybrid.explained_variance_ratio,
        "pca_standalone_var_ratio": pca_standalone.explained_variance_ratio,
        "readout": summary_rows,
        "contrasts": contrasts,
    }

    # On strictly unseen DFT, also record the exact first-100 slice (`c6186e` parity)
    # and run the full Probe 3 (unseen Standard + Cube role coherence & collapse).
    if is_dft:
        if len(held_examples) >= 100:
            dft100_rows = _slice_reveal_rows(held_rows, 100)
            dft100_scores = {
                arm: _slice_ordered_scores(arm_scores[arm], 100) for arm in E0_ARMS
            }
            result["dft100_readout"] = {
                arm: e0.readout(dft100_scores[arm], dft100_rows) for arm in E0_ARMS
            }
            result["dft100_contrasts"] = _summarize_contrasts(
                dft100_rows, dft100_scores
            )

        cube_names = read_cube_staple_names(CUBE_STAPLES_PATH)
        role_examples = unseen_role_examples(
            excluded_sets=PROBE3_EXCLUDED_SETS,
            standard_sets=UNSEEN_STANDARD_SETS,
            cube_names=cube_names,
        )
        if config.smoke:
            role_examples = role_examples[:32]
        role_defs = [ex.card_def_id for ex in role_examples]
        role_labels = [ex.role for ex in role_examples]
        role_sources = [ex.source for ex in role_examples]
        role_tables = _extract_tables_for_defs(
            role_defs,
            rl_path=rl_file,
            infonce_paths=infonce_paths,
            pca_hybrid=pca_hybrid,
            pca_standalone=pca_standalone,
            device=config.device,
            smoke=config.smoke,
        )
        # Hybrid 21D + PCA-12 combined feature space for Probe 3 visibility.
        role_tables["hybrid-21d-rl-pca12"] = np.concatenate(
            (
                _ln_numpy(role_tables["stats-21d"]),
                _ln_numpy(role_tables["rl-scene-pca12"]),
            ),
            axis=-1,
        )
        probe3 = _eval_role_probe(
            {
                k: role_tables[k]
                for k in (
                    "stats-21d",
                    "rl-scene-384d",
                    "rl-scene-pca16",
                    "hybrid-21d-rl-pca12",
                    "wubrg-infonce-d32",
                    "wubrg-infonce-d64",
                    "rl-init-wubrg-infonce-d32",
                )
            },
            role_labels,
            role_sources,
        )
        result["role_probe"] = probe3
        atomic_json(out_dir / "role_probe.json", probe3)
        if tracker is not None:
            flat_role = {
                f"role/{rep}/{k.split('/')[-1]}": float(v)
                for rep, metrics in probe3.items()
                for k, v in metrics.items()
                if k
                in (
                    "role_all/knn5_macro_f1",
                    "role_all/knn1_acc",
                    "role_all/cosine_silhouette",
                    "collapse/eff_rank",
                )
            }
            tracker.log(flat_role, fit_steps=progress + 1)

    atomic_json(out_dir / f"summary-{target}-s{config.optimizer_seed}.json", result)
    return result


def train_e0_probe(config: E0ProbeConfig) -> None:
    with track(clocks=("fit_steps",), config=config, strict=True) as tracker:
        run_e0_probe(config, tracker.out, tracker)


# ---------------------------------------------------------------------------
# Etude Experiment Declaration (`training_jobs`, `eval_jobs`, `report`)


def _finished_stage1_checkpoints(
    state: ExperimentState | None,
) -> dict[tuple[str, int], CheckpointRecord]:
    found: dict[tuple[str, int], CheckpointRecord] = {}
    for (job, seed), (run, file, digest, size_bytes) in STAGE1_PINS.items():
        found[(job, seed)] = CheckpointRecord(
            experiment="zero_shot_card_repr",
            run=run,
            ordinal=1,
            role="encoder",
            file=file,
            at={"fit_steps": 6000.0},
            artifact=ArtifactRef(
                uri=f"r2://manabot/jobs/zero_shot_card_repr/{run}/{file}",
                sha256=digest,
                size_bytes=size_bytes,
            ),
        )
    if state is not None:
        for run in state.runs:
            if run.launch in STAGE1_JOBS and run.final is not None:
                found[(run.launch, int(run.seed))] = run.final
    return found


def training_jobs(
    state: ExperimentState | None = None,
    revision: str | None = None,
) -> list[TrainingJob]:
    """Stage 1 `5!` WUBRG InfoNCE pretraining + Stage 2 zero-shot E0 / DFT / Role probes."""
    pretrain_inputs = tuple(
        corpus_input(pop).model_copy(update={"name": f"{pop.lower()}_pools.json"})
        for pop in PRETRAIN_SETS
    )
    e0_inputs = tuple(
        corpus_input(pop).model_copy(update={"name": f"{pop.lower()}_pools.json"})
        for pop in E0_SETS
    )
    dft_input = corpus_input(DFT_SET).model_copy(update={"name": "dft_pools.json"})
    rl_in = _rl_scene_input()
    env_vars = (
        Variable(name="OMP_NUM_THREADS", value="1"),
        Variable(name="MKL_NUM_THREADS", value="1"),
    )
    setup = machine_setup(" --extra artifacts")

    smoke_d32 = InfoNceConfig(
        width=32,
        heads=4,
        program_depth=1,
        bottleneck_dim=16,
        ctx_width=32,
        ctx_heads=4,
        ctx_depth=1,
    )
    smoke_d64 = InfoNceConfig(
        width=32,
        heads=4,
        program_depth=1,
        bottleneck_dim=24,
        ctx_width=32,
        ctx_heads=4,
        ctx_depth=1,
    )
    smoke_rl = InfoNceConfig(
        width=32,
        heads=4,
        program_depth=1,
        bottleneck_dim=16,
        ctx_width=32,
        ctx_heads=4,
        ctx_depth=1,
        rl_init=True,
    )

    jobs: list[TrainingJob] = [
        TrainingJob(
            name="wubrg-infonce-d32",
            train=train_pretrain,
            config=PretrainConfig(
                arm="wubrg-infonce-d32",
                steps=6000,
                sets_per_step=2,
                batch_size=64,
                lr=1e-3,
                warmup_steps=200,
                model=InfoNceConfig(
                    width=256, heads=4, program_depth=4, bottleneck_dim=32
                ),
            ),
            smoke=PretrainConfig(
                arm="wubrg-infonce-d32",
                smoke=True,
                device="cpu",
                steps=4,
                sets_per_step=1,
                batch_size=8,
                log_every=2,
                checkpoint_every=4,
                warmup_steps=1,
                model=smoke_d32,
            ),
            seeds=PRETRAIN_SEEDS,
            repo=str(ROOT),
            revision=revision,
            setup=setup,
            inputs=pretrain_inputs,
            extras=("artifacts",),
            environment=env_vars,
            resources=PRETRAIN_RESOURCES,
            max_hours=COLAB_LEASE_HOURS,
            max_usd=Decimal("0.60"),
            max_attempts=3,
        ),
        TrainingJob(
            name="wubrg-infonce-d64",
            train=train_pretrain,
            config=PretrainConfig(
                arm="wubrg-infonce-d64",
                steps=6000,
                sets_per_step=2,
                batch_size=64,
                lr=1e-3,
                warmup_steps=200,
                model=InfoNceConfig(
                    width=256, heads=4, program_depth=4, bottleneck_dim=64
                ),
            ),
            smoke=PretrainConfig(
                arm="wubrg-infonce-d64",
                smoke=True,
                device="cpu",
                steps=4,
                sets_per_step=1,
                batch_size=8,
                log_every=2,
                checkpoint_every=4,
                warmup_steps=1,
                model=smoke_d64,
            ),
            seeds=PRETRAIN_SEEDS,
            repo=str(ROOT),
            revision=revision,
            setup=setup,
            inputs=pretrain_inputs,
            extras=("artifacts",),
            environment=env_vars,
            resources=PRETRAIN_RESOURCES,
            max_hours=COLAB_LEASE_HOURS,
            max_usd=Decimal("0.60"),
            max_attempts=3,
        ),
        TrainingJob(
            name="rl-init-wubrg-infonce-d32",
            train=train_pretrain,
            config=PretrainConfig(
                arm="rl-init-wubrg-infonce-d32",
                steps=4000,
                sets_per_step=2,
                batch_size=64,
                lr=1e-3,
                backbone_lr=5e-5,
                warmup_steps=200,
                checkpoint_every=2000,
                model=InfoNceConfig(
                    width=384,
                    heads=6,
                    program_depth=6,
                    bottleneck_dim=32,
                    rl_init=True,
                ),
            ),
            smoke=PretrainConfig(
                arm="rl-init-wubrg-infonce-d32",
                smoke=True,
                device="cpu",
                steps=4,
                sets_per_step=1,
                batch_size=8,
                log_every=2,
                checkpoint_every=4,
                warmup_steps=1,
                backbone_lr=5e-5,
                model=smoke_rl,
            ),
            seeds=PRETRAIN_SEEDS,
            repo=str(ROOT),
            revision=revision,
            setup=setup,
            inputs=(*pretrain_inputs, rl_in),
            extras=("artifacts",),
            environment=env_vars,
            resources=PRETRAIN_RESOURCES,
            max_hours=COLAB_LEASE_HOURS,
            max_usd=Decimal("0.75"),
            max_attempts=3,
        ),
    ]

    stage1 = _finished_stage1_checkpoints(state)
    for opt_seed, pre_seed in zip(E0_SEEDS, PRETRAIN_SEEDS, strict=True):
        d32_ckpt = stage1.get(("wubrg-infonce-d32", pre_seed))
        d64_ckpt = stage1.get(("wubrg-infonce-d64", pre_seed))
        rl_init_ckpt = stage1.get(("rl-init-wubrg-infonce-d32", pre_seed))
        if d32_ckpt is None or d64_ckpt is None or rl_init_ckpt is None:
            continue
        encoder_inputs = (
            rl_in,
            _checkpoint_to_input("wubrg_infonce_d32.safetensors", d32_ckpt),
            _checkpoint_to_input("wubrg_infonce_d64.safetensors", d64_ckpt),
            _checkpoint_to_input("rl_init_wubrg_infonce_d32.safetensors", rl_init_ckpt),
        )
        for target in ("fdn", "vow", "fra", "tla", "dft"):
            fold_inputs = (*e0_inputs, dft_input) if target == "dft" else e0_inputs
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
                    inputs=(*fold_inputs, *encoder_inputs),
                    extras=("artifacts",),
                    environment=env_vars,
                    resources=PROBE_RESOURCES,
                    max_hours=COLAB_LEASE_HOURS,
                    max_usd=Decimal("0.40"),
                    max_attempts=3,
                )
            )
    return jobs


def eval_jobs(state: ExperimentState | None = None) -> list[EvalJob]:
    """All E0, strictly unseen DFT, and Probe 3 role scoring runs inside Stage 2 on Colab."""
    del state
    return []


def report() -> Report:
    return Report(
        title=(
            "Zero-shot card representations for deck belief: learned InfoNCE "
            "bottlenecks vs. 21D stats plus low-rank RL Scene"
        ),
        summary=(
            "21D deck stats plus a frozen source-fit PCA-12 slice of the RL Scene encoder "
            "(hybrid-21d-rl-pca12) closes 69.2% of the E0 gap vs 64.2% for 21D alone "
            "(-0.040 [-0.041, -0.038] nats/draw, 8/8 fold x seed wins, no basic-land loss) and "
            "ties on DFT, a set the RL encoder never played (+0.001 [-0.010, +0.012]): the gain "
            "comes from familiar cards, not transfer. Purely learned CatalogTokens encoders with "
            "5! WUBRG InfoNCE did not match 21D; from scratch they learn no card roles (49-55% "
            "Macro-F1). Best guess: adopt the hybrid after a live hypothesizer check. ~$2.78 on Colab."
        ),
        tier="experiment",
        verdict="deferred",
        tags=("belief", "e0", "dft", "infonce", "wubrg", "card-repr", "scene"),
        revisit=(
            "hybrid-21d-rl-pca12 is wired into the live OpponentDeckHypothesizer and measured in closed-decklist search",
            "The RL BoardEncoder trains on 15+ sets; retest the hybrid on unseen DFT/EOE/TDM/ECL",
            "Learned InfoNCE pretraining reaches 15+ disjoint sets with a separate basic-land/pip channel",
        ),
        body=markdown_file("reports/zero_shot_card_repr.md"),
        clock="fit_steps",
        evals=(),
        perf=(),
        ml=(
            Series(
                title="5! WUBRG InfoNCE pretraining loss",
                keys=(
                    "infonce/loss",
                    "infonce/basic_loss",
                    "infonce/nonbasic_loss",
                ),
            ),
            Series(
                title="InfoNCE top-10 recall, logit scale & effective rank",
                keys=(
                    "infonce/top10_recall",
                    "infonce/logit_scale",
                    "collapse/eff_rank",
                    "role_all/knn5_macro_f1",
                ),
            ),
        ),
    )


# ---------------------------------------------------------------------------
# Summary aggregation & local bounded CPU smoke


def summarize(source: str, experiment: str = "zero_shot_card_repr") -> None:
    """Download completed Stage 2 summaries from `source` and print aggregate tables."""
    from etude.storage import storage_from_uri

    store = storage_from_uri(source)
    available = set(store.keys(f"{experiment}/"))
    by_fold: dict[str, list[dict[str, object]]] = {}
    role_runs: list[dict[str, dict[str, float]]] = []

    for target in ("fdn", "vow", "fra", "tla", "dft"):
        for opt_seed in E0_SEEDS:
            key = f"{experiment}/e0-{target}-s{opt_seed}@0/out/summary-{target}-s{opt_seed}.json"
            if key not in available:
                print(f"[missing] {key}")
                continue
            payload = json.loads(store.get(key).decode("utf-8"))
            by_fold.setdefault(target, []).append(payload)
            if target == "dft" and "role_probe" in payload:
                role_runs.append(payload["role_probe"])

    print("\n=== Per-Fold Held-Out Pooled IWAE (2-Seed Mean) ===")
    for target in ("fdn", "vow", "fra", "tla", "dft"):
        runs = by_fold.get(target, [])
        if not runs:
            continue
        print(f"\nFold: {target.upper()} ({len(runs)} seeds, {runs[0]['pools']} pools)")
        fmt_vals = [
            float(r["readout"]["format"][-1]["iwae_nats_per_draw"])
            for r in runs  # type: ignore[index]
        ]
        nat_vals = [
            float(r["readout"]["target-native"][-1]["iwae_nats_per_draw"])
            for r in runs  # type: ignore[index]
        ]
        gap = float(np.mean(fmt_vals) - np.mean(nat_vals))
        for arm in E0_ARMS:
            iwae = float(
                np.mean(
                    [float(r["readout"][arm][-1]["iwae_nats_per_draw"]) for r in runs]  # type: ignore[index]
                )
            )
            basic = float(
                np.mean(
                    [float(r["readout"][arm][-1]["basic_nats_per_basic"]) for r in runs]  # type: ignore[index]
                )
            )
            nonbasic = float(
                np.mean(
                    [
                        float(r["readout"][arm][-1]["nonbasic_nats_per_nonbasic"])
                        for r in runs
                    ]  # type: ignore[index]
                )
            )
            gc = (float(np.mean(fmt_vals)) - iwae) / gap * 100.0 if gap > 0 else 0.0
            print(
                f"  {arm:<26} IWAE={iwae:.4f}  basic={basic:.4f}  "
                f"nonbasic={nonbasic:.4f}  gap_closed={gc:5.1f}%"
            )

    if role_runs:
        print("\n=== Probe 3: Unseen Standard + Cube Functional Role Clustering ===")
        reps = list(role_runs[0])
        for rep in reps:
            f1 = float(np.mean([r[rep]["role_all/knn5_macro_f1"] for r in role_runs]))
            k1 = float(np.mean([r[rep]["role_all/knn1_acc"] for r in role_runs]))
            sil = float(
                np.mean([r[rep]["role_all/cosine_silhouette"] for r in role_runs])
            )
            er = float(np.mean([r[rep]["collapse/eff_rank"] for r in role_runs]))
            print(
                f"  {rep:<26} Macro-F1={f1 * 100:5.1f}%  kNN-1={k1 * 100:5.1f}%  "
                f"sil={sil:+.3f}  eff_rank={er:5.1f}"
            )


def run_smoke() -> None:
    """Bounded local CPU smoke covering Stage 1 (all 3 arms) + Stage 2 (E0 + DFT + Probe 3)."""
    with TemporaryDirectory(prefix="zero-shot-card-repr-smoke-") as tmp:
        root = Path(tmp)
        ckpts: dict[str, Path] = {}
        for arm, dim, rl_init in (
            ("wubrg-infonce-d32", 16, False),
            ("wubrg-infonce-d64", 24, False),
            ("rl-init-wubrg-infonce-d32", 16, True),
        ):
            cfg = PretrainConfig(
                arm=arm,  # type: ignore[arg-type]
                smoke=True,
                device="cpu",
                steps=2,
                sets_per_step=1,
                batch_size=6,
                log_every=2,
                checkpoint_every=2,
                warmup_steps=1,
                backbone_lr=5e-5 if rl_init else None,
                model=InfoNceConfig(
                    width=32,
                    heads=4,
                    program_depth=1,
                    bottleneck_dim=dim,
                    ctx_width=32,
                    ctx_heads=4,
                    ctx_depth=1,
                    rl_init=rl_init,
                ),
            )
            ckpts[arm] = run_pretrain(cfg, 93001, root / arm)

        for target in ("tla", "dft"):
            e0_cfg = E0ProbeConfig(
                target=target,  # type: ignore[arg-type]
                optimizer_seed=0,
                pretrain_seed=93001,
                smoke=True,
                device="cpu",
                steps=5,
                perms=2,
            )
            run_e0_probe(e0_cfg, root / f"e0-{target}", encoder_overrides=ckpts)
    print(
        "\nSmoke passed cleanly across Stage 1 (3 arms) and Stage 2 (TLA + DFT + Probe 3)."
    )


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--smoke", action="store_true", help="Run bounded CPU smoke")
    parser.add_argument(
        "--summarize", type=str, help="R2/local job store URI to summarize"
    )
    args = parser.parse_args()
    if args.smoke:
        run_smoke()
    elif args.summarize:
        summarize(args.summarize)
    else:
        parser.print_help()


if __name__ == "__main__":
    main()
