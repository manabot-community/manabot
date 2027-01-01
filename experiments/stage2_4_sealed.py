"""Zero-human six-pack Sealed ExIt, cached Stage C search and paired local scoring.

Etude trains three builders and tracks their greedy endpoints. The local panel
decodes each endpoint once, selects on separate games and scores the same
three readouts under each referee. Every resampling block is a whole pool.
"""

import argparse
from collections.abc import Sequence
from dataclasses import asdict, dataclass
from decimal import Decimal
from functools import cache, lru_cache
from itertools import batched, combinations
import json
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
from time import perf_counter
from typing import Literal

from etude import Resources
from etude.checkpoints import CheckpointRecord, CheckpointRef
from etude.eval.records import Benchmark, CheckpointPlayer, Environment, Match, Seating
from etude.eval.result import Emit, Result
from etude.experiment_state import stored_state
from etude.jobs import EvalJob, ExperimentState, TrainingJob
from etude.records import ArtifactRef
from etude.report import Curve, Matches, Report, Score, Series, markdown_file
from etude.run import RunListing, as_storage
from etude.spec import Variable
from etude.train.tracking import track
import numpy as np
from pydantic import Field
import torch

from experiments import stage2_3_deckbuilder as draft
from manabot.backends.torch.arrays import to_numpy
from manabot.backends.torch.checkpoint import (
    load_policy,
    save_policy,
    seed as seed_torch,
)
from manabot.backends.torch.circular_mdlm_deck_builder import (
    CandidateBuilds,
    CardRulesEncoder,
    CircularMdlmConfig,
    CircularMdlmDeckBuilder,
    WubrgCardBatch,
    circular_mdlm_distillation_loss,
    encode_packed_decks,
    evaluate_latent_z_diagnostics,
    load_circular_builder,
    pack_deck_specs,
    rollout_candidate_builds,
)
from manabot.backends.torch.policy import Policy
from manabot.data import ROOT
from manabot.env.decision_settings import DecisionSettings
from manabot.eval.agents import local_checkpoint_ref
from manabot.eval.batch_play import play_deals
from manabot.eval.pairing import PairingSpec
from manabot.eval.results import bootstrap_mean_interval
from manabot.eval.tla_trophy_deals import scoring_sources
from manabot.experiment.setup import machine_setup
from manabot.infra.artifacts import fetch_etude_checkpoint
from manabot.infra.config import validate_training_head_width
from manabot.infra.files import atomic_json
from manabot.infra.identity import StrictModel, canonical_sha256, file_sha256
from manabot.infra.provenance import source_bundle_sha256
from manabot.policy.config import PolicyConfig
from manabot.policy.rows import PolicySpace
from manabot.pools import Population
from manabot.sim.matchup import DeckMatchup
from manabot.sim.registration import EvalPrecision
from manabot.training.deck_build_env import (
    DeckSpec,
    PoolBuildInfo,
    TwoStageLimitedBuildBatch,
    deck_spec_to_deck,
    mode_diversity_metrics,
    rank_pool_two_color_cores,
    sample_two_color_core_deck,
)
from manabot.training.loops.circular_deckbuilder_loop import (
    CircularSprintConfig,
    LadderRung,
    build_circular_decks_for_pools,
    run_circular_deckbuilder_sprint,
    rung_plan_mode,
)
from manabot.training.loops.self_play import CLOCKS
from manabot.training.sealed_pools import (
    EVAL_SETS,
    EXTENDED_EVAL_SETS,
    TRAIN_SETS,
    CrossedDeal,
    PlayCrossed,
    SealedOracleConfig,
    deal_sealed_pools,
    run_sealed_stage_c_oracle,
)
import managym

NAME = "stage2_4_sealed"
PROFILE = "sealed-circular-profile"
LATENT = "sealed-circular-latent-z-multimode"
NO_PLAN = "sealed-circular-no-plan"
ARMS: dict[str, LadderRung] = {
    PROFILE: "mdlm-circular-profile",
    LATENT: "mdlm-circular-latent-z",
    NO_PLAN: "mdlm-circular-no-plan",
}
SEEDS = (96001, 96002)
ACTIVE_SECONDS = 14_400.0
TRAIN_POOLS_PER_SET = 100
EVAL_POOLS_PER_SET = 32
ARM_RESOURCES = Resources(vram_gb=10, ram_gb=12, vcpus=4)
SMOKE_MODEL = PolicyConfig(width=32, heads=4, depth=1, program_depth=1)
GEO = "geo-fast-u2500"
TLA = "tla-pure-rl-s91002"
ORACLE_DIR = Path(".runs/stage2_4_sealed_oracle")
DECODE_BATCH_SIZE = 8
CROSSED_LEGS = (0, 3)
SCORING_SEED = 2_000_000
READOUTS = ("greedy", "best-of-4", "oracle-of-4")
type RefereeDevice = Literal["mlx", "cpu"]


