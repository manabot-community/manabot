"""Stage 2.2C ($0 M4 Max MLX): Cross-Pool Zero-Human Field Gauntlet + Dual-Pilot Search Deckbuilder.

Replaces same-pool candidate-vs-candidate search (`354ce3` / `3ac482`) with a
fixed 20-deck Zero-Human Cross-Pool Field Gauntlet per set (built from disjoint
`train` pools across all 10 color pairs and aggro/midrange/control curves,
touching zero human decklists) and tests single-pilot (`geo-fast u2500`) vs
exact 50/50 dual-pilot (`geo-fast u2500` + `flat-9set u2500`) search at a
matched ~164-172 games/pool budget, keeping `tla-pure-rl-s91002` strictly held
out as an independent referee.

Evaluates on the exact same 96 held-out pools (`32 TLA`, `32 FDN`, `32` strictly
unseen `DFT`, zero `MSH`) and paired deal seeds (`93100/93200/93300`) as
`354ce3` and `3ac482`, runs a held-out 18-pool candidate rank-correlation
diagnostic gate (`same_pool` vs `gauntlet_single` vs `gauntlet_dual` against
strictly held-out vs-human win rate), and exports verified zero-human ExIt
datasets to `.runs/search_deckbuilder_gauntlet/`.

    uv run etude check experiments/search_deckbuilder_gauntlet.py
    ETUDE_EVAL_WORKERS=1 MANABOT_EVAL_DEVICE=mlx \
      uv run --no-sync python -m experiments.search_deckbuilder_gauntlet smoke
    ETUDE_EVAL_WORKERS=1 MANABOT_EVAL_DEVICE=mlx \
      uv run --no-sync python -m experiments.search_deckbuilder_gauntlet run
"""

from __future__ import annotations

import argparse
from collections import Counter
from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from decimal import Decimal
import gc
from importlib import import_module
import json
import os
from pathlib import Path
import shutil
import subprocess
from time import perf_counter
from typing import Any

from etude.checkpoints import CheckpointRef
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
from etude.report import Report, markdown_file
import numpy as np
import psutil
from pydantic import Field

from manabot.data import ROOT
from manabot.eval.agent_loader import load_evaluator
from manabot.eval.agents import local_checkpoint_ref
from manabot.eval.batch_play import play_deals
from manabot.eval.card_metrics import CARD_ROLLUPS
from manabot.eval.deck_search_gauntlet import (
    ARM_NAMES,
    WUBRG_LETTERS,
    ArmName,
    ArmSearchOutput,
    CandidateDeck,
    DeckSearchGauntletConfig,
    GauntletDeck,
    build_zero_human_gauntlet,
    compute_deck_diagnostics,
    generate_v1_core_candidates,
    make_policy_batch_scorer,
    rank_two_color_cores,
    run_gauntlet_search,
    run_rank_correlation_diagnostic,
    run_stage_c_v1_baseline,
    summarize_rank_correlation_diagnostic,
    verify_limited_deck,
)
from manabot.eval.pairing import PairingSpec
from manabot.eval.results import bootstrap_mean_interval
from manabot.eval.tla_trophy_deals import scoring_sources
from manabot.experiment.setup import machine_setup
from manabot.infra.artifacts import fetch_etude_checkpoint
from manabot.infra.files import atomic_json
from manabot.infra.identity import StrictModel, file_sha256
from manabot.infra.provenance import source_bundle_sha256
from manabot.pools import Pool, Population
from manabot.recipes.limited_pools import (
    corpus_input,
    deck as pool_human_deck,
    playable_population_pools,
)
from manabot.sim.matchup import DeckMatchup
from manabot.sim.registration import EvalPrecision
import managym

EXPERIMENT = "search_deckbuilder_gauntlet"
EVAL_SETS: tuple[Population, ...] = ("TLA", "FDN", "DFT")
POOLS_PER_SET = 32
DEAL_REPEATS = 2  # 2 deals x (leg 0 play + leg 3 draw) = 4 crossed legs/pool = 128g/set

# Identical deal seeds to Stage 2.1B (`354ce3`) and Stage 2.2B (`3ac482`).
EVAL_DEAL_SEEDS: dict[Population, int] = {
    "TLA": 93100,
    "FDN": 93200,
    "DFT": 93300,
}

# Pilot 1 & Referee 1: 9-set geometric-expansion champion.
GEO_FAST_U2500 = CheckpointRef(
    experiment="big_scene_9set_jace_r2",
    job="jace-geometric-fast",
    seed=40902,
    role="policy",
    name="out/policies/00002500-ema.safetensors",
    at={"updates": 2500.0},
    artifact=ArtifactRef(
        uri=(
            "r2://manabot/jobs/big_scene_9set_jace_r2/"
            "jace-geometric-fast@40902/out/policies/00002500-ema.safetensors"
        ),
        sha256="d108602d94f5f6b9b2a5a1763571e0a9b9e3a51d80c555762d178e8cdcfda9ca",
        size_bytes=168_156_896,
    ),
)

# Pilot 2 (dual-pilot search only): 9-set flat-curriculum champion.
FLAT_9SET_U2500 = CheckpointRef(
    experiment="big_scene_9set_jace_r2",
    job="flat-9set",
    seed=40902,
    role="policy",
    name="out/policies/00002500-ema.safetensors",
    at={"updates": 2500.0},
    artifact=ArtifactRef(
        uri=(
            "r2://manabot/jobs/big_scene_9set_jace_r2/"
            "flat-9set@40902/out/policies/00002500-ema.safetensors"
        ),
        sha256="6071541fbbc4c4be0a4328e45d2165501ea3b38795da48a303ee37a005eb65e8",
        size_bytes=168_156_888,
    ),
)

# Strictly held-out independent referee (ZERO involvement in any search arm).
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

# Verified SHA-256 of `354ce3` Stage C v1 96-deck dataset (re-scored on this engine).
V1_STAGE_C_DATASET_SHA256 = (
    "fe5e01bce5638b2b2b98f59f804c65d534922a07a92631114a40310c92d38aa3"
)

DEFAULT_RUN_DIR = ROOT / ".runs" / EXPERIMENT

H2H_PAIRS: tuple[tuple[str, ArmName, ArmName, int], ...] = (
    ("single_vs_v1", "gauntlet-single-pilot", "v1-same-pool", 5_000),
    ("dual_vs_v1", "gauntlet-dual-pilot", "v1-same-pool", 6_000),
    ("dual_vs_single", "gauntlet-dual-pilot", "gauntlet-single-pilot", 7_000),
)


# ---------------------------------------------------------------------------
# Etude experiment interface (`training_jobs`, `eval_jobs`, `report`)


class SearchDeckGauntletEvalDeal(StrictModel):
    population: Population
    arm: ArmName
    pool_index: int = Field(ge=0)
    seed: int
    decks_path: str
    precision: EvalPrecision = "bf16"


def training_jobs() -> list[TrainingJob]:
    """Zero cloud GPU training jobs: strictly $0.00 local M4 Max MLX experiment."""
    return []


def _eval_environment(population: Population) -> Environment:
    sources = [*scoring_sources(), Path(__file__).resolve()]
    return Environment(
        name=f"search-deckbuilder-gauntlet-{population.lower()}-v1",
        files=source_bundle_sha256(sources),
        config={
            "population": population,
            "corpus_sha256": corpus_input(population).sha256,
            "card_digest": managym.world_identity()["card_digest"],
        },
    )


