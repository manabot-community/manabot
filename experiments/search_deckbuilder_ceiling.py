"""Zero-human-data search-based deckbuilder ceiling ($0 M4 Max MLX).

Measures the ground-truth zero-human-data deckbuilding ceiling on identical
held-out Limited pools (`32` pools/set across `TLA`, `FDN`, and strictly unseen
`DFT`; zero `MSH`) across 4 progressive search stages over
`managym.format.Limited`, then scores every stage against the 7-win human build
from the exact same pool under TWO independent frozen pilots (`geo-fast u2500`
and external referee `tla-pure-rl-s91002`) with replay verification.

    uv run etude check experiments/search_deckbuilder_ceiling.py
    uv run --no-sync python -m experiments.search_deckbuilder_ceiling smoke
    ETUDE_EVAL_WORKERS=1 MANABOT_EVAL_DEVICE=mlx \
      uv run --no-sync python -m experiments.search_deckbuilder_ceiling run
"""

from __future__ import annotations

import argparse
from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from decimal import Decimal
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
from manabot.eval.deck_search import (
    STAGE_NAMES,
    CandidateDeck,
    DeckSearchConfig,
    StageName,
    StageSearchOutput,
    build_stage_a_decks,
    compute_deck_diagnostics,
    generate_color_core_candidates,
    make_policy_batch_scorer,
    run_stage_b_search,
    run_stage_c_search,
    run_stage_d_search,
    value_rank_correlation,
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

EXPERIMENT = "search_deckbuilder_ceiling"
EVAL_SETS: tuple[Population, ...] = ("TLA", "FDN", "DFT")
POOLS_PER_SET = 32
DEAL_REPEATS = 2  # 2 deals x (leg 0 play + leg 3 draw) = 4 crossed legs/pool = 128g/set

# Identical deal seeds to Stage 2.1 (`1f4df5`) for deal-matched cross-study comparison.
EVAL_DEAL_SEEDS: dict[Population, int] = {
    "TLA": 93100,
    "FDN": 93200,
    "DFT": 93300,
}

# Pinned 9-set RL champion (search pilot + Referee 1).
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

# Independent external referee (anti-Goodhart check; zero overlap with search pilot).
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

DEFAULT_RUN_DIR = ROOT / ".runs" / EXPERIMENT


# ---------------------------------------------------------------------------
# Etude experiment interface (`training_jobs`, `eval_jobs`, `report`)


class SearchDeckEvalDeal(StrictModel):
    population: Population
    stage: StageName
    pool_index: int = Field(ge=0)
    seed: int
    decks_path: str
    precision: EvalPrecision = "bf16"


def training_jobs() -> list[TrainingJob]:
    """Zero Colab/GPU training jobs: strictly $0.00 local M4 Max MLX search sprint."""
    return []


def _eval_environment(population: Population) -> Environment:
    sources = [*scoring_sources(), Path(__file__).resolve()]
    return Environment(
        name=f"search-deckbuilder-ceiling-{population.lower()}-v1",
        files=source_bundle_sha256(sources),
        config={
            "population": population,
            "corpus_sha256": corpus_input(population).sha256,
            "card_digest": managym.world_identity()["card_digest"],
        },
    )


def _deck_eval_pairing(match: Match[SearchDeckEvalDeal]) -> PairingSpec:
    deal = SearchDeckEvalDeal.model_validate(match.config)
    pools = playable_population_pools(deal.population, "held_out")[:POOLS_PER_SET]
    pool = pools[deal.pool_index]
    payload = json.loads(Path(deal.decks_path).read_text(encoding="utf-8"))
    main = payload["stages"][deal.stage]["decks"][deal.pool_index]["main"]
    built_deck = verify_limited_deck(pool.cards, main, require_exact_40=True)
    return PairingSpec(
        matchup=DeckMatchup(
            population_sha256=corpus_input(deal.population).sha256,
            entries=(f"{pool.id}:{deal.stage}", f"{pool.id}:human"),
            lists=(built_deck, pool_human_deck(pool)),
            decklists="closed",
        ),
        deal=deal.seed,
        matchup_mode="cross",
        game_seconds=120,
        arena=f"{EXPERIMENT}-{deal.population.lower()}-{deal.stage}",
        precision=deal.precision,
        leg_indices=(0, 3),
    )


def play_deck_eval_batch(
    matches: Sequence[Match[SearchDeckEvalDeal]], emit: Emit[SearchDeckEvalDeal]
) -> None:
    play_deals(matches, emit, _deck_eval_pairing)


def eval_jobs(state: ExperimentState) -> list[EvalJob]:
    """Declare Etude replay-verified benchmarks when stage decks have been materialized."""
    del state
    # Etude loads this file via runpy; its callbacks must come from the importable module.
    module = import_module(f"experiments.{EXPERIMENT}")
    decks_dir = Path(os.environ.get("MANABOT_DECK_SEARCH_DIR", str(DEFAULT_RUN_DIR)))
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
            for stage in STAGE_NAMES:
                bench_name = f"{EXPERIMENT}-{pop.lower()}-{stage}-{ref_name}"
                seatings: list[Seating] = []
                for idx in range(POOLS_PER_SET):
                    for rep in range(DEAL_REPEATS):
                        seatings.append(
                            Seating(
                                name=f"{bench_name}-p{idx + 1}-r{rep + 1}",
                                players=(player, player),
                                config=module.SearchDeckEvalDeal(
                                    population=pop,
                                    stage=stage,
                                    pool_index=idx,
                                    seed=seed_base + idx + rep * 10_000,
                                    decks_path=str(decks_file.resolve()),
                                    precision="bf16",
                                ),
                                games=1,
                                tags=(f"{pop.lower()}-{stage}-{ref_name}",),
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
        title="Zero-human-data search-based deckbuilder ceiling on TLA, FDN, and unseen DFT",
        summary=(
            "Zero-human deck search reaches ~43% vs 7-win human builds from the same "
            "pools (Stage C: 42.7% geo-fast / 43.0% independent referee, 96 TLA/FDN/DFT "
            "pools, $0 M4 Max), short of the 45-50% goal. Most of the gain is the "
            "0-game deepest-2-color core (39.6%); search adds +3 pp [-2.6, +8.9], "
            "clear only on FDN. Step-24 V(s) pre-filtering is rejected (-6.5 pp vs Stage C)."
        ),
        tier="experiment",
        verdict="kept",
        tags=("deckbuilding", "search", "zero-human-data", "tla", "fdn", "dft", "mlx"),
        revisit=(
            "Re-measure Stage C after anchoring the rank-1 core, raising Round-1 CRN "
            "games, exposing nonbasic utility lands to swaps, and adding low-curve 16-land seeds.",
            "Re-test Stage D V(s) pre-filtering only with a calibrated midgame critic "
            "(e.g., HL-Gauss/WDL at max_steps >= 64-96) rather than geo-fast at step 24.",
            "Distill Stage C zero-human decks into Stage 2.x neural builders and "
            "compare on the exact 93100/93200/93300 held-out deals against Stage 2.1.",
        ),
        evals=(),
        perf=(),
        ml=(),
        body=markdown_file("reports/search_deckbuilder_ceiling.md"),
    )


# ---------------------------------------------------------------------------
# Checkpoint resolution & host-safety guards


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
            r"python.*(etude(\.eval| eval)|stage2|referees|run_value_lens|search_deckbuilder_ceiling)",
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


# ---------------------------------------------------------------------------
# Anti-Goodhart dual-pilot replay-verified scoring & paired bootstrap CIs


@dataclass(frozen=True)
class StageScoreResult:
    population: Population
    stage: StageName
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


def score_stage_vs_human(
    population: Population,
    stage: StageName,
    pools: Sequence[Pool],
    built_decks: Sequence[managym.Deck],
    *,
    referee_name: str,
    pilot_player: CheckpointPlayer,
    population_sha256: str,
    seed_base: int,
    precision: EvalPrecision,
    device: str,
    deal_repeats: int = DEAL_REPEATS,
    slots: int = 64,
) -> StageScoreResult:
    """Play replay-verified crossed play/draw legs: built deck vs exact-same-pool human build."""
    started = perf_counter()
    os.environ["MANABOT_EVAL_DEVICE"] = device
    matches: list[Match[dict[str, Any]]] = []
    specs: dict[str, PairingSpec] = {}
    arena = f"{EXPERIMENT}-{population.lower()}-{stage}-{referee_name}"

    for idx, (pool, built) in enumerate(zip(pools, built_decks, strict=True)):
        human = pool_human_deck(pool)
        for rep in range(deal_repeats):
            deal_seed = seed_base + idx + rep * 10_000
            m = Match(
                players=(pilot_player, pilot_player),
                config={
                    "pool_index": idx,
                    "repeat": rep,
                    "seed": deal_seed,
                    "stage": stage,
                    "referee": referee_name,
                },
                games=1,
                index=idx * deal_repeats + rep,
            )
            matches.append(m)
            specs[m.key] = PairingSpec(
                matchup=DeckMatchup(
                    population_sha256=population_sha256,
                    entries=(f"{pool.id}:{stage}", f"{pool.id}:human"),
                    lists=(built, human),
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
    # Honest denominator: any pool missing all legs counts as 0.0 (never silently dropped).
    per_pool = tuple(float(np.mean(legs)) if legs else 0.0 for legs in per_pool_legs)
    mean, lo, hi = _paired_ci(per_pool, seed=seed_base + 777)
    return StageScoreResult(
        population=population,
        stage=stage,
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
# Serialization helpers (resumable search checkpoints + Stage C ExIt dataset)


def _serialize_candidate(cand: CandidateDeck) -> dict[str, Any]:
    return {
        "pool_id": cand.pool_id,
        "main": dict(cand.main),
        "core_colors": list(cand.core_colors),
        "splash_color": cand.splash_color,
        "total_lands": cand.total_lands,
        "tag": cand.tag,
    }


def _deserialize_candidate(row: Mapping[str, Any]) -> CandidateDeck:
    return CandidateDeck(
        pool_id=str(row["pool_id"]),
        main=tuple(sorted((str(k), int(v)) for k, v in row["main"].items())),
        core_colors=tuple(int(c) for c in row["core_colors"]),
        splash_color=None if row["splash_color"] is None else int(row["splash_color"]),
        total_lands=int(row["total_lands"]),
        tag=str(row.get("tag", "")),
    )


def _serialize_stage_output(
    out: StageSearchOutput,
    pools: Sequence[Pool],
    *,
    cumulative_wall_seconds: float | None = None,
) -> dict[str, Any]:
    decks = [
        cand.to_deck(pool.cards, verify=True)
        for cand, pool in zip(out.decks, pools, strict=True)
    ]
    diag = compute_deck_diagnostics(decks)
    return {
        "stage": out.stage,
        "wall_seconds": round(out.wall_seconds, 3),
        "cumulative_wall_seconds": round(
            out.wall_seconds
            if cumulative_wall_seconds is None
            else cumulative_wall_seconds,
            3,
        ),
        "seconds_per_pool": round(out.seconds_per_pool, 3),
        "cumulative_seconds_per_pool": round(
            (
                out.wall_seconds
                if cumulative_wall_seconds is None
                else cumulative_wall_seconds
            )
            / max(1, len(pools)),
            3,
        ),
        "full_games": out.full_games,
        "truncated_games": out.truncated_games,
        "failed_games": out.failed_games,
        "diagnostics": diag,
        "extra": out.extra,
        "decks": [_serialize_candidate(c) for c in out.decks],
    }


def export_stage_c_exit_dataset(
    out_path: Path,
    search_records: Mapping[Population, Mapping[str, Any]],
    pools_by_set: Mapping[Population, Sequence[Pool]],
) -> Path:
    """Save winning Stage C 40-card builds to `.runs/` as a reusable zero-human ExIt dataset."""
    entries: list[dict[str, Any]] = []
    for pop, pools in pools_by_set.items():
        stage_c_rows = search_records[pop]["stages"]["core-plus-swap-search"]["decks"]
        for pool, row in zip(pools, stage_c_rows, strict=True):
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
                    "tag": row["tag"],
                    "stop_at_40": sum(deck.main.values()) == 40,
                }
            )
    payload = {
        "schema_version": 1,
        "experiment": EXPERIMENT,
        "zero_human_data": True,
        "teacher_pilot": GEO_FAST_U2500.artifact.sha256,
        "sets": list(pools_by_set.keys()),
        "count": len(entries),
        "examples": entries,
    }
    atomic_json(out_path, payload, overwrite=True)
    return out_path


# ---------------------------------------------------------------------------
# End-to-end local M4 Max MLX runner (resumable, $0 GPU spend)


def run_search_for_set(
    population: Population,
    pools: Sequence[Pool],
    *,
    scorer: Any,
    config: DeckSearchConfig,
    seed_offset: int,
) -> dict[str, Any]:
    """Run all 4 progressive zero-human search stages on one set's pools."""
    set_cfg = config.model_copy(update={"seed": config.seed + seed_offset})
    # Stage A: structural 2-color floor (zero search games).
    t0 = perf_counter()
    stage_a_cands = build_stage_a_decks(pools, seed_base=set_cfg.seed)
    stage_a_out = StageSearchOutput(
        stage="random-2color-core",
        decks=tuple(stage_a_cands),
        elites=tuple((c,) for c in stage_a_cands),
        wall_seconds=perf_counter() - t0,
        full_games=0,
        truncated_games=0,
        failed_games=0,
    )

    # Shared initial candidate pool for Stages B and D (strict paired comparison).
    initial_cands = [
        generate_color_core_candidates(
            pool,
            max_candidates=set_cfg.max_candidates,
            min_viable_depth=set_cfg.min_viable_depth,
            seed=set_cfg.seed + 100 + i,
        )
        for i, pool in enumerate(pools)
    ]

    # Stage B: CRN successive-halving over color cores.
    stage_b_out = run_stage_b_search(
        pools, scorer, set_cfg, initial_candidates=initial_cands
    )

    # Stage C: multi-round CRN local-swap + 16/17/18 land refinement from Stage B top-2.
    stage_c_out = run_stage_c_search(pools, stage_b_out, scorer, set_cfg)

    # Stage D: early-horizon `V(s)` pre-filter + compact full-game playoffs.
    stage_d_out = run_stage_d_search(
        pools, scorer, set_cfg, initial_candidates=initial_cands
    )

    v_corr = value_rank_correlation(
        stage_b_out.candidate_scores, stage_d_out.candidate_scores
    )

    human_decks = [pool_human_deck(p) for p in pools]
    return {
        "population": population,
        "pool_ids": [p.id for p in pools],
        "num_pools": len(pools),
        "config": set_cfg.model_dump(mode="json"),
        "human_diagnostics": compute_deck_diagnostics(human_decks),
        "value_filter_correlation": v_corr,
        "stages": {
            "random-2color-core": _serialize_stage_output(stage_a_out, pools),
            "tournament-color-core": _serialize_stage_output(stage_b_out, pools),
            "core-plus-swap-search": _serialize_stage_output(
                stage_c_out,
                pools,
                cumulative_wall_seconds=stage_b_out.wall_seconds
                + stage_c_out.wall_seconds,
            ),
            "value-guided-core-search": _serialize_stage_output(stage_d_out, pools),
        },
    }


def _aggregate_summary(
    search_records: Mapping[Population, Mapping[str, Any]],
    score_records: Mapping[
        str, Mapping[Population, Mapping[StageName, dict[str, Any]]]
    ],
    *,
    sets: Sequence[Population],
) -> dict[str, Any]:
    """Compute pooled cross-set CIs, paired stage deltas, and anti-Goodhart gaps."""
    pooled: dict[str, dict[str, Any]] = {}
    deltas: dict[str, dict[str, Any]] = {}
    goodhart: dict[str, dict[str, Any]] = {}

    for ref_name, by_pop in score_records.items():
        pooled[ref_name] = {}
        deltas[ref_name] = {}
        stage_vecs: dict[StageName, list[float]] = {}
        for stage in STAGE_NAMES:
            vec: list[float] = []
            valid = 0
            expected = 0
            failed = 0
            for pop in sets:
                rec = by_pop[pop][stage]
                vec.extend(rec["per_pool_scores"])
                valid += int(rec["valid_legs"])
                expected += int(rec["expected_legs"])
                failed += int(rec["failed_legs"])
            stage_vecs[stage] = vec
            mean, lo, hi = _paired_ci(vec, seed=354_900 + STAGE_NAMES.index(stage))
            pooled[ref_name][stage] = {
                "mean": mean,
                "ci_lower": lo,
                "ci_upper": hi,
                "n_pools": len(vec),
                "valid_legs": valid,
                "expected_legs": expected,
                "failed_legs": failed,
            }

        for label, s_hi, s_lo in (
            ("B_minus_A", "tournament-color-core", "random-2color-core"),
            ("C_minus_B", "core-plus-swap-search", "tournament-color-core"),
            ("C_minus_A", "core-plus-swap-search", "random-2color-core"),
            ("D_minus_A", "value-guided-core-search", "random-2color-core"),
            ("D_minus_B", "value-guided-core-search", "tournament-color-core"),
            ("D_minus_C", "value-guided-core-search", "core-plus-swap-search"),
        ):
            deltas[ref_name][label] = paired_delta_ci(
                stage_vecs[s_hi], stage_vecs[s_lo], seed=354_950
            )

    if "geo-fast-u2500" in score_records and "tla-pure-rl-s91002" in score_records:
        for stage in STAGE_NAMES:
            g_vec = [
                x
                for pop in sets
                for x in score_records["geo-fast-u2500"][pop][stage]["per_pool_scores"]
            ]
            t_vec = [
                x
                for pop in sets
                for x in score_records["tla-pure-rl-s91002"][pop][stage][
                    "per_pool_scores"
                ]
            ]
            goodhart[stage] = paired_delta_ci(g_vec, t_vec, seed=354_999)

    stage_perf: dict[str, dict[str, float]] = {}
    for stage in STAGE_NAMES:
        total_wall = sum(
            float(search_records[pop]["stages"][stage]["wall_seconds"]) for pop in sets
        )
        cum_wall = sum(
            float(search_records[pop]["stages"][stage]["cumulative_wall_seconds"])
            for pop in sets
        )
        total_pools = sum(int(search_records[pop]["num_pools"]) for pop in sets)
        total_full = sum(
            int(search_records[pop]["stages"][stage]["full_games"]) for pop in sets
        )
        total_trunc = sum(
            int(search_records[pop]["stages"][stage]["truncated_games"]) for pop in sets
        )
        stage_perf[stage] = {
            "wall_seconds": round(total_wall, 2),
            "cumulative_wall_seconds": round(cum_wall, 2),
            "seconds_per_pool": round(total_wall / max(1, total_pools), 2),
            "cumulative_seconds_per_pool": round(cum_wall / max(1, total_pools), 2),
            "full_games": total_full,
            "truncated_games": total_trunc,
        }

    return {
        "experiment": EXPERIMENT,
        "sets": list(sets),
        "pools_per_set": {pop: int(search_records[pop]["num_pools"]) for pop in sets},
        "stage_performance": stage_perf,
        "pooled_vs_human": pooled,
        "paired_stage_deltas": deltas,
        "anti_goodhart_geo_minus_tla": goodhart,
        "per_set_search": {
            pop: {
                "human_diagnostics": search_records[pop]["human_diagnostics"],
                "value_filter_correlation": search_records[pop][
                    "value_filter_correlation"
                ],
                "stages": {
                    stage: {
                        k: v
                        for k, v in search_records[pop]["stages"][stage].items()
                        if k != "decks"
                    }
                    for stage in STAGE_NAMES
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
    config: DeckSearchConfig | None = None,
    device: str = "mlx",
    precision: EvalPrecision = "bf16",
    deal_repeats: int = DEAL_REPEATS,
    geo_fast_path: Path | None = None,
    tla_pure_rl_path: Path | None = None,
    allow_busy: bool = False,
    skip_scoring: bool = False,
) -> dict[str, Any]:
    """Execute (or resume) the full $0 M4 Max MLX search + dual-pilot anti-Goodhart sprint."""
    out_dir.mkdir(parents=True, exist_ok=True)
    host_info = (
        check_mlx_host_safety(allow_busy=allow_busy)
        if device == "mlx"
        else {"device": device}
    )
    cfg = config or DeckSearchConfig()

    sibling_cache = (
        ROOT.parent / "c6186e-stage-2-test/.runs/stage2_closed_loop_build_play/cache"
    )
    cache_dir = out_dir / "cache"
    geo_path = resolve_checkpoint(
        GEO_FAST_U2500,
        cache_dir,
        filename="geo_fast_u2500.safetensors",
        explicit=geo_fast_path,
        fallback_paths=(sibling_cache / "geo_fast_u2500.safetensors",),
    )
    tla_path = resolve_checkpoint(
        TLA_PURE_RL_S91002,
        cache_dir,
        filename="tla_pure_rl_s91002.safetensors",
        explicit=tla_pure_rl_path,
        fallback_paths=(sibling_cache / "tla_pure_rl_s91002.safetensors",),
    )

    pools_by_set: dict[Population, tuple[Pool, ...]] = {
        pop: playable_population_pools(pop, "held_out")[:pools_per_set] for pop in sets
    }
    search_records: dict[Population, dict[str, Any]] = {}

    # Phase 1: Search all 4 stages per set (resumable per set).
    evaluator = None
    scorer = None
    for set_idx, pop in enumerate(sets):
        search_file = out_dir / f"search_{pop.lower()}.json"
        if search_file.is_file():
            loaded = json.loads(search_file.read_text(encoding="utf-8"))
            if loaded.get("num_pools") == len(pools_by_set[pop]):
                print(f"[resume] Loaded saved search results for {pop} ({search_file})")
                search_records[pop] = loaded
                continue
        if evaluator is None:
            print(f"[load] Loading geo-fast u2500 ({device}/{precision}) for search...")
            evaluator = load_evaluator(geo_path, precision, device=device)  # type: ignore[arg-type]
            scorer = make_policy_batch_scorer(evaluator, streams=cfg.streams)
        print(
            f"[search] Running Stages A/B/C/D on {pop} ({len(pools_by_set[pop])} pools)..."
        )
        rec = run_search_for_set(
            pop,
            pools_by_set[pop],
            scorer=scorer,
            config=cfg,
            seed_offset=set_idx * 1_000_000,
        )
        atomic_json(search_file, rec, overwrite=True)
        search_records[pop] = rec
        for stage in STAGE_NAMES:
            st = rec["stages"][stage]
            print(
                f"  {pop} {stage:<26s}: {st['wall_seconds']:6.1f}s "
                f"({st['seconds_per_pool']:4.1f}s/pool, full={st['full_games']}, "
                f"trunc={st['truncated_games']}, lands={st['diagnostics']['mean_land_count']:.2f}, "
                f"colors={st['diagnostics']['mean_spell_colors']:.2f}, "
                f"stop40={st['diagnostics']['stop_at_40_rate']:.0%})"
            )

    # Free search evaluator before replay-verified play_deals creates its PolicyCache.
    evaluator = None
    scorer = None

    # Save reusable zero-human ExIt distillation dataset from Stage C winners.
    exit_dataset_path = export_stage_c_exit_dataset(
        out_dir / "stage_c_exit_dataset.json", search_records, pools_by_set
    )
    print(f"[export] Saved Stage C zero-human ExIt dataset -> {exit_dataset_path}")

    if skip_scoring:
        return {"host": host_info, "search_records": search_records}

    # Phase 2: Dual-pilot replay-verified anti-Goodhart scoring vs 7-win human builds.
    referees = (
        ("geo-fast-u2500", _local_checkpoint_player(geo_path, name="geo-fast-u2500")),
        (
            "tla-pure-rl-s91002",
            _local_checkpoint_player(tla_path, name="tla-pure-rl-s91002"),
        ),
    )

    score_records: dict[str, dict[Population, dict[StageName, dict[str, Any]]]] = {
        ref_name: {} for ref_name, _ in referees
    }
    for ref_name, pilot in referees:
        for pop in sets:
            score_records[ref_name][pop] = {}
            pop_sha = corpus_input(pop).sha256
            pools = pools_by_set[pop]
            for stage in STAGE_NAMES:
                score_file = out_dir / f"score_{ref_name}_{pop.lower()}_{stage}.json"
                if score_file.is_file():
                    loaded_score = json.loads(score_file.read_text(encoding="utf-8"))
                    if len(loaded_score.get("per_pool_scores", ())) == len(pools):
                        score_records[ref_name][pop][stage] = loaded_score
                        print(
                            f"[resume] {ref_name} | {pop} | {stage:<26s}: "
                            f"{loaded_score['mean']:.1%} "
                            f"[{loaded_score['ci_lower']:.1%}, {loaded_score['ci_upper']:.1%}]"
                        )
                        continue
                built_decks = [
                    _deserialize_candidate(row).to_deck(pool.cards, verify=True)
                    for row, pool in zip(
                        search_records[pop]["stages"][stage]["decks"],
                        pools,
                        strict=True,
                    )
                ]
                res = score_stage_vs_human(
                    pop,
                    stage,
                    pools,
                    built_decks,
                    referee_name=ref_name,
                    pilot_player=pilot,
                    population_sha256=pop_sha,
                    seed_base=EVAL_DEAL_SEEDS[pop],
                    precision=precision,
                    device=device,
                    deal_repeats=deal_repeats,
                )
                row_dict = {
                    "population": res.population,
                    "stage": res.stage,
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
                atomic_json(score_file, row_dict, overwrite=True)
                score_records[ref_name][pop][stage] = row_dict
                print(
                    f"[score]  {ref_name} | {pop} | {stage:<26s}: "
                    f"{res.mean:.1%} [{res.ci_lower:.1%}, {res.ci_upper:.1%}] "
                    f"({res.valid_legs}/{res.expected_legs} legs, {res.wall_seconds:.1f}s)"
                )

    summary = _aggregate_summary(search_records, score_records, sets=sets)
    summary["host"] = host_info
    summary["exit_dataset_path"] = str(exit_dataset_path)
    atomic_json(out_dir / "summary.json", summary, overwrite=True)
    return summary


# ---------------------------------------------------------------------------
# Fast local smoke (verifies every stage, legality, dual scoring, and export)


def run_smoke(
    *, device: str = "mlx", precision: EvalPrecision = "bf16"
) -> dict[str, Any]:
    """End-to-end smoke on 2 real TLA pools with tiny budgets (takes ~10-20s)."""
    smoke_dir = ROOT / ".runs" / f"{EXPERIMENT}_smoke"
    if smoke_dir.exists():
        shutil.rmtree(smoke_dir)
    smoke_cfg = DeckSearchConfig(
        max_candidates=6,
        stage_b_r1_opponents=1,
        stage_b_r2_opponents=2,
        stage_b_r3_deals=1,
        stage_c_rounds=1,
        stage_c_elite0_neighbors=(2,),
        stage_c_elite1_neighbors=(1,),
        stage_c_final_deals=1,
        stage_d_value_steps=8,
        stage_d_r1_opponents=2,
        stage_d_swap_neighbors_e0=2,
        stage_d_swap_neighbors_e1=1,
        stage_d_final_deals=1,
        full_game_max_steps=40,
        streams=32,
        seed=354_999,
    )
    summary = run_full_sprint(
        out_dir=smoke_dir,
        sets=("TLA",),
        pools_per_set=2,
        config=smoke_cfg,
        device=device,
        precision=precision,
        deal_repeats=1,
        allow_busy=True,
    )
    for stage in STAGE_NAMES:
        diag = summary["per_set_search"]["TLA"]["stages"][stage]["diagnostics"]
        assert diag["stop_at_40_rate"] == 1.0, (stage, diag)
    assert Path(summary["exit_dataset_path"]).is_file()
    return summary


def main(argv: Sequence[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)

    p_smoke = sub.add_parser("smoke", help="Fast 2-pool end-to-end smoke check")
    p_smoke.add_argument("--device", default="mlx")
    p_smoke.add_argument("--precision", default="bf16")

    p_run = sub.add_parser("run", help="Run full $0 M4 Max MLX search + scoring sprint")
    p_run.add_argument("--out-dir", type=Path, default=DEFAULT_RUN_DIR)
    p_run.add_argument("--sets", nargs="+", default=list(EVAL_SETS))
    p_run.add_argument("--pools-per-set", type=int, default=POOLS_PER_SET)
    p_run.add_argument("--device", default=os.environ.get("MANABOT_EVAL_DEVICE", "mlx"))
    p_run.add_argument("--precision", default="bf16")
    p_run.add_argument("--deal-repeats", type=int, default=DEAL_REPEATS)
    p_run.add_argument("--streams", type=int, default=128)
    p_run.add_argument("--geo-fast", type=Path, default=None)
    p_run.add_argument("--tla-pure-rl", type=Path, default=None)
    p_run.add_argument("--skip-scoring", action="store_true")
    p_run.add_argument("--allow-busy", action="store_true")

    args = parser.parse_args(argv)
    if args.command == "smoke":
        summary = run_smoke(device=args.device, precision=args.precision)
        print("SMOKE OK:", json.dumps(summary["pooled_vs_human"], indent=2))
        return 0

    cfg = DeckSearchConfig(streams=args.streams)
    summary = run_full_sprint(
        out_dir=args.out_dir,
        sets=tuple(args.sets),
        pools_per_set=args.pools_per_set,
        config=cfg,
        device=args.device,
        precision=args.precision,
        deal_repeats=args.deal_repeats,
        geo_fast_path=args.geo_fast,
        tla_pure_rl_path=args.tla_pure_rl,
        allow_busy=args.allow_busy,
        skip_scoring=args.skip_scoring,
    )
    print(json.dumps(summary["pooled_vs_human"], indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