class JobConfig(StrictModel):
    arm: Literal[
        "sealed-circular-profile",
        "sealed-circular-latent-z-multimode",
        "sealed-circular-no-plan",
    ]
    smoke: bool = False
    active_seconds: float = Field(default=ACTIVE_SECONDS, gt=0)

    def to_sprint_config(self) -> CircularSprintConfig:
        rung = ARMS[self.arm]
        latent = self.arm == LATENT
        policy = SMOKE_MODEL if self.smoke else draft.MODEL
        validate_training_head_width(policy.width, policy.heads)
        builder = CircularMdlmConfig(
            plan_mode=rung_plan_mode(rung),
            width=64 if self.smoke else 256,
            set_depth=2 if self.smoke else 4,
            syntax_dim=32 if self.smoke else 64,
            jepa_enabled=True,
            jepa_target_dim=2 * policy.width,
            prior_balance_weight=0.50 if latent else 0,
            prior_repulsion_weight=0.50 if latent else 0,
            prior_repulsion_margin=1.0 if latent else 0,
        )
        builder.validate_heads()
        return CircularSprintConfig(
            rung=rung,
            policy=policy,
            builder=builder,
            zero_human=True,
            bc_steps=0,
            exploratory_core_ranks=6,
            distill_distinct_runnerup=True,
            gen0_prior_modes=latent,
            kl_warmup_cycles=20 if latent else 0,
            active_seconds=self.active_seconds,
            device="cpu" if self.smoke else "cuda",
            max_cycles=1 if self.smoke else 10_000,
            pools_per_cycle=1 if self.smoke else 4,
            arena_max_steps=600 if self.smoke else 4000,
            arena_threads=1 if self.smoke else 2,
            arena_streams=24 if self.smoke else 128,
            prescreen_mutations=2 if self.smoke else 8,
            distill_steps_per_cycle=1 if self.smoke else 4,
            distill_prefixes=1 if self.smoke else 4,
            distill_batch_size=4 if self.smoke else 12,
            v_deck_steps_per_cycle=1 if self.smoke else 4,
            v_deck_batch_size=4 if self.smoke else 32,
            jepa_steps_per_cycle=1 if self.smoke else 4,
            jepa_batch_size=4 if self.smoke else 64,
        )


def train(config: JobConfig) -> None:
    with track(clocks=CLOCKS, config=config, strict=True) as run:
        pools = {
            pop: deal_sealed_pools(
                pop, seed=97000, count=1 if config.smoke else TRAIN_POOLS_PER_SET
            )
            for pop in TRAIN_SETS
        }
        metrics = run_circular_deckbuilder_sprint(
            config.to_sprint_config(),
            run,
            pools,
            pretrained_pilot=None
            if config.smoke
            else run.input(draft.GEO_FAST_INPUT_NAME),
        )
        if config.smoke:
            if metrics["build/stop_at_40_rate"] != 1 or metrics["jepa/loss"] <= 0:
                raise ValueError("incomplete Sealed smoke training")
            atomic_json(run.out / "smoke.json", metrics)


def training_jobs() -> list[TrainingJob[JobConfig]]:
    offline = os.environ.get("MANABOT_SEALED_SMOKE") == "1"
    return [
        TrainingJob(
            name=arm,
            train=train,
            config=JobConfig(arm=arm, smoke=offline),
            smoke=JobConfig(arm=arm, smoke=True),
            seeds=SEEDS,
            max_usd=Decimal("2.50"),
            max_hours=6.0,
            resources=ARM_RESOURCES,
            repo=str(ROOT),
            inputs=() if offline else (draft.geo_fast_input(),),
            setup=machine_setup(" --extra artifacts"),
            extras=("artifacts",),
            environment=(
                Variable(name="OMP_NUM_THREADS", value="2"),
                Variable(name="MKL_NUM_THREADS", value="2"),
                Variable(
                    name="PYTORCH_CUDA_ALLOC_CONF", value="expandable_segments:True"
                ),
            ),
        )
        for arm in ARMS
    ]


def report() -> Report:
    return Report(
        title="Can a four-mode latent plan find stronger Sealed decks?",
        summary="Three zero-human Circular MDLM arms on six-pack pools. Two seeds per arm, $15 cap. Local dual-referee scoring pending.",
        tier="experiment",
        verdict="deferred",
        baseline=PROFILE,
        tags=("sealed", "deckbuilding", "circular-mdlm", "latent-plan", "exit", "jepa"),
        revisit=(
            "Compare greedy and ranked decks under both referees after all six runs.",
        ),
        body=markdown_file("reports/stage2_4_sealed.md"),
        score=Score(table="plays", value="score", reference=0.5, range=(0, 1)),
        clock="training_seconds",
        evals=tuple(
            Curve(
                title=f"{pop} greedy vs Stage C",
                matches=Matches(tag=f"sealed-{pop.lower()}"),
            )
            for pop in EVAL_SETS
        ),
        ml=(
            Series(
                title="Search and greedy policy",
                keys=(
                    "build/winner_win_rate",
                    "build/policy_win_rate",
                    "build/search_lift",
                ),
            ),
            Series(title="Learning", keys=("distill/total", "v_deck/mse", "jepa/loss")),
            Series(
                title="Posterior assignments",
                keys=tuple(f"distill/z_mode_usage_{k}" for k in range(4)),
            ),
            Series(
                title="Mode health",
                keys=(
                    "distill/z_same_pool_separation",
                    "distill/z_mode_entropy",
                    "distill/z_mode_marginal_entropy",
                    "distill/z_balance",
                ),
            ),
            Series(
                title="Gen 0 wins",
                keys=tuple(f"exit/mode_score_{k}" for k in range(4))
                + ("exit/nonargmax_mode_win_share",),
            ),
        ),
    )