def _deck_eval_pairing(match: Match[SearchDeckGauntletEvalDeal]) -> PairingSpec:
    deal = SearchDeckGauntletEvalDeal.model_validate(match.config)
    pools = playable_population_pools(deal.population, "held_out")[:POOLS_PER_SET]
    pool = pools[deal.pool_index]
    payload = json.loads(Path(deal.decks_path).read_text(encoding="utf-8"))
    main = payload["arms"][deal.arm]["decks"][deal.pool_index]["main"]
    built_deck = verify_limited_deck(pool.cards, main, require_exact_40=True)
    return PairingSpec(
        matchup=DeckMatchup(
            population_sha256=corpus_input(deal.population).sha256,
            entries=(f"{pool.id}:{deal.arm}", f"{pool.id}:human"),
            lists=(built_deck, pool_human_deck(pool)),
            decklists="closed",
        ),
        deal=deal.seed,
        matchup_mode="cross",
        game_seconds=120,
        arena=f"{EXPERIMENT}-{deal.population.lower()}-{deal.arm}",
        precision=deal.precision,
        leg_indices=(0, 3),
    )


def play_deck_eval_batch(
    matches: Sequence[Match[SearchDeckGauntletEvalDeal]],
    emit: Emit[SearchDeckGauntletEvalDeal],
) -> None:
    play_deals(matches, emit, _deck_eval_pairing)


def eval_jobs(state: ExperimentState) -> list[EvalJob]:
    """Declare Etude replay-verified benchmarks when arm decks have been materialized."""
    del state
    module = import_module(f"experiments.{EXPERIMENT}")
    decks_dir = Path(
        os.environ.get("MANABOT_DECK_SEARCH_GAUNTLET_DIR", str(DEFAULT_RUN_DIR))
    )
    jobs: list[EvalJob] = []
    referees = (
        (
            "geo-fast-u2500",
            CheckpointPlayer(name="geo-fast-u2500", checkpoint=GEO_FAST_U2500),
        ),
        (
            "tla-pure-rl-s91002",
            CheckpointPlayer(name="tla-pure-rl-s91002", checkpoint=TLA_PURE_RL_S91002),
        ),
    )
    for pop in EVAL_SETS:
        decks_file = decks_dir / f"search_{pop.lower()}.json"
        if not decks_file.is_file():
            continue
        env = _eval_environment(pop)
        seed_base = EVAL_DEAL_SEEDS[pop]
        for ref_name, player in referees:
            for arm in ARM_NAMES:
                bench_name = f"{EXPERIMENT}-{pop.lower()}-{arm}-{ref_name}"
                seatings: list[Seating] = []
                for idx in range(POOLS_PER_SET):
                    for rep in range(DEAL_REPEATS):
                        seatings.append(
                            Seating(
                                name=f"{bench_name}-p{idx + 1}-r{rep + 1}",
                                players=(player, player),
                                config=module.SearchDeckGauntletEvalDeal(
                                    population=pop,
                                    arm=arm,
                                    pool_index=idx,
                                    seed=seed_base + idx + rep * 10_000,
                                    decks_path=str(decks_file.resolve()),
                                    precision="bf16",
                                ),
                                games=1,
                                tags=(f"{pop.lower()}-{arm}-{ref_name}",),
                            )
                        )
                jobs.append(
                    EvalJob(
                        play_batch=module.play_deck_eval_batch,
                        checkpoints=(),
                        tournament=Benchmark(
                            name=bench_name,
                            environment=env,
                            seatings=tuple(seatings),
                            rollups=CARD_ROLLUPS,
                        ),
                        inputs=(corpus_input(pop),),
                        setup=machine_setup(" --extra artifacts --extra evaluation"),
                        extras=("artifacts", "evaluation"),
                        workers=1,
                        max_hours=2.0,
                        # Etude check requires max_usd > 0; local MLX eval incurs $0.00 GPU spend.
                        max_usd=Decimal("0.01"),
                        max_attempts=1,
                    )
                )
    return jobs


def report() -> Report:
    return Report(
        title="Cross-pool zero-human field gauntlet and dual-pilot search deckbuilder",
        summary=(
            "Rejected: 20-deck 0-game cross-pool gauntlet search trailed same-pool v1 "
            "against 7-win humans under strictly held-out tla-pure-rl-s91002 across 96 "
            "pools (39.8% single / 38.3% dual vs 43.9% v1), did not shrink the geo-tla "
            "Goodhart gap (+2.1/+2.6 pp vs -4.0 pp), and trailed same-pool candidate "
            "rank correlation with vs-human outcomes in every set (+0.239/+0.256 vs "
            "+0.294). Keep 354ce3 Stage C v1 ($0 M4 Max MLX)."
        ),
        tier="experiment",
        verdict="rejected",
        tags=(
            "deckbuilding",
            "search",
            "gauntlet",
            "dual-pilot",
            "zero-human-data",
            "tla",
            "fdn",
            "dft",
            "mlx",
        ),
        revisit=(
            "Stronger iteratively searched zero-human gauntlet decks (e.g., Stage C v1 train-pool decks rather than 0-game curve cuts) if they beat same_pool_geo's +0.294 diagnostic rank correlation.",
            "Two genuinely decoupled pilot lineages (distinct architectures/training families rather than two big_scene_9set_jace_r2 curricula) paired with same-pool Stage B core selection.",
            "Exposing TLA colorless utility/filter lands (Rumble Arena, White Lotus Hideout) to seeding/swaps without miscounting them as unconditional colored sources.",
        ),
        evals=(),
        perf=(),
        ml=(),
        body=markdown_file("reports/search_deckbuilder_gauntlet.md"),
    )


# ---------------------------------------------------------------------------
# Host-safety & checkpoint resolution


def check_mlx_host_safety(*, allow_busy: bool = False) -> dict[str, Any]:
    """Verify single local MLX slot and >= 1/8 RAM headroom before MLX execution."""
    vm = psutil.virtual_memory()
    free_fraction = vm.available / max(1, vm.total)
    if free_fraction < 0.125:
        raise RuntimeError(
            f"Refusing MLX run: available RAM {vm.available / 2**30:.1f} GiB "
            f"({free_fraction:.1%}) is below the 1/8 safety floor."
        )
    my_pid = os.getpid()
    proc = subprocess.run(
        [
            "pgrep",
            "-fl",
            r"python.*(etude(\.eval| eval)|stage2|in_loop|search_deckbuilder|referees|run_value_lens)",
        ],
        capture_output=True,
        text=True,
        check=False,
    )
    busy_lines = []
    for line in proc.stdout.splitlines():
        stripped = line.strip()
        if not stripped or stripped.startswith(f"{my_pid} "):
            continue
        parts = stripped.split(None, 1)
        cmd = parts[1] if len(parts) > 1 else ""
        exe = Path(cmd.split(None, 1)[0]).name if cmd else ""
        if not (exe.startswith("python") or exe == "uv"):
            continue
        if "etude wait" in cmd or "etude launch" in cmd:
            continue
        busy_lines.append(stripped)
    if busy_lines and not allow_busy:
        raise RuntimeError(
            "Local MLX slot appears busy with another evaluation/search process:\n"
            + "\n".join(busy_lines)
        )
    return {
        "total_ram_gib": round(vm.total / 2**30, 2),
        "available_ram_gib": round(vm.available / 2**30, 2),
        "free_fraction": round(free_fraction, 4),
        "other_processes": busy_lines,
    }


def resolve_checkpoint(
    ref: CheckpointRef,
    cache_dir: Path,
    *,
    filename: str,
    explicit: Path | None = None,
    fallback_paths: Sequence[Path] = (),
) -> Path:
    """Resolve and SHA-256-verify a pinned checkpoint locally or via Etude R2."""
    expected_sha = ref.artifact.sha256
    expected_size = ref.artifact.size_bytes
    candidates: list[Path] = []
    if explicit is not None:
        candidates.append(explicit)
    cache_target = cache_dir / filename
    candidates.append(cache_target)
    candidates.extend(fallback_paths)

    for path in candidates:
        if path.is_file() and path.stat().st_size == expected_size:
            if file_sha256(path) == expected_sha:
                if path.resolve() != cache_target.resolve():
                    cache_dir.mkdir(parents=True, exist_ok=True)
                    shutil.copy2(path, cache_target)
                return cache_target
    cache_dir.mkdir(parents=True, exist_ok=True)
    return fetch_etude_checkpoint(ref.artifact, cache_target)


def _local_checkpoint_player(path: Path, *, name: str) -> CheckpointPlayer:
    return CheckpointPlayer(name=name, checkpoint=local_checkpoint_ref(path))


def load_verified_v1_reference_decks(
    reference_path: Path,
    population: Population,
    pools: Sequence[Pool],
    *,
    expected_sha256: str | None = V1_STAGE_C_DATASET_SHA256,
) -> ArmSearchOutput | None:
    """Load and verify `354ce3` Stage C v1 decks if present and matching pools."""
    if not reference_path.is_file():
        return None
    if expected_sha256 is not None and file_sha256(reference_path) != expected_sha256:
        return None
    payload = json.loads(reference_path.read_text(encoding="utf-8"))
    by_key: dict[tuple[str, str], Mapping[str, Any]] = {
        (str(ex["population"]), str(ex["pool_id"])): ex
        for ex in payload.get("examples", ())
    }
    cands: list[CandidateDeck] = []
    for pool in pools:
        row = by_key.get((population, pool.id))
        if row is None:
            return None
        deck = verify_limited_deck(pool.cards, row["main"], require_exact_40=True)
        rank1_pair = rank_two_color_cores(pool.cards)[0][0]
        core = tuple(int(c) for c in row["core_colors"])
        splash = None if row["splash_color"] is None else int(row["splash_color"])
        cands.append(
            CandidateDeck(
                pool_id=pool.id,
                main=tuple(sorted((k, int(v)) for k, v in deck.main.items())),
                core_colors=core,
                splash_color=splash,
                total_lands=int(row["total_lands"]),
                tag=str(row.get("tag", "v1-ref")),
                is_rank1_core=(core == rank1_pair and splash is None),
            )
        )
    switched = sum(1 for c in cands if not c.is_rank1_core)
    return ArmSearchOutput(
        arm="v1-same-pool",
        decks=tuple(cands),
        stage_b_decks=tuple(cands),
        wall_seconds=0.0,
        full_games=0,
        failed_games=0,
        pilot_game_counts=(0,),
        extra={
            "source": "354ce3-verified-reference",
            "reference_sha256": file_sha256(reference_path),
            "core_switch_count": switched,
            "core_switch_rate": round(switched / max(1, len(pools)), 4),
            "splash_count": sum(1 for c in cands if c.splash_color is not None),
            "land_count_histogram": dict(
                sorted(Counter(c.total_lands for c in cands).items())
            ),
        },
    )


# ---------------------------------------------------------------------------
# Replay-verified paired scoring & block-bootstrap CIs


@dataclass(frozen=True)
class PairScoreResult:
    population: Population
    label: str
    referee: str
    per_pool_scores: tuple[float, ...]
    mean: float
    ci_lower: float
    ci_upper: float
    valid_legs: int
    expected_legs: int
    failed_legs: int
    wall_seconds: float


def _paired_ci(
    values: Sequence[float], *, seed: int, draws: int = 10_000
) -> tuple[float, float, float]:
    n = len(values)
    if n == 0:
        return 0.5, 0.0, 1.0
    rng = np.random.default_rng(seed)
    indices = rng.integers(0, n, size=(draws, n), dtype=np.int64)
    interval = bootstrap_mean_interval(values, indices)
    return interval.mean, interval.lower, interval.upper


def paired_delta_ci(
    a_scores: Sequence[float],
    b_scores: Sequence[float],
    *,
    seed: int,
    draws: int = 10_000,
) -> dict[str, float]:
    """Paired whole-pool delta `mean(a - b)` with 95% block-bootstrap CI."""
    if len(a_scores) != len(b_scores) or not a_scores:
        return {"delta": 0.0, "ci_lower": 0.0, "ci_upper": 0.0, "n_pools": 0}
    diffs = np.asarray(a_scores, dtype=np.float64) - np.asarray(
        b_scores, dtype=np.float64
    )
    mean, lo, hi = _paired_ci(diffs.tolist(), seed=seed, draws=draws)
    return {
        "delta": mean,
        "ci_lower": lo,
        "ci_upper": hi,
        "n_pools": len(a_scores),
    }


def score_deck_lists_paired(
    population: Population,
    label: str,
    pools: Sequence[Pool],
    decks_a: Sequence[managym.Deck],
    decks_b: Sequence[managym.Deck],
    *,
    entry_a_suffix: str,
    entry_b_suffix: str,
    referee_name: str,
    pilot_player: CheckpointPlayer,
    population_sha256: str,
    seed_base: int,
    precision: EvalPrecision,
    device: str,
    deal_repeats: int = DEAL_REPEATS,
    slots: int = 64,
) -> PairScoreResult:
    """Play replay-verified crossed play/draw legs for `decks_a` vs `decks_b` on identical pools."""
    started = perf_counter()
    os.environ["MANABOT_EVAL_DEVICE"] = device
    matches: list[Match[dict[str, Any]]] = []
    specs: dict[str, PairingSpec] = {}
    arena = f"{EXPERIMENT}-{population.lower()}-{label}-{referee_name}"

    for idx, (pool, deck_a, deck_b) in enumerate(
        zip(pools, decks_a, decks_b, strict=True)
    ):
        for rep in range(deal_repeats):
            deal_seed = seed_base + idx + rep * 10_000
            m = Match(
                players=(pilot_player, pilot_player),
                config={
                    "pool_index": idx,
                    "repeat": rep,
                    "seed": deal_seed,
                    "label": label,
                    "referee": referee_name,
                },
                games=1,
                index=idx * deal_repeats + rep,
            )
            matches.append(m)
            specs[m.key] = PairingSpec(
                matchup=DeckMatchup(
                    population_sha256=population_sha256,
                    entries=(
                        f"{pool.id}:{entry_a_suffix}",
                        f"{pool.id}:{entry_b_suffix}",
                    ),
                    lists=(deck_a, deck_b),
                    decklists="closed",
                ),
                deal=deal_seed,
                matchup_mode="cross",
                game_seconds=120,
                arena=arena,
                precision=precision,
                leg_indices=(0, 3),
            )

    per_pool_legs: list[list[float]] = [[] for _ in pools]
    valid_legs = 0
    failed_legs = 0
    expected_legs = len(pools) * deal_repeats * 2

    def _emit(match: Match[dict[str, Any]], outcome: Result | Exception) -> None:
        nonlocal valid_legs, failed_legs
        pool_idx = int(match.config["pool_index"])
        if isinstance(outcome, Exception):
            failed_legs += 2
            return
        for row in outcome.tables.get("plays", ()):
            if row.get("seat") != 0:
                continue
            if row.get("valid") and row.get("score") is not None:
                valid_legs += 1
                per_pool_legs[pool_idx].append(float(row["score"]))
            else:
                failed_legs += 1

    play_deals(matches, _emit, lambda m: specs[m.key], slots=slots)
    per_pool = tuple(float(np.mean(legs)) if legs else 0.0 for legs in per_pool_legs)
    mean, lo, hi = _paired_ci(per_pool, seed=seed_base + 777)
    return PairScoreResult(
        population=population,
        label=label,
        referee=referee_name,
        per_pool_scores=per_pool,
        mean=mean,
        ci_lower=lo,
        ci_upper=hi,
        valid_legs=valid_legs,
        expected_legs=expected_legs,
        failed_legs=failed_legs,
        wall_seconds=perf_counter() - started,
    )