def check_mlx_host_safety(*, allow_busy: bool = False) -> None:
    os.environ["ETUDE_EVAL_WORKERS"] = "1"
    # Allow 12 GiB beyond the host reserve for model, vector slots, and Metal cache.
    draft.check_mlx_host_safety(allow_busy=allow_busy, expected_bytes=12 * 2**30)


def _verified(ref: ArtifactRef, directory: Path, local: Path | None = None) -> Path:
    directory.mkdir(parents=True, exist_ok=True)
    dest = directory / f"{ref.sha256}.safetensors"
    if local is not None or dest.is_file():
        ref = ref.model_copy(update={"uri": (local or dest).resolve().as_uri()})
    return fetch_etude_checkpoint(ref, dest)


def _player(
    name: str, ref: CheckpointRef, directory: Path, local: Path | None
) -> CheckpointPlayer:
    path = _verified(ref.artifact, directory, local)
    return CheckpointPlayer(name=name, checkpoint=local_checkpoint_ref(path))


def _infos(pop: Population, count: int) -> list[PoolBuildInfo]:
    if pop not in EXTENDED_EVAL_SETS:
        raise ValueError(f"not a held-out Sealed set: {pop}")
    return [
        PoolBuildInfo.from_pool(pool)
        for pool in deal_sealed_pools(pop, seed=98000, count=count)
    ]


def _pairing(
    a: managym.Deck, b: managym.Deck, seed: int, precision: EvalPrecision
) -> PairingSpec:
    return PairingSpec(
        matchup=DeckMatchup(
            population_sha256=managym.world_identity()["card_digest"],
            entries=("sealed-a", "sealed-b"),
            lists=(a, b),
            decklists="closed",
        ),
        arena=NAME,
        deal=seed,
        game_seconds=120,
        precision=precision,
        matchup_mode="cross",
        leg_indices=CROSSED_LEGS,
    )


def _referee(
    player: CheckpointPlayer, device: RefereeDevice, precision: EvalPrecision
) -> PlayCrossed:
    """Return both scores for deck A per crossed deal in request order."""

    def play(deals: Sequence[CrossedDeal]) -> np.ndarray:
        scores = np.full((len(deals), 2), np.nan)
        matches = [
            Match(players=(player, player), config={"deal": seed}, games=1, index=i)
            for i, (_, _, seed) in enumerate(deals)
        ]

        def emit(match: Match, outcome: Result | Exception) -> None:
            if isinstance(outcome, Exception):
                raise outcome
            for row in outcome.tables["plays"]:
                if row["seat"] == 0 and row["valid"] and row["score"] is not None:
                    scores[match.index, CROSSED_LEGS.index(row["game"])] = row["score"]

        play_deals(
            matches,
            emit,
            lambda m: _pairing(*deals[m.index], precision),
            device=device,
            slots=min(96, 2 * len(matches)),
            replay_workers=2,
        )
        if not np.isfinite(scores).all():
            raise ValueError("incomplete crossed Sealed deal")
        return scores

    return play


@cache
def _scoring_digest() -> str:
    return source_bundle_sha256(
        [
            *scoring_sources(),
            Path(__file__).resolve(),
            ROOT / "manabot/training/sealed_pools.py",
            ROOT / "manabot/training/deck_build_env.py",
            ROOT / "manabot/training/loops/circular_deckbuilder_loop.py",
        ]
    )


class OracleCache(StrictModel):
    identity: str
    decks: tuple[DeckSpec, ...]
    games: int
    seconds: float


def _oracle(
    directory: Path,
    pop: Population,
    infos: Sequence[PoolBuildInfo],
    *,
    pilot_sha: str,
    device: RefereeDevice,
    precision: EvalPrecision,
    play: PlayCrossed | None = None,
    config: SealedOracleConfig = SealedOracleConfig(),
) -> OracleCache:
    path = directory / f"{pop}.json"
    identity = canonical_sha256(
        {
            "pools": [(i.pool_id, i.pool_cards) for i in infos],
            "cards": managym.world_identity()["card_digest"],
            "pilot": pilot_sha,
            "device": device,
            "precision": precision,
            "config": asdict(config),
            "source": _scoring_digest(),
        }
    )
    saved = OracleCache(identity=identity, decks=(), games=0, seconds=0.0)
    if path.is_file():
        saved = OracleCache.model_validate_json(path.read_bytes())
        if saved.identity != identity or len(saved.decks) > len(infos):
            raise ValueError(f"Sealed oracle identity mismatch in {path}")
        for info, spec in zip(infos[: len(saved.decks)], saved.decks, strict=True):
            if spec.total_cards != 40:
                raise ValueError(f"invalid Stage C deck for {info.pool_id}")
            deck_spec_to_deck(info, spec)
        if len(saved.decks) == len(infos):
            return saved
    decks = list(saved.decks)
    games, elapsed = saved.games, saved.seconds
    if play is None:
        raise ValueError(f"missing or incomplete {path}, run oracle-build first")

    def counted_play(deals: Sequence[CrossedDeal]) -> np.ndarray:
        nonlocal games
        scores = play(deals)
        games += scores.size
        return scores

    directory.mkdir(parents=True, exist_ok=True)
    start = perf_counter()
    for i in range(len(decks), len(infos)):
        decks.append(
            run_sealed_stage_c_oracle(
                infos[i], counted_play, seed=99000 + i, config=config
            )
        )
        saved = OracleCache(
            identity=identity,
            decks=tuple(decks),
            games=games,
            seconds=elapsed + perf_counter() - start,
        )
        atomic_json(path, saved.model_dump(mode="json"))
    return saved