# ---------------------------------------------------------------------------
# Serialization helpers (gauntlets, resumable search checkpoints, ExIt export)


def _serialize_candidate(cand: CandidateDeck) -> dict[str, Any]:
    return {
        "pool_id": cand.pool_id,
        "main": dict(cand.main),
        "core_colors": list(cand.core_colors),
        "splash_color": cand.splash_color,
        "total_lands": cand.total_lands,
        "tag": cand.tag,
        "is_rank1_core": cand.is_rank1_core,
    }


def _deserialize_candidate(row: Mapping[str, Any]) -> CandidateDeck:
    return CandidateDeck(
        pool_id=str(row["pool_id"]),
        main=tuple(sorted((str(k), int(v)) for k, v in row["main"].items())),
        core_colors=tuple(int(c) for c in row["core_colors"]),
        splash_color=None if row["splash_color"] is None else int(row["splash_color"]),
        total_lands=int(row["total_lands"]),
        tag=str(row.get("tag", "")),
        is_rank1_core=bool(row.get("is_rank1_core", False)),
    )


def _serialize_gauntlet(
    population: Population, gauntlet: Sequence[GauntletDeck]
) -> dict[str, Any]:
    decks = [g.to_deck() for g in gauntlet]
    color_counts = Counter(
        f"{WUBRG_LETTERS[g.color_pair[0]]}{WUBRG_LETTERS[g.color_pair[1]]}"
        for g in gauntlet
    )
    profile_counts = Counter(g.profile for g in gauntlet)
    return {
        "population": population,
        "zero_human_data": True,
        "count": len(gauntlet),
        "color_pair_counts": dict(sorted(color_counts.items())),
        "profile_counts": dict(sorted(profile_counts.items())),
        "diagnostics": compute_deck_diagnostics(decks),
        "decks": [
            {
                "gauntlet_index": g.gauntlet_index,
                "pool_id": g.pool_id,
                "color_pair": list(g.color_pair),
                "profile": g.profile,
                "total_lands": g.total_lands,
                "tag": g.tag,
                "main": dict(g.main),
                "sideboard": dict(g.sideboard),
            }
            for g in gauntlet
        ],
    }


def _deserialize_gauntlet(payload: Mapping[str, Any]) -> tuple[GauntletDeck, ...]:
    return tuple(
        GauntletDeck(
            gauntlet_index=int(row["gauntlet_index"]),
            pool_id=str(row["pool_id"]),
            color_pair=(int(row["color_pair"][0]), int(row["color_pair"][1])),
            profile=row["profile"],
            main=tuple(sorted((str(k), int(v)) for k, v in row["main"].items())),
            sideboard=tuple(
                sorted((str(k), int(v)) for k, v in row["sideboard"].items())
            ),
            total_lands=int(row["total_lands"]),
            tag=str(row["tag"]),
        )
        for row in payload["decks"]
    )


def _serialize_arm_output(
    out: ArmSearchOutput, pools: Sequence[Pool]
) -> dict[str, Any]:
    decks = [
        cand.to_deck(pool.cards, verify=True)
        for cand, pool in zip(out.decks, pools, strict=True)
    ]
    return {
        "arm": out.arm,
        "wall_seconds": round(out.wall_seconds, 3),
        "seconds_per_pool": round(out.seconds_per_pool, 3),
        "full_games": out.full_games,
        "games_per_pool": round(out.games_per_pool, 2),
        "failed_games": out.failed_games,
        "pilot_game_counts": list(out.pilot_game_counts),
        "diagnostics": compute_deck_diagnostics(decks),
        "extra": out.extra,
        "decks": [_serialize_candidate(c) for c in out.decks],
        "stage_b_decks": [_serialize_candidate(c) for c in out.stage_b_decks],
    }


def export_exit_dataset(
    out_path: Path,
    arm: ArmName,
    search_records: Mapping[Population, Mapping[str, Any]],
    pools_by_set: Mapping[Population, Sequence[Pool]],
    *,
    teacher_pilots: Sequence[str],
) -> Path:
    """Save verified 40-card zero-human builds to `.runs/` as an ExIt teacher dataset."""
    entries: list[dict[str, Any]] = []
    for pop, pools in pools_by_set.items():
        arm_rows = search_records[pop]["arms"][arm]["decks"]
        for pool, row in zip(pools, arm_rows, strict=True):
            deck = verify_limited_deck(pool.cards, row["main"], require_exact_40=True)
            entries.append(
                {
                    "population": pop,
                    "pool_id": pool.id,
                    "pool_cards": dict(pool.cards),
                    "main": dict(deck.main),
                    "sideboard": dict(deck.sideboard),
                    "core_colors": row["core_colors"],
                    "splash_color": row["splash_color"],
                    "total_lands": row["total_lands"],
                    "is_rank1_core": row.get("is_rank1_core", False),
                    "tag": row["tag"],
                    "stop_at_40": sum(deck.main.values()) == 40,
                }
            )
    payload = {
        "schema_version": 3,
        "experiment": EXPERIMENT,
        "arm": arm,
        "zero_human_data": True,
        "teacher_pilots": list(teacher_pilots),
        "sets": list(pools_by_set.keys()),
        "count": len(entries),
        "examples": entries,
    }
    atomic_json(out_path, payload, overwrite=True)
    return out_path


# ---------------------------------------------------------------------------
# End-to-end local M4 Max MLX runner (resumable, $0 GPU spend)


def _score_row_dict(res: PairScoreResult) -> dict[str, Any]:
    return {
        "population": res.population,
        "label": res.label,
        "referee": res.referee,
        "mean": res.mean,
        "ci_lower": res.ci_lower,
        "ci_upper": res.ci_upper,
        "valid_legs": res.valid_legs,
        "expected_legs": res.expected_legs,
        "failed_legs": res.failed_legs,
        "wall_seconds": round(res.wall_seconds, 2),
        "per_pool_scores": list(res.per_pool_scores),
    }


def _aggregate_summary(
    search_records: Mapping[Population, Mapping[str, Any]],
    score_records: Mapping[str, Mapping[Population, Mapping[ArmName, dict[str, Any]]]],
    h2h_records: Mapping[str, Mapping[str, Mapping[Population, dict[str, Any]]]],
    diagnostic_records: Mapping[Population, Mapping[str, Any]],
    *,
    sets: Sequence[Population],
) -> dict[str, Any]:
    pooled: dict[str, dict[str, Any]] = {}
    deltas: dict[str, dict[str, Any]] = {}
    goodhart: dict[str, dict[str, Any]] = {}
    pooled_h2h: dict[str, dict[str, Any]] = {}

    for ref_name, by_pop in score_records.items():
        pooled[ref_name] = {}
        deltas[ref_name] = {}
        arm_vecs: dict[ArmName, list[float]] = {}
        for arm in ARM_NAMES:
            vec: list[float] = []
            valid = expected = failed = 0
            for pop in sets:
                rec = by_pop[pop][arm]
                vec.extend(rec["per_pool_scores"])
                valid += int(rec["valid_legs"])
                expected += int(rec["expected_legs"])
                failed += int(rec["failed_legs"])
            arm_vecs[arm] = vec
            mean, lo, hi = _paired_ci(vec, seed=590_900 + ARM_NAMES.index(arm))
            pooled[ref_name][arm] = {
                "mean": mean,
                "ci_lower": lo,
                "ci_upper": hi,
                "n_pools": len(vec),
                "valid_legs": valid,
                "expected_legs": expected,
                "failed_legs": failed,
            }
        for label, a_hi, a_lo in (
            ("gauntlet_single_minus_v1", "gauntlet-single-pilot", "v1-same-pool"),
            ("gauntlet_dual_minus_v1", "gauntlet-dual-pilot", "v1-same-pool"),
            (
                "gauntlet_dual_minus_single",
                "gauntlet-dual-pilot",
                "gauntlet-single-pilot",
            ),
        ):
            deltas[ref_name][label] = paired_delta_ci(
                arm_vecs[a_hi], arm_vecs[a_lo], seed=590_950
            )

    for pair_key, by_ref in h2h_records.items():
        pooled_h2h[pair_key] = {}
        for ref_name, by_pop in by_ref.items():
            vec: list[float] = []
            valid = expected = failed = 0
            for pop in sets:
                rec = by_pop[pop]
                vec.extend(rec["per_pool_scores"])
                valid += int(rec["valid_legs"])
                expected += int(rec["expected_legs"])
                failed += int(rec["failed_legs"])
            mean, lo, hi = _paired_ci(vec, seed=590_977)
            pooled_h2h[pair_key][ref_name] = {
                "mean": mean,
                "ci_lower": lo,
                "ci_upper": hi,
                "n_pools": len(vec),
                "valid_legs": valid,
                "expected_legs": expected,
                "failed_legs": failed,
            }

    if "geo-fast-u2500" in score_records and "tla-pure-rl-s91002" in score_records:
        for arm in ARM_NAMES:
            g_vec = [
                x
                for pop in sets
                for x in score_records["geo-fast-u2500"][pop][arm]["per_pool_scores"]
            ]
            t_vec = [
                x
                for pop in sets
                for x in score_records["tla-pure-rl-s91002"][pop][arm][
                    "per_pool_scores"
                ]
            ]
            goodhart[arm] = paired_delta_ci(g_vec, t_vec, seed=590_999)

    arm_perf: dict[str, dict[str, Any]] = {}
    for arm in ARM_NAMES:
        total_wall = sum(
            float(search_records[pop]["arms"][arm]["wall_seconds"]) for pop in sets
        )
        total_pools = sum(int(search_records[pop]["num_pools"]) for pop in sets)
        total_full = sum(
            int(search_records[pop]["arms"][arm]["full_games"]) for pop in sets
        )
        total_failed = sum(
            int(search_records[pop]["arms"][arm]["failed_games"]) for pop in sets
        )
        arm_perf[arm] = {
            "wall_seconds": round(total_wall, 2),
            "seconds_per_pool": round(total_wall / max(1, total_pools), 2),
            "full_games": total_full,
            "games_per_pool": round(total_full / max(1, total_pools), 2),
            "failed_games": total_failed,
        }

    all_diag_rows = [
        row
        for pop in sets
        if pop in diagnostic_records
        for row in diagnostic_records[pop]["pools"]
    ]
    pooled_diag = summarize_rank_correlation_diagnostic(all_diag_rows, seed=590_888)

    return {
        "experiment": EXPERIMENT,
        "sets": list(sets),
        "pools_per_set": {pop: int(search_records[pop]["num_pools"]) for pop in sets},
        "arm_performance": arm_perf,
        "pooled_vs_human": pooled,
        "paired_arm_deltas": deltas,
        "direct_h2h": {
            "pooled": pooled_h2h,
            "per_set": h2h_records,
        },
        "anti_goodhart_geo_minus_tla": goodhart,
        "diagnostic_rank_correlation": {
            "pooled": pooled_diag,
            "per_set": {
                pop: {
                    "wall_seconds": diagnostic_records[pop]["wall_seconds"],
                    "games": diagnostic_records[pop]["games"],
                    "failed_games": diagnostic_records[pop]["failed_games"],
                    "summary": diagnostic_records[pop]["summary"],
                }
                for pop in sets
                if pop in diagnostic_records
            },
        },
        "per_set_search": {
            pop: {
                "human_diagnostics": search_records[pop]["human_diagnostics"],
                "gauntlet_summary": {
                    k: v
                    for k, v in search_records[pop]["gauntlet"].items()
                    if k != "decks"
                },
                "arms": {
                    arm: {
                        k: v
                        for k, v in search_records[pop]["arms"][arm].items()
                        if k not in ("decks", "stage_b_decks")
                    }
                    for arm in ARM_NAMES
                },
            }
            for pop in sets
        },
        "per_set_vs_human": score_records,
    }