def _endpoints(state: ExperimentState) -> dict[tuple[str, int], CheckpointRecord]:
    latest: dict[tuple[str, int], CheckpointRecord] = {}
    for run in state.runs:
        if run.launch not in ARMS or run.seed not in SEEDS:
            continue
        key = (run.launch, run.seed)
        for ckpt in run.checkpoints:
            if ckpt.role != "builder" or ckpt.at["updates"] == 0:
                continue
            if (
                key not in latest
                or ckpt.at["training_seconds"] > latest[key].at["training_seconds"]
            ):
                latest[key] = ckpt
    return latest


@dataclass(frozen=True)
class Slate:
    candidates: CandidateBuilds
    values: tuple[float, ...]
    diversity: dict[str, float]


@torch.no_grad()
def _decode(
    builder: CircularMdlmDeckBuilder,
    encoder: CardRulesEncoder,
    infos: Sequence[PoolBuildInfo],
    seed: int,
) -> list[Slate]:
    builder.eval()
    encoder.eval()
    gen = torch.Generator(device=encoder.device).manual_seed(seed)
    slates = []
    for chunk in batched(infos, DECODE_BATCH_SIZE):
        batch = TwoStageLimitedBuildBatch.from_pools(chunk)
        vecs = encoder.encode_definitions(batch.unique_def_ids, perm_id=0)
        candidates = rollout_candidate_builds(builder, vecs, batch, k=4, generator=gen)
        pairs = [
            (info, spec)
            for info, row in zip(chunk, candidates, strict=True)
            for spec in row.specs
        ]
        # Repeating a pool for each candidate preserves first-seen card order.
        packed = pack_deck_specs(pairs)
        assert packed.unique_def_ids == batch.unique_def_ids
        _, predictions = encode_packed_decks(builder, vecs, packed)
        values = to_numpy(predictions).reshape(len(chunk), 4)
        if not np.isfinite(values).all():
            raise ValueError("nonfinite V_deck prediction")
        for info, row, scores in zip(chunk, candidates, values, strict=True):
            if any(spec.total_cards != 40 for spec in row.specs):
                raise ValueError(f"failed stop@40 for {info.pool_id}")
            slates.append(
                Slate(
                    row, tuple(scores.tolist()), mode_diversity_metrics(info, row.specs)
                )
            )
    return slates


def _rank_zero(info: PoolBuildInfo, index: int) -> DeckSpec:
    depth = rank_pool_two_color_cores(info)[0][1]
    return sample_two_color_core_deck(
        info,
        np.random.default_rng(99000 + index),
        core_rank=0,
        allow_splash=False,
        total_lands=max(17, 40 - depth),
    )