def run_full_sprint(
    *,
    out_dir: Path = DEFAULT_RUN_DIR,
    sets: Sequence[Population] = EVAL_SETS,
    pools_per_set: int = POOLS_PER_SET,
    config: DeckSearchGauntletConfig | None = None,
    device: str = "mlx",
    precision: EvalPrecision = "bf16",
    deal_repeats: int = DEAL_REPEATS,
    geo_fast_path: Path | None = None,
    flat_9set_path: Path | None = None,
    tla_pure_rl_path: Path | None = None,
    v1_reference_decks: Path | None = None,
    force_fresh_v1: bool = False,
    allow_busy: bool = False,
    skip_scoring: bool = False,
    smoke_v1: bool = False,
) -> dict[str, Any]:
    """Execute (or resume) the full $0 M4 Max MLX Stage 2.2C gauntlet + dual-pilot sprint."""
    out_dir.mkdir(parents=True, exist_ok=True)
    host_info = (
        check_mlx_host_safety(allow_busy=allow_busy)
        if device == "mlx"
        else {"device": device}
    )
    cfg = config or DeckSearchGauntletConfig()

    sibling_354_cache = (
        ROOT.parent / "354ce3-zero-human-data/.runs/search_deckbuilder_ceiling/cache"
    )
    sibling_3ac_cache = (
        ROOT.parent / "3ac482-stage-2-2b/.runs/search_deckbuilder_v2/cache"
    )
    sibling_bac_cache = (
        ROOT.parent / "bac281-stage-0-0/.runs/stage0_m4_gates/checkpoints"
    )
    cache_dir = out_dir / "cache"
    geo_path = resolve_checkpoint(
        GEO_FAST_U2500,
        cache_dir,
        filename="geo_fast_u2500.safetensors",
        explicit=geo_fast_path,
        fallback_paths=(
            sibling_3ac_cache / "geo_fast_u2500.safetensors",
            sibling_354_cache / "geo_fast_u2500.safetensors",
        ),
    )
    flat_path = resolve_checkpoint(
        FLAT_9SET_U2500,
        cache_dir,
        filename="flat_9set_u2500.safetensors",
        explicit=flat_9set_path,
        fallback_paths=(
            sibling_bac_cache / "flat-9set-u2500-6071541fbbc4.safetensors",
        ),
    )
    tla_path = resolve_checkpoint(
        TLA_PURE_RL_S91002,
        cache_dir,
        filename="tla_pure_rl_s91002.safetensors",
        explicit=tla_pure_rl_path,
        fallback_paths=(
            sibling_3ac_cache / "tla_pure_rl_s91002.safetensors",
            sibling_354_cache / "tla_pure_rl_s91002.safetensors",
        ),
    )

    ref_v1_path: Path | None = None
    if not force_fresh_v1:
        default_v1 = (
            ROOT.parent
            / "354ce3-zero-human-data/.runs/search_deckbuilder_ceiling/stage_c_exit_dataset.json"
        )
        candidate_ref = v1_reference_decks or default_v1
        if candidate_ref.is_file():
            ref_v1_path = candidate_ref

    pools_by_set: dict[Population, tuple[Pool, ...]] = {}
    gauntlets_by_set: dict[Population, tuple[GauntletDeck, ...]] = {}
    gauntlet_payloads: dict[Population, dict[str, Any]] = {}

    for set_idx, pop in enumerate(sets):
        all_held_out = playable_population_pools(pop, "held_out")
        eval_pools = all_held_out[:pools_per_set]
        pools_by_set[pop] = eval_pools
        excluded_ids = frozenset(p.id for p in all_held_out)

        g_file = out_dir / f"gauntlet_{pop.lower()}.json"
        if g_file.is_file():
            g_payload = json.loads(g_file.read_text(encoding="utf-8"))
            if g_payload.get("count") == cfg.gauntlet_size:
                gauntlet = _deserialize_gauntlet(g_payload)
                assert {g.pool_id for g in gauntlet}.isdisjoint(excluded_ids)
                gauntlets_by_set[pop] = gauntlet
                gauntlet_payloads[pop] = g_payload
                continue

        train_pools = playable_population_pools(pop, "train")
        gauntlet = build_zero_human_gauntlet(
            train_pools,
            excluded_pool_ids=excluded_ids,
            gauntlet_size=cfg.gauntlet_size,
            seed=cfg.seed + set_idx * 1_000_000,
        )
        g_payload = _serialize_gauntlet(pop, gauntlet)
        atomic_json(g_file, g_payload, overwrite=True)
        gauntlets_by_set[pop] = gauntlet
        gauntlet_payloads[pop] = g_payload
        print(
            f"[gauntlet] Built {len(gauntlet)}-deck zero-human gauntlet for {pop} "
            f"(colors={len(g_payload['color_pair_counts'])}/10, "
            f"profiles={g_payload['profile_counts']})"
        )

    # Phase 1: Search arms (`v1-same-pool`, `gauntlet-single-pilot`, `gauntlet-dual-pilot`).
    search_records: dict[Population, dict[str, Any]] = {}
    geo_eval = None
    flat_eval = None
    geo_scorer = None
    flat_scorer = None

    def _ensure_search_pilots() -> tuple[Any, Any]:
        nonlocal geo_eval, flat_eval, geo_scorer, flat_scorer
        if geo_eval is None:
            print(f"[load] Loading geo-fast u2500 ({device}/{precision})...")
            geo_eval = load_evaluator(geo_path, precision, device=device)  # type: ignore[arg-type]
            geo_scorer = make_policy_batch_scorer(geo_eval, streams=cfg.streams)
        if flat_eval is None:
            print(f"[load] Loading flat-9set u2500 ({device}/{precision})...")
            flat_eval = load_evaluator(flat_path, precision, device=device)  # type: ignore[arg-type]
            flat_scorer = make_policy_batch_scorer(flat_eval, streams=cfg.streams)
        return geo_scorer, flat_scorer

    for set_idx, pop in enumerate(sets):
        search_file = out_dir / f"search_{pop.lower()}.json"
        if search_file.is_file():
            loaded = json.loads(search_file.read_text(encoding="utf-8"))
            if loaded.get("num_pools") == len(pools_by_set[pop]):
                print(f"[resume] Loaded saved search results for {pop} ({search_file})")
                search_records[pop] = loaded
                continue

        pools = pools_by_set[pop]
        gauntlet = gauntlets_by_set[pop]
        set_offset = set_idx * 1_000_000
        set_cfg = cfg.model_copy(update={"seed": cfg.seed + set_offset})
        g_scorer, f_scorer = _ensure_search_pilots()

        # Arm 1: `v1-same-pool` control (verified 354ce3 decks when present, else fresh fallback).
        v1_out: ArmSearchOutput | None = None
        if ref_v1_path is not None:
            v1_out = load_verified_v1_reference_decks(ref_v1_path, pop, pools)
        if v1_out is None:
            if smoke_v1:
                v1_out = run_stage_c_v1_baseline(
                    pools,
                    g_scorer,
                    full_game_max_steps=set_cfg.full_game_max_steps,
                    seed=354_001 + set_offset,
                    max_candidates=6,
                    r1_opponents=1,
                    r2_opponents=2,
                    r3_deals=1,
                    c_rounds=1,
                    c_neighbors=2,
                    c_final_deals=1,
                )
            else:
                v1_out = run_stage_c_v1_baseline(
                    pools,
                    g_scorer,
                    full_game_max_steps=set_cfg.full_game_max_steps,
                    seed=354_001 + set_offset,
                )

        # Share identical initial 12 candidate decks across single-pilot & dual-pilot arms
        # so the ONLY difference between them is single-pilot vs 50/50 dual-pilot scoring.
        shared_initial = [
            generate_v1_core_candidates(
                pool,
                max_candidates=set_cfg.max_candidates,
                min_viable_depth=set_cfg.min_viable_depth,
                seed=set_cfg.seed + 100 + i,
            )
            for i, pool in enumerate(pools)
        ]

        print(
            f"[search] Running gauntlet-single-pilot on {pop} ({len(pools)} pools)..."
        )
        single_out = run_gauntlet_search(
            "gauntlet-single-pilot",
            pools,
            gauntlet,
            (g_scorer,),
            set_cfg,
            initial_candidates=shared_initial,
        )

        print(f"[search] Running gauntlet-dual-pilot on {pop} ({len(pools)} pools)...")
        dual_out = run_gauntlet_search(
            "gauntlet-dual-pilot",
            pools,
            gauntlet,
            (g_scorer, f_scorer),
            set_cfg,
            initial_candidates=shared_initial,
        )

        human_decks = [pool_human_deck(p) for p in pools]
        rec = {
            "population": pop,
            "pool_ids": [p.id for p in pools],
            "num_pools": len(pools),
            "config": set_cfg.model_dump(mode="json"),
            "human_diagnostics": compute_deck_diagnostics(human_decks),
            "gauntlet": gauntlet_payloads[pop],
            "arms": {
                "v1-same-pool": _serialize_arm_output(v1_out, pools),
                "gauntlet-single-pilot": _serialize_arm_output(single_out, pools),
                "gauntlet-dual-pilot": _serialize_arm_output(dual_out, pools),
            },
        }
        atomic_json(search_file, rec, overwrite=True)
        search_records[pop] = rec
        for arm in ARM_NAMES:
            st = rec["arms"][arm]
            d = st["diagnostics"]
            print(
                f"  {pop} {arm:<22s}: {st['wall_seconds']:6.1f}s "
                f"({st['seconds_per_pool']:4.1f}s/pool, games/pool={st['games_per_pool']:5.1f}, "
                f"pilots={st['pilot_game_counts']}, lands={d['mean_land_count']:.2f}, "
                f"nb={d['mean_nonbasic_land_count']:.2f}, stop40={d['stop_at_40_rate']:.0%})"
            )

    # Phase 1B: Diagnostic Gate (candidate objective-vs-human rank correlation).
    diagnostic_records: dict[Population, dict[str, Any]] = {}
    ref_eval = None
    ref_scorer = None
    for set_idx, pop in enumerate(sets):
        diag_file = out_dir / f"diagnostic_{pop.lower()}.json"
        n_diag = min(cfg.diagnostic_pools_per_set, len(pools_by_set[pop]))
        if diag_file.is_file():
            loaded_diag = json.loads(diag_file.read_text(encoding="utf-8"))
            if len(loaded_diag.get("pools", ())) == n_diag:
                print(f"[resume] Loaded diagnostic rank correlation for {pop}")
                diagnostic_records[pop] = loaded_diag
                continue
        g_scorer, f_scorer = _ensure_search_pilots()
        if ref_eval is None:
            print(
                f"[load] Loading strictly held-out referee tla-pure-rl-s91002 "
                f"({device}/{precision}) for diagnostic gate..."
            )
            ref_eval = load_evaluator(tla_path, precision, device=device)  # type: ignore[arg-type]
            ref_scorer = make_policy_batch_scorer(ref_eval, streams=cfg.streams)
        diag_pools = pools_by_set[pop][:n_diag]
        diag_humans = [pool_human_deck(p) for p in diag_pools]
        set_offset = set_idx * 1_000_000
        set_cfg = cfg.model_copy(update={"seed": cfg.seed + set_offset})
        print(
            f"[diag]   Running rank-correlation diagnostic gate on {pop} "
            f"({n_diag} pools x {set_cfg.max_candidates} candidates)..."
        )
        diag_rec = run_rank_correlation_diagnostic(
            diag_pools,
            diag_humans,
            gauntlets_by_set[pop],
            geo_scorer=g_scorer,
            flat_scorer=f_scorer,
            referee_scorer=ref_scorer,
            config=set_cfg,
            seed_offset=set_offset,
        )
        atomic_json(diag_file, diag_rec, overwrite=True)
        diagnostic_records[pop] = diag_rec
        obj_sum = diag_rec["summary"]["objectives"]
        print(
            f"  {pop} diag within-pool Spearman rho vs human: "
            f"same_pool={obj_sum['same_pool_geo']['within_pool_spearman']['mean']:+.3f}, "
            f"gauntlet_single={obj_sum['gauntlet_single_geo']['within_pool_spearman']['mean']:+.3f}, "
            f"gauntlet_dual={obj_sum['gauntlet_dual']['within_pool_spearman']['mean']:+.3f}"
        )

    # Free all search/diagnostic evaluators before replay-verified `play_deals` opens PolicyCache.
    geo_eval = flat_eval = ref_eval = None
    geo_scorer = flat_scorer = ref_scorer = None
    gc.collect()

    single_ds_path = export_exit_dataset(
        out_dir / "gauntlet_single_exit_dataset.json",
        "gauntlet-single-pilot",
        search_records,
        pools_by_set,
        teacher_pilots=(GEO_FAST_U2500.artifact.sha256,),
    )
    dual_ds_path = export_exit_dataset(
        out_dir / "gauntlet_dual_exit_dataset.json",
        "gauntlet-dual-pilot",
        search_records,
        pools_by_set,
        teacher_pilots=(
            GEO_FAST_U2500.artifact.sha256,
            FLAT_9SET_U2500.artifact.sha256,
        ),
    )

    if skip_scoring:
        return {
            "host": host_info,
            "search_records": search_records,
            "diagnostic_records": diagnostic_records,
        }

    # Phase 2: Dual-referee replay-verified scoring vs 7-win humans + direct H2H.
    referees = (
        ("geo-fast-u2500", _local_checkpoint_player(geo_path, name="geo-fast-u2500")),
        (
            "tla-pure-rl-s91002",
            _local_checkpoint_player(tla_path, name="tla-pure-rl-s91002"),
        ),
    )
    score_records: dict[str, dict[Population, dict[ArmName, dict[str, Any]]]] = {
        ref_name: {} for ref_name, _ in referees
    }
    h2h_records: dict[str, dict[str, dict[Population, dict[str, Any]]]] = {
        pair_key: {ref_name: {} for ref_name, _ in referees}
        for pair_key, _, _, _ in H2H_PAIRS
    }

    for ref_name, pilot in referees:
        for pop in sets:
            score_records[ref_name][pop] = {}
            pop_sha = corpus_input(pop).sha256
            pools = pools_by_set[pop]
            human_decks = [pool_human_deck(p) for p in pools]
            decks_by_arm: dict[ArmName, list[managym.Deck]] = {}

            for arm in ARM_NAMES:
                built_decks = [
                    _deserialize_candidate(row).to_deck(pool.cards, verify=True)
                    for row, pool in zip(
                        search_records[pop]["arms"][arm]["decks"],
                        pools,
                        strict=True,
                    )
                ]
                decks_by_arm[arm] = built_decks
                score_file = out_dir / f"score_{ref_name}_{pop.lower()}_{arm}.json"
                if score_file.is_file():
                    loaded_score = json.loads(score_file.read_text(encoding="utf-8"))
                    if len(loaded_score.get("per_pool_scores", ())) == len(pools):
                        score_records[ref_name][pop][arm] = loaded_score
                        print(
                            f"[resume] {ref_name} | {pop} | {arm:<22s}: "
                            f"{loaded_score['mean']:.1%} "
                            f"[{loaded_score['ci_lower']:.1%}, {loaded_score['ci_upper']:.1%}]"
                        )
                        continue
                res = score_deck_lists_paired(
                    pop,
                    arm,
                    pools,
                    built_decks,
                    human_decks,
                    entry_a_suffix=arm,
                    entry_b_suffix="human",
                    referee_name=ref_name,
                    pilot_player=pilot,
                    population_sha256=pop_sha,
                    seed_base=EVAL_DEAL_SEEDS[pop],
                    precision=precision,
                    device=device,
                    deal_repeats=deal_repeats,
                )
                row_dict = _score_row_dict(res)
                atomic_json(score_file, row_dict, overwrite=True)
                score_records[ref_name][pop][arm] = row_dict
                print(
                    f"[score]  {ref_name} | {pop} | {arm:<22s}: "
                    f"{res.mean:.1%} [{res.ci_lower:.1%}, {res.ci_upper:.1%}] "
                    f"({res.valid_legs}/{res.expected_legs} legs, {res.wall_seconds:.1f}s)"
                )

            for pair_key, arm_a, arm_b, seed_shift in H2H_PAIRS:
                h2h_file = out_dir / f"h2h_{ref_name}_{pop.lower()}_{pair_key}.json"
                if h2h_file.is_file():
                    loaded_h2h = json.loads(h2h_file.read_text(encoding="utf-8"))
                    if len(loaded_h2h.get("per_pool_scores", ())) == len(pools):
                        h2h_records[pair_key][ref_name][pop] = loaded_h2h
                        print(
                            f"[resume] {ref_name} | {pop} | H2H {pair_key:<14s}: "
                            f"{loaded_h2h['mean']:.1%} "
                            f"[{loaded_h2h['ci_lower']:.1%}, {loaded_h2h['ci_upper']:.1%}]"
                        )
                        continue
                h2h_res = score_deck_lists_paired(
                    pop,
                    f"h2h-{pair_key}",
                    pools,
                    decks_by_arm[arm_a],
                    decks_by_arm[arm_b],
                    entry_a_suffix=arm_a,
                    entry_b_suffix=arm_b,
                    referee_name=ref_name,
                    pilot_player=pilot,
                    population_sha256=pop_sha,
                    seed_base=EVAL_DEAL_SEEDS[pop] + seed_shift,
                    precision=precision,
                    device=device,
                    deal_repeats=deal_repeats,
                )
                h2h_dict = _score_row_dict(h2h_res)
                atomic_json(h2h_file, h2h_dict, overwrite=True)
                h2h_records[pair_key][ref_name][pop] = h2h_dict
                print(
                    f"[h2h]    {ref_name} | {pop} | H2H {pair_key:<14s}: "
                    f"{h2h_res.mean:.1%} [{h2h_res.ci_lower:.1%}, {h2h_res.ci_upper:.1%}] "
                    f"({h2h_res.valid_legs}/{h2h_res.expected_legs} legs, {h2h_res.wall_seconds:.1f}s)"
                )

    summary = _aggregate_summary(
        search_records, score_records, h2h_records, diagnostic_records, sets=sets
    )

    # Select winning gauntlet arm strictly by strictly-held-out `tla-pure-rl-s91002` vs-human score.
    tla_scores = summary["pooled_vs_human"]["tla-pure-rl-s91002"]
    winning_arm: ArmName = max(
        ("gauntlet-dual-pilot", "gauntlet-single-pilot"),
        key=lambda a: float(tla_scores[a]["mean"]),
    )
    winning_src = (
        dual_ds_path if winning_arm == "gauntlet-dual-pilot" else single_ds_path
    )
    winning_dst = out_dir / "winning_exit_dataset.json"
    shutil.copy2(winning_src, winning_dst)

    summary["host"] = host_info
    summary["winning_gauntlet_arm"] = winning_arm
    summary["datasets"] = {
        "gauntlet_single": {
            "path": str(single_ds_path),
            "sha256": file_sha256(single_ds_path),
        },
        "gauntlet_dual": {
            "path": str(dual_ds_path),
            "sha256": file_sha256(dual_ds_path),
        },
        "winning": {
            "arm": winning_arm,
            "path": str(winning_dst),
            "sha256": file_sha256(winning_dst),
        },
    }
    atomic_json(out_dir / "summary.json", summary, overwrite=True)
    return summary


# ---------------------------------------------------------------------------
# Fast local smoke (verifies gauntlet disjointness, dual-pilot 50/50 split, diagnostic, scoring)


def run_smoke(
    *, device: str = "mlx", precision: EvalPrecision = "bf16"
) -> dict[str, Any]:
    """End-to-end smoke on 2 real TLA pools with tiny budgets."""
    smoke_dir = ROOT / ".runs" / f"{EXPERIMENT}_smoke"
    if smoke_dir.exists():
        shutil.rmtree(smoke_dir)
    smoke_cfg = DeckSearchGauntletConfig(
        gauntlet_size=10,
        max_candidates=6,
        stage_b_r1_opponents=2,
        stage_b_r1_keep=4,
        stage_b_r2_opponents=2,
        stage_b_r2_keep=2,
        stage_b_r3_opponents=2,
        stage_c_rounds=1,
        stage_c_neighbors=(2,),
        stage_c_round_opponents=2,
        stage_c_final_opponents=2,
        diagnostic_pools_per_set=2,
        diagnostic_opponents=2,
        full_game_max_steps=40,
        streams=32,
        seed=590_999,
    )
    summary = run_full_sprint(
        out_dir=smoke_dir,
        sets=("TLA",),
        pools_per_set=2,
        config=smoke_cfg,
        device=device,
        precision=precision,
        deal_repeats=1,
        force_fresh_v1=True,
        allow_busy=True,
        smoke_v1=True,
    )
    for arm in ARM_NAMES:
        arm_rec = summary["per_set_search"]["TLA"]["arms"][arm]
        assert arm_rec["diagnostics"]["stop_at_40_rate"] == 1.0, (arm, arm_rec)
    dual_pilots = summary["per_set_search"]["TLA"]["arms"]["gauntlet-dual-pilot"][
        "pilot_game_counts"
    ]
    assert len(dual_pilots) == 2 and dual_pilots[0] == dual_pilots[1] > 0, dual_pilots
    assert Path(summary["datasets"]["winning"]["path"]).is_file()
    return summary