def _play_panel(
    play: PlayCrossed,
    infos: Sequence[PoolBuildInfo],
    baselines: Sequence[DeckSpec],
    slates: dict[str, list[Slate]],
) -> tuple[dict[str, list[float]], dict[str, list[dict]], int]:
    """Select against Stage C, then play the chosen builds on two fresh crossed deals.

    A shared cache collapses identical matchups across readouts. Ties go to
    the first candidate (highest prior probability for the latent arm).
    """
    type Edge = tuple[int, DeckSpec, DeckSpec]
    n = len(infos)
    games = 0

    @cache
    def deck(i: int, spec: DeckSpec) -> managym.Deck:
        return deck_spec_to_deck(infos[i], spec)

    def measure(edges: Sequence[Edge], base: int) -> dict[Edge, float]:
        nonlocal games
        scores = {}
        for chunk in batched(dict.fromkeys(edges), 48):
            deals = [
                (deck(i, a), deck(i, b), base + 2 * i + repeat)
                for i, a, b in chunk
                for repeat in range(2)
            ]
            outcomes = play(deals)
            games += outcomes.size
            points = outcomes.reshape(len(chunk), 4).mean(axis=1)
            scores.update(zip(chunk, points.tolist(), strict=True))
        return scores

    trials = [
        (i, spec, baselines[i])
        for rows in slates.values()
        for i, row in enumerate(rows)
        for spec in row.candidates.specs
    ]
    selection = measure(trials, 1_000_000)
    picks = {}
    diagnostics = {}
    for arm, rows in slates.items():
        diagnostics[arm] = []
        for i, row in enumerate(rows):
            candidates = row.candidates.specs
            rates = [selection[i, spec, baselines[i]] for spec in candidates]
            indexes = {
                "greedy": 0,
                "best-of-4": int(np.argmax(row.values)),
                "oracle-of-4": int(np.argmax(rates)),
            }
            for name, k in indexes.items():
                picks[arm, name, i] = candidates[k]
            diagnostics[arm].append(
                {
                    "pool": infos[i].pool_id,
                    "mode_ids": row.candidates.mode_ids,
                    "v_deck": row.values,
                    "selection": rates,
                    "picks": indexes,
                    "diversity": row.diversity,
                }
            )

    panel: dict[str, list[Edge]] = {
        "stage-c/vs-core": [
            (i, baseline, _rank_zero(infos[i], i))
            for i, baseline in enumerate(baselines)
        ],
    }
    for name in READOUTS:
        for arm in slates:
            panel[f"{name}/{arm}/vs-stage-c"] = [
                (i, picks[arm, name, i], baselines[i]) for i in range(n)
            ]
        for a, b in combinations(slates, 2):
            panel[f"{name}/{a}/vs-{b}"] = [
                (i, picks[a, name, i], picks[b, name, i]) for i in range(n)
            ]
    scores = measure([edge for edges in panel.values() for edge in edges], SCORING_SEED)
    results = {name: [scores[e] for e in edges] for name, edges in panel.items()}

    def contrast(key: str, a: str, b: str) -> None:
        results[key] = [x - y for x, y in zip(results[a], results[b], strict=True)]

    for arm in slates:
        for b, a in combinations(READOUTS, 2):
            contrast(
                f"delta/{arm}/{a}-minus-{b}",
                f"{a}/{arm}/vs-stage-c",
                f"{b}/{arm}/vs-stage-c",
            )
    for name in READOUTS:
        for a, b in combinations(slates, 2):
            contrast(
                f"delta/{name}/{a}-minus-{b}",
                f"{name}/{a}/vs-stage-c",
                f"{name}/{b}/vs-stage-c",
            )
    return results, diagnostics, games


def _intervals(results: dict[str, list[float]]) -> dict:
    n = len(results["stage-c/vs-core"])
    indices = np.random.default_rng(96000).integers(n, size=(2000, n))
    intervals = {
        name: bootstrap_mean_interval(rows, indices).model_dump()
        for name, rows in results.items()
    }
    return {
        "pools": n,
        "intervals": intervals,
        "stage_c": "oracle"
        if intervals["stage-c/vs-core"]["lower"] > 0.5
        else "search baseline",
    }


def _evaluate(
    *,
    source: str | Path,
    oracle_dir: Path,
    out: Path,
    sets: Sequence[Population],
    count: int,
    referees: dict[str, CheckpointPlayer],
    device: RefereeDevice,
    precision: EvalPrecision,
    smoke: bool = False,
) -> dict:
    listing = RunListing.read(as_storage(source), experiments=[NAME])
    endpoints = _endpoints(stored_state(listing, NAME))
    seeds = SEEDS[:1] if smoke else SEEDS
    missing = [(a, s) for a in ARMS for s in seeds if (a, s) not in endpoints]
    if missing:
        raise ValueError(f"missing trained Sealed builders: {missing}")
    pools = {pop: _infos(pop, count) for pop in sets}
    pilot = referees["smoke-pilot" if smoke else GEO]
    oracles = {
        pop: _oracle(
            oracle_dir,
            pop,
            infos,
            pilot_sha=pilot.checkpoint.artifact.sha256,
            device=device,
            precision=precision,
            config=SMOKE_SEARCH if smoke else SealedOracleConfig(),
        )
        for pop, infos in pools.items()
    }
    preliminary = (
        smoke
        or count < EVAL_POOLS_PER_SET
        or not set(EVAL_SETS).issubset(sets)
        or any(
            endpoints[a, s].at["training_seconds"] < ACTIVE_SECONDS
            for a in ARMS
            for s in seeds
        )
    )
    primary = set(EVAL_SETS).intersection(sets) or set(sets)
    summary = {
        "preliminary": preliminary,
        "pooled_sets": sorted(primary),
        "pools": count * len(sets),
        "oracle": {
            pop: cache.model_dump(exclude={"decks"}) for pop, cache in oracles.items()
        },
        "referees": {
            name: p.checkpoint.artifact.sha256 for name, p in referees.items()
        },
        "device": device,
        "precision": precision,
        "seeds": {},
    }
    probes = [
        (info, spec)
        for pop, infos in pools.items()
        if pop in primary
        for info, spec in zip(infos, oracles[pop].decks, strict=True)
    ]
    if smoke:
        # A one-pool game panel cannot fit five folds. Exercise the probe on five held-out cores.
        probes = [
            (info, _rank_zero(info, i)) for i, info in enumerate(_infos("FDN", 5))
        ]
    for seed in seeds:
        scores = {}
        builders = {}
        panels = {pop: {} for pop in sets}
        for arm in ARMS:
            ckpt = endpoints[arm, seed]
            path = _verified(ckpt.artifact, out / "builders")
            builder, encoder, meta = load_circular_builder(
                path, device="cpu" if device == "cpu" else "mps"
            )
            if meta["rung"] != ARMS[arm]:
                raise ValueError(f"unexpected rung for {arm}")
            for pop, infos in pools.items():
                panels[pop][arm] = _decode(
                    builder,
                    encoder,
                    infos,
                    seed + 10_000 * EXTENDED_EVAL_SETS.index(pop),
                )
            diversity = [
                row.diversity
                for pop, panel in panels.items()
                if pop in primary
                for row in panel[arm]
            ]
            builders[arm] = {
                "sha256": ckpt.artifact.sha256,
                "clocks": ckpt.at,
                "probe": evaluate_latent_z_diagnostics(
                    builder, encoder, probes, batch_size=8
                )
                if len(probes) >= 5
                else {},
                "diversity": {
                    key: float(np.mean([row[key] for row in diversity]))
                    for key in diversity[0]
                },
            }
            del builder, encoder
        for name, player in referees.items():
            play = _referee(player, device, precision)
            pooled: dict[str, list[float]] = {}
            tables = {}
            for pop, panel in panels.items():
                start = perf_counter()
                rows, diagnostics, games = _play_panel(
                    play, pools[pop], oracles[pop].decks, panel
                )
                tables[pop] = {
                    **_intervals(rows),
                    "games": games,
                    "seconds": perf_counter() - start,
                }
                atomic_json(
                    out / f"{name}-{seed}-{pop}.json",
                    {"scores": rows, "candidates": diagnostics},
                )
                if pop in primary:
                    for key, points in rows.items():
                        pooled.setdefault(key, []).extend(points)
            scores[name] = {**tables, "pooled": _intervals(pooled)}
        summary["seeds"][str(seed)] = {"builders": builders, "scores": scores}
        atomic_json(out / "summary.json", summary)
    return summary


# The Etude curve uses the same default held-out deals and cached search decks.
class SealedDeal(StrictModel):
    population: Population
    pool: int
    repeat: int
    builder: ArtifactRef


@lru_cache(maxsize=3)
def _greedy_pairs(
    pop: Population, artifact_json: str
) -> list[tuple[managym.Deck, managym.Deck]]:
    infos = _infos(pop, EVAL_POOLS_PER_SET)
    oracle = _oracle(
        ORACLE_DIR,
        pop,
        infos,
        pilot_sha=draft.GEO_FAST_SHA256,
        device="mlx",
        precision="bf16",
    )
    path = _verified(
        ArtifactRef.model_validate_json(artifact_json),
        Path(os.environ["ETUDE_OUTPUT_DIR"]) / "builders",
    )
    builder, encoder, _ = load_circular_builder(path, device="mps")
    _, decks = build_circular_decks_for_pools(
        builder, encoder, infos, device=encoder.device, batch_size=DECODE_BATCH_SIZE
    )
    return [
        (deck, deck_spec_to_deck(info, spec))
        for info, deck, spec in zip(infos, decks, oracle.decks, strict=True)
    ]


def play_builder_batch(
    matches: Sequence[Match[SealedDeal]], emit: Emit[SealedDeal]
) -> None:
    check_mlx_host_safety()

    def pairing(match: Match[SealedDeal]) -> PairingSpec:
        deal = SealedDeal.model_validate(match.config)
        a, b = _greedy_pairs(deal.population, deal.builder.model_dump_json())[deal.pool]
        return _pairing(a, b, SCORING_SEED + 2 * deal.pool + deal.repeat, "bf16")

    play_deals(matches, emit, pairing, device="mlx", slots=96, replay_workers=2)


def eval_jobs(state: ExperimentState) -> list[EvalJob]:
    endpoints = _endpoints(state)
    if not endpoints:
        return []
    player = CheckpointPlayer(name=GEO, checkpoint=draft.GEO_FAST_U2500)
    environment = Environment(
        name=NAME,
        config={"cards": managym.world_identity()["card_digest"]},
        files=_scoring_digest(),
    )
    return [
        EvalJob(
            play_batch=play_builder_batch,
            checkpoints=(),
            workers=1,
            max_hours=2.0,
            max_attempts=1,
            tournament=Benchmark(
                name=f"{arm}-s{seed}-u{int(ckpt.at['updates'])}",
                environment=environment,
                seatings=tuple(
                    Seating(
                        name=f"{pop.lower()}-{i}-{repeat}",
                        players=(player, player),
                        games=1,
                        config=SealedDeal(
                            population=pop, pool=i, repeat=repeat, builder=ckpt.artifact
                        ),
                        tags=(f"sealed-{pop.lower()}", arm),
                    )
                    for pop in EVAL_SETS
                    for i in range(EVAL_POOLS_PER_SET)
                    for repeat in range(2)
                ),
            ),
        )
        for (arm, seed), ckpt in sorted(endpoints.items())
    ]