def main(argv: Sequence[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)

    p_smoke = sub.add_parser("smoke", help="Fast 2-pool end-to-end smoke check")
    p_smoke.add_argument("--device", default="mlx")
    p_smoke.add_argument("--precision", default="bf16")

    p_run = sub.add_parser(
        "run", help="Run full $0 M4 Max MLX Stage 2.2C gauntlet + dual-pilot sprint"
    )
    p_run.add_argument("--out-dir", type=Path, default=DEFAULT_RUN_DIR)
    p_run.add_argument("--sets", nargs="+", default=list(EVAL_SETS))
    p_run.add_argument("--pools-per-set", type=int, default=POOLS_PER_SET)
    p_run.add_argument("--device", default=os.environ.get("MANABOT_EVAL_DEVICE", "mlx"))
    p_run.add_argument("--precision", default="bf16")
    p_run.add_argument("--deal-repeats", type=int, default=DEAL_REPEATS)
    p_run.add_argument("--streams", type=int, default=128)
    p_run.add_argument("--geo-fast", type=Path, default=None)
    p_run.add_argument("--flat-9set", type=Path, default=None)
    p_run.add_argument("--tla-pure-rl", type=Path, default=None)
    p_run.add_argument("--v1-reference-decks", type=Path, default=None)
    p_run.add_argument("--force-fresh-v1", action="store_true")
    p_run.add_argument("--skip-scoring", action="store_true")
    p_run.add_argument("--allow-busy", action="store_true")

    args = parser.parse_args(argv)
    if args.command == "smoke":
        summary = run_smoke(device=args.device, precision=args.precision)
        print("SMOKE OK:", json.dumps(summary["pooled_vs_human"], indent=2))
        return 0

    cfg = DeckSearchGauntletConfig(streams=args.streams)
    summary = run_full_sprint(
        out_dir=args.out_dir,
        sets=tuple(args.sets),
        pools_per_set=args.pools_per_set,
        config=cfg,
        device=args.device,
        precision=args.precision,
        deal_repeats=args.deal_repeats,
        geo_fast_path=args.geo_fast,
        flat_9set_path=args.flat_9set,
        tla_pure_rl_path=args.tla_pure_rl,
        v1_reference_decks=args.v1_reference_decks,
        force_fresh_v1=args.force_fresh_v1,
        allow_busy=args.allow_busy,
        skip_scoring=args.skip_scoring,
    )
    print(json.dumps(summary["pooled_vs_human"], indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