def paired_targets(rng: np.random.Generator) -> list[tuple[PoolBuildInfo, DeckSpec]]:
    """Fixed six-pool fixture from the CPU mode study, two disjoint cores per pool."""
    pairs = []
    for pool in deal_sealed_pools("SPM", seed=99, count=6):
        info = PoolBuildInfo.from_pool(pool)
        cores = rank_pool_two_color_cores(info)
        other = next(
            i
            for i, (colors, _) in enumerate(cores)
            if set(colors).isdisjoint(cores[0][0])
        )
        for rank in (0, other):
            spec = sample_two_color_core_deck(
                info, rng, core_rank=rank, allow_splash=False
            )
            pairs.append((info, spec))
    return pairs


def fit_sanity(
    builder: CircularMdlmDeckBuilder,
    encoder: CardRulesEncoder,
    pairs: Sequence[tuple[PoolBuildInfo, DeckSpec]],
    rng: np.random.Generator,
    steps: int,
) -> dict[str, float]:
    """Isolate mode collapse from search noise with a fixed full batch and frozen base."""
    cards = WubrgCardBatch.prepare(
        pack_deck_specs(pairs).unique_def_ids, encoder.catalog, encoder.device
    ).batch
    with torch.no_grad():
        base = encoder.encode_base_batch(cards)
    params = [*builder.parameters(), *encoder.branch_parameters()]
    opt = torch.optim.AdamW(params, lr=3e-4)
    for step in range(steps + 1):
        # Measure usage at the final weights, without averaging over earlier assignments.
        with torch.set_grad_enabled(step < steps):
            vecs = torch.cat((base, encoder.token_branch(cards)), dim=-1)
            loss, stats = circular_mdlm_distillation_loss(
                builder,
                vecs,
                pairs,
                rng=rng,
                prefixes_per_deck=1,
                kl_beta_override=builder.config.latent_kl_beta
                * min(1.0, (1 + step // 4) / 20),
            )
        if not np.isfinite(list(stats.values())).all():
            raise ValueError(f"nonfinite sanity loss at step {step}")
        if step < steps:
            opt.zero_grad(set_to_none=True)
            loss.backward()
            torch.nn.utils.clip_grad_norm_(params, 1.0, error_if_nonfinite=True)
            opt.step()
    return stats


def _gate(stats: dict[str, float]) -> bool:
    return (
        min(stats[f"distill/z_mode_usage_{k}"] for k in range(4)) >= 0.10
        and stats["distill/z_same_pool_pairs"] == 6
        and stats["distill/z_same_pool_separation"] >= 0.60
    )


def _sanity(out: Path, device: str, seed: int, local: Path | None) -> dict:
    path = _verified(draft.GEO_FAST_U2500.artifact, out, local)
    pilot, _ = load_policy(path)
    if pilot.config != draft.MODEL:
        raise ValueError("geo-fast architecture differs from Sealed training policy")
    results = {}
    for arm in ARMS:
        start = perf_counter()
        seed_torch(seed)
        rng = np.random.default_rng(seed)
        pairs = paired_targets(rng)
        cfg = JobConfig(arm=arm).to_sprint_config().builder
        encoder = CardRulesEncoder.copy_from_board(pilot, syntax_dim=cfg.syntax_dim).to(
            device
        )
        builder = CircularMdlmDeckBuilder(cfg, card_input_dim=encoder.width).to(device)
        steps = 160 if arm == LATENT else 4
        stats = fit_sanity(builder, encoder, pairs, rng, steps)
        infos = [info for info, _ in pairs[::2]]
        rows = _decode(builder, encoder, infos, seed)
        results[arm] = {
            "steps": steps,
            "seconds": perf_counter() - start,
            "metrics": stats,
            "decks": sum(len(row.candidates.specs) for row in rows),
            "stop_at_40": 1.0,
        }
    summary = {
        "ok": _gate(results[LATENT]["metrics"]),
        "arms": results,
        "seed": seed,
        "pilot": file_sha256(path),
        "device": device,
    }
    atomic_json(out / "sanity.json", summary)
    return summary


SMOKE_SEARCH = SealedOracleConfig(
    refinement_rounds=1, playoff_seeds=1, deals_per_edge=1
)


def run_smoke(out: Path) -> dict:
    """Exercise real ExIt, JEPA, checkpoint discovery, paired games and report offline."""
    track_dir = out.resolve() / "track"
    track_dir.mkdir(parents=True, exist_ok=True)
    env = {
        **os.environ,
        "ETUDE_TRACK_DIR": str(track_dir),
        "ETUDE_HOME": str(out.resolve() / "home"),
        "MANABOT_SEALED_SMOKE": "1",
        "OMP_NUM_THREADS": "2",
        "MKL_NUM_THREADS": "2",
    }
    training = {}
    for arm in ARMS:
        subprocess.run(
            [
                sys.executable,
                "-m",
                "etude",
                "train",
                __file__,
                "--job",
                arm,
                "--seed",
                str(SEEDS[0]),
                "--config",
                JobConfig(arm=arm, smoke=True).model_dump_json(),
            ],
            env=env,
            check=True,
            stdout=sys.stderr,
        )
        receipt = track_dir / NAME / f"{arm}@{SEEDS[0]}" / "out/smoke.json"
        training[arm] = json.loads(receipt.read_bytes())

    seed_torch(SEEDS[0])
    space = PolicySpace(DecisionSettings(max_actions=64, action_overflow="first-legal"))
    path = out / "smoke-pilot.safetensors"
    save_policy(
        Policy.from_config(SMOKE_MODEL, space=space), space, path, player_configs=None
    )
    player = CheckpointPlayer(name="smoke-pilot", checkpoint=local_checkpoint_ref(path))
    _oracle(
        out,
        "TLA",
        _infos("TLA", 1),
        pilot_sha=player.checkpoint.artifact.sha256,
        device="cpu",
        precision="float32",
        play=_referee(player, "cpu", "float32"),
        config=SMOKE_SEARCH,
    )
    panel = _evaluate(
        source=track_dir,
        oracle_dir=out,
        out=out,
        sets=("TLA",),
        count=1,
        referees={player.name: player},
        device="cpu",
        precision="float32",
        smoke=True,
    )
    subprocess.run(
        [
            sys.executable,
            "-m",
            "etude",
            "smoke",
            __file__,
            "--step",
            "report",
            "--source",
            str(track_dir),
        ],
        env=env,
        check=True,
        stdout=sys.stderr,
    )
    seed = panel["seeds"][str(SEEDS[0])]
    return {
        "ok": True,
        "training": training,
        "builders": seed["builders"],
        "oracle_games": panel["oracle"]["TLA"]["games"],
        "panel_games": seed["scores"][player.name]["TLA"]["games"],
    }


def _sets(value: str) -> tuple[Population, ...]:
    codes = tuple(code.strip().upper() for code in value.split(","))
    if len(set(codes)) != len(codes) or not set(codes).issubset(EXTENDED_EVAL_SETS):
        raise argparse.ArgumentTypeError("expected distinct held-out Sealed sets")
    return codes


def main(argv: Sequence[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("smoke").add_argument("--out", type=Path)
    sanity = commands.add_parser("mps-sanity")
    sanity.add_argument("--seed", type=int, default=SEEDS[0])
    sanity.add_argument("--device", choices=("mps",), default="mps")
    sanity.add_argument("--out", type=Path, default=Path(".runs/stage2_4_mps_sanity"))
    build = commands.add_parser("oracle-build")
    build.add_argument("--out", type=Path, default=ORACLE_DIR)
    evaluate = commands.add_parser("eval-sealed")
    evaluate.add_argument(
        "--runs-root",
        default=f".runs/{NAME}",
        help="Etude runs directory or R2 source URI",
    )
    evaluate.add_argument("--oracle-dir", type=Path, default=ORACLE_DIR)
    evaluate.add_argument(
        "--out", type=Path, default=Path(".runs/stage2_4_sealed_eval")
    )
    evaluate.add_argument("--tla-pure-rl", type=Path)
    for cmd in (build, evaluate):
        cmd.add_argument("--sets", type=_sets, default=EVAL_SETS)
        cmd.add_argument("--pools", type=int, default=EVAL_POOLS_PER_SET)
        cmd.add_argument("--device", choices=("mlx", "cpu"), default="mlx")
        cmd.add_argument("--precision", choices=("bf16", "float32"), default="bf16")
    for cmd in (sanity, build, evaluate):
        cmd.add_argument("--geo-fast", type=Path)
        cmd.add_argument("--allow-busy", action="store_true")
    args = parser.parse_args(argv)
    torch.set_num_threads(2)
    with TemporaryDirectory() as tmp:
        out = args.out or Path(tmp)
        out.mkdir(parents=True, exist_ok=True)
        os.environ["ETUDE_OUTPUT_DIR"] = str(out.resolve())
        if args.command != "smoke":
            check_mlx_host_safety(allow_busy=args.allow_busy)
        if args.command == "smoke":
            os.environ["ETUDE_EVAL_WORKERS"] = "1"
            summary = run_smoke(out)
        elif args.command == "mps-sanity":
            summary = _sanity(out, args.device, args.seed, args.geo_fast)
        else:
            geo = _player(GEO, draft.GEO_FAST_U2500, out, args.geo_fast)
            if args.command == "oracle-build":
                play = _referee(geo, args.device, args.precision)
                summary = {}
                for pop in args.sets:
                    cache = _oracle(
                        out,
                        pop,
                        _infos(pop, args.pools),
                        play=play,
                        pilot_sha=draft.GEO_FAST_SHA256,
                        device=args.device,
                        precision=args.precision,
                    )
                    summary[pop] = cache.model_dump(exclude={"decks"})
            else:
                tla = _player(TLA, draft.TLA_PURE_RL_S91002, out, args.tla_pure_rl)
                summary = _evaluate(
                    source=args.runs_root,
                    out=out,
                    oracle_dir=args.oracle_dir,
                    sets=args.sets,
                    count=args.pools,
                    device=args.device,
                    precision=args.precision,
                    referees={GEO: geo, TLA: tla},
                )
        print(json.dumps(summary, allow_nan=False))
        return 0 if summary.get("ok", True) else 1


if __name__ == "__main__":
    raise SystemExit(main())
