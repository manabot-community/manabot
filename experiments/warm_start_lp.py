"""Warm-start Learning-Progress curriculum and exploration reset over Set x Color x Archetype.

Exploratory 4-arm continuation from warm 9-set W384L12_P6 Scene checkpoint
(`big_scene_9set_jace_r2/flat-9set@40902` u2500 EMA, 120.0M decisions), testing
whether closed-loop Learning-Progress (LP) deck allocation over adaptive
`(set, guild, macro-archetype)` cells plus a targeted exploration reset beats
uniform continuation after WSD decay.

Arms (seed 40902, packed 4-wide on shared `colab-g4-s8`, <= $25 total cap):
- `warm-uniform`: control continuation on natural uniform 9-set mix (via 168-cell
  proportional weights with `same_family_prob=1.0`, `same_group_prob=0.0`).
- `warm-lp-loss`: online per-cell `|EMA_fast(L_k) - EMA_slow(L_k)|` LP allocator
  with 20% equal-set/equal-cell exploration floor and 4x per-cell cap.
- `warm-lp-probe`: periodic 50u lagged-self (`u - 100`) CRN micro-probe LP
  allocator weighting cells by `|delta winrate|`.
- `warm-lp-explore`: `warm-lp-loss` + policy/value head shrink-and-perturb
  (trunk warm) + EMA reset + 150u cosine-faded 3x tau pulse & 0.5x collection_kl.

Held-out evaluations run locally on M4 Max MLX (`bf16`, `ETUDE_EVAL_WORKERS=1`,
`$0` rental) across all 9 sets: 16 deals/set on the u150/u300/u450 ladder and
64 deals/set (576 deals = 2,304 games) at u600 vs `native-v4`, vs u0 anchor,
and across all six pairwise H2H matchups, with per-archetype slice readouts.

    uv run etude check experiments/warm_start_lp.py
    doppler run -p manabot -c prd -- uv run etude launch \
      experiments/warm_start_lp.py --revision COMMIT \
      --rent colab-g4-s8 --quote
    ETUDE_EVAL_WORKERS=1 MANABOT_EVAL_DEVICE=mlx doppler run -p loopflow -c prd -- \
      uv run etude eval experiments/warm_start_lp.py --source r2://manabot/jobs
    doppler run -p loopflow -c prd -- uv run etude report \
      experiments/warm_start_lp.py --source r2://manabot/jobs --open
"""

from __future__ import annotations

from collections import Counter
from collections.abc import Iterable, Mapping, Sequence
from decimal import Decimal
from functools import cache
from itertools import combinations
from pathlib import Path
from typing import Literal, get_args

from etude import Resources
from etude.checkpoints import CheckpointRecord
from etude.eval.records import (
    Aligned,
    Benchmark,
    CheckpointPlayer,
    CheckpointSlot,
    Code,
    Environment,
    Match,
    Seating,
    checkpoint_player,
)
from etude.eval.result import Emit
from etude.jobs import EvalJob, ExperimentState, TrainingJob
from etude.report import Curve, Matches, Report, Score, Series, markdown_file
from etude.spec import Input, Variable
from etude.train.tracking import track
import numpy as np

from manabot.belief.deck_belief import format_cards
from manabot.belief.deck_stats import deck_stats, summarize
from manabot.eval.batch_play import play_deals
from manabot.eval.card_metrics import CARD_ROLLUPS
from manabot.eval.pairing import PairingSpec
from manabot.eval.tla_trophy_deals import (
    Deal as TrophyDeal,
    filtered_pool_pairing,
    scoring_sources,
    trophy_heuristic,
)
from manabot.experiment.setup import machine_setup
from manabot.infra.config import validate_training_head_width
from manabot.infra.files import atomic_json
from manabot.infra.provenance import source_bundle_sha256
from manabot.policy.config import PolicyConfig
from manabot.pools import Pool
from manabot.recipes import limited_pools, tla_trophy
from manabot.recipes.builders import gray_ogre_self_play
from manabot.recipes.limited_pools import (
    Population,
    corpus_input,
    deck,
    limited_format,
    playable_population_pools,
)
from manabot.sim.heuristic import HEURISTIC_VERSION
from manabot.training.deck_schedule import DeckSchedule, DeckStage
from manabot.training.decks import UniformDecks
from manabot.training.guild_curriculum import (
    ArchetypeCells,
    build_archetype_cells,
)
from manabot.training.learning import (
    DampedPolicyLearning,
    ExplorationReset,
    LearnerDecisionSchedule,
    WsdSchedule,
)
from manabot.training.loops.self_play import CLOCKS, SelfPlay, self_play
from manabot.training.lp_allocator import LpAllocatorConfig
from manabot.training.panels import self_play_report
from manabot.training.state.game_errors import GameErrorPolicy
import managym

Arm = Literal[
    "warm-uniform",
    "warm-lp-loss",
    "warm-lp-probe",
    "warm-lp-explore",
]
ARMS: tuple[Arm, ...] = get_args(Arm)
POPULATIONS: tuple[Population, ...] = (
    "FDN",
    "VOW",
    "FRA",
    "TLA",
    "FIN",
    "TMT",
    "MSH",
    "HOB",
    "SPM",
)

MODEL = tla_trophy.W384L12_P6
validate_training_head_width(MODEL.width, MODEL.heads)

# Warm 9-set u2500 anchor (defaulting to settled flat-9set@40902 u2500 EMA;
# swap these six constants if geometric-expansion-fast@40902 u2500 settles ahead).
ANCHOR_EXPERIMENT = "big_scene_9set_jace_r2"
ANCHOR_JOB = "flat-9set"
ANCHOR_SEED = 40902
ANCHOR_UPDATE = 2500
ANCHOR_TRANSITIONS = 120_015_383
ANCHOR_NAME = "out/policies/00002500-ema.safetensors"
ANCHOR_SHA256 = "6071541fbbc4c4be0a4328e45d2165501ea3b38795da48a303ee37a005eb65e8"
ANCHOR_SIZE_BYTES = 168_156_888
ANCHOR_URI = (
    f"r2://manabot/jobs/{ANCHOR_EXPERIMENT}/{ANCHOR_JOB}@{ANCHOR_SEED}/{ANCHOR_NAME}"
)

# Horizon, re-warm WSD schedule, and mature tau matching parent u2500 (120.0M dec).
UPDATES = 600
CHECKPOINT_EVERY = 150
SEEDS: tuple[int, ...] = (40902,)
LADDER_UPDATES = (150, 300, 450, UPDATES)
DECISIONS_PER_UPDATE = 256 * 64
WARMUP_TRANSITIONS = 25 * DECISIONS_PER_UPDATE
DECAY_START_TRANSITIONS = 400 * DECISIONS_PER_UPDATE
DECAY_TRANSITIONS = 200 * DECISIONS_PER_UPDATE
PEAK_LR = 5e-5
FINAL_LR = 1e-5
EXPLORATION_WINDOW_TRANSITIONS = 150 * DECISIONS_PER_UPDATE
ARCHETYPE_SPLIT_THRESHOLD = 150

# Shared Colab G4 packing: full 9-set W384L12_P6 peaks at ~18-22 GiB reserved VRAM.
# 4 runs x 22 GiB = 88 GiB <= 96 GiB Colab G4. Keep max_hours=11.9 on G4 leases.
COLAB_LEASE_HOURS = 11.9
TRAIN_RESOURCES = Resources(vram_gb=22, ram_gb=12, vcpus=2)
TRAIN_MAX_USD = Decimal("5.00")
TRAIN_MAX_ATTEMPTS = 8

# Local M4 Max MLX evaluation deals ($0 rental).
LADDER_DEALS = range(16)
ENDPOINT_EXTRA_DEALS = range(16, 64)
ENDPOINT_DEALS = range(64)
DEAL_SEEDS: dict[Population, int] = {
    "FDN": 81000,
    "VOW": 82000,
    "FRA": 83000,
    "TLA": 84000,
    "FIN": 85000,
    "TMT": 86000,
    "MSH": 87000,
    "HOB": 88000,
    "SPM": 89000,
}


def anchor_input() -> Input:
    return Input(
        name="anchor.safetensors",
        key=f"sha256/{ANCHOR_SHA256}",
        sha256=ANCHOR_SHA256,
        size_bytes=ANCHOR_SIZE_BYTES,
        uri=ANCHOR_URI,
    )


def _deck_profiles(
    pools_by_set: Mapping[Population, Sequence[Pool]],
) -> dict[str, np.ndarray]:
    profiles: dict[str, np.ndarray] = {}
    for population, pools in pools_by_set.items():
        cards = format_cards(limited_format(population))
        counts = np.empty((len(pools), len(cards.names)), dtype=np.float32)
        for index, pool in enumerate(pools):
            counts[index] = cards.counts(pool.human_build)
        profiles[population] = summarize(deck_stats(cards), counts)
    return profiles


def build_9set_archetype_roster(
    train_by_set: Mapping[Population, tuple[Pool, ...]],
    *,
    split_threshold: int = ARCHETYPE_SPLIT_THRESHOLD,
) -> tuple[UniformDecks, ArchetypeCells]:
    profiles = _deck_profiles(train_by_set)
    cells = build_archetype_cells(profiles, split_threshold=split_threshold)
    decks_by_set = {
        pop: tuple(deck(pool) for pool in pools) for pop, pools in train_by_set.items()
    }
    decks: list[managym.Deck] = []
    entry_ids: list[str] = []
    group_sizes: list[int] = []
    for cell in cells.cells:
        pop = cell.population
        pop_pools = train_by_set[pop]  # type: ignore[index]
        pop_decks = decks_by_set[pop]  # type: ignore[index]
        for member in cell.members:
            decks.append(pop_decks[member])
            entry_ids.append(f"{cell.name}:{pop_pools[member].id}")
        group_sizes.append(len(cell.members))
    source = UniformDecks(
        decks=tuple(decks),
        entry_ids=tuple(entry_ids),
        group_sizes=tuple(group_sizes),
        decklists="closed",
        sampling="uniform-independent-v1",
    )
    return source, cells


def _lp_config_for(arm: Arm, cells: ArchetypeCells) -> LpAllocatorConfig | None:
    if arm in ("warm-lp-loss", "warm-lp-explore"):
        return LpAllocatorConfig(
            mode="online-loss",
            loss_metric="value_loss",
            ema_fast=0.10,
            ema_slow=0.02,
            min_rows_per_update=32,
            warmup_updates=10,
            temperature=1.0,
            uniform_floor=0.20,
            max_cell_multiplier=4.0,
            floor_weights=cells.balanced_weights,
            table_every=25,
        )
    if arm == "warm-lp-probe":
        return LpAllocatorConfig(
            mode="lagged-probe",
            probe_every=50,
            lag_updates=100,
            deals_per_group=1,
            probe_ema_alpha=0.50,
            temperature=1.0,
            uniform_floor=0.20,
            max_cell_multiplier=4.0,
            floor_weights=cells.balanced_weights,
            table_every=50,
        )
    return None


def _exploration_reset_for(
    arm: Arm, *, window_transitions: int
) -> ExplorationReset | None:
    if arm != "warm-lp-explore":
        return None
    return ExplorationReset(
        policy_head_shrink=0.5,
        policy_head_perturb=0.5,
        value_head_shrink=0.7,
        value_head_perturb=0.3,
        reset_ema=True,
        window_transitions=window_transitions,
        tau_boost=3.0,
        collection_kl_scale=0.5,
        decay_kind="cosine",
    )


class Config(tla_trophy.Config):
    arm: Arm
    fixture: bool = False
    updates: int = UPDATES
    checkpoint_every: int = CHECKPOINT_EVERY


def _fixture_settings(config: Config) -> SelfPlay:
    base = gray_ogre_self_play(horizon=2)
    decks = UniformDecks(
        decks=(
            managym.Deck({"Mountain": 8, "Gray Ogre": 8}),
            managym.Deck({"Mountain": 9, "Gray Ogre": 7}),
            managym.Deck({"Forest": 8, "Llanowar Elves": 8}),
            managym.Deck({"Forest": 9, "Llanowar Elves": 7}),
        ),
        entry_ids=(
            "FDN-RW-fast:0",
            "FDN-RW-slow:1",
            "TLA-GU-fast:2",
            "TLA-GU-slow:3",
        ),
        group_sizes=(1, 1, 1, 1),
        sampling="uniform-independent-v1",
        decklists="closed",
    )
    schedule = DeckSchedule(
        groups=("FDN-RW-fast", "FDN-RW-slow", "TLA-GU-fast", "TLA-GU-slow"),
        stages=(DeckStage(name="fixture", weights=(0.25, 0.25, 0.25, 0.25)),),
        same_group_prob=0.0,
        group_families=(0, 0, 1, 1),
        same_family_prob=1.0,
    )
    lp_config = None
    if config.arm in ("warm-lp-loss", "warm-lp-explore"):
        lp_config = LpAllocatorConfig(
            mode="online-loss",
            ema_fast=0.4,
            ema_slow=0.1,
            min_rows_per_update=2,
            warmup_updates=1,
            table_every=1,
        )
    elif config.arm == "warm-lp-probe":
        lp_config = LpAllocatorConfig(
            mode="lagged-probe",
            probe_every=1,
            lag_updates=1,
            deals_per_group=1,
            table_every=1,
        )
    return base.model_copy(
        update={
            "match": None,
            "deck_source": decks,
            "deck_schedule": schedule,
            "lp_allocator": lp_config,
            "policy": PolicyConfig(
                width=32,
                heads=2,
                depth=1,
                encoder="transformer",
                card_frames=False,
                program_depth=1,
                mlp_mult=2,
                backbone="rmsnorm_swiglu",
            ),
            "learning": DampedPolicyLearning(
                gradient="damped_policy",
                decision_schedule=LearnerDecisionSchedule(transitions=1024),
                wsd_schedule=WsdSchedule(peak_lr=PEAK_LR, final_lr=FINAL_LR),
                minibatch_rows=4,
                warmup_transitions=2,
                tau_scale=0.007,
                tau_power=0.0,
                ema=0.99,
                ema_warmup=True,
                exploration_reset=_exploration_reset_for(
                    config.arm, window_transitions=8
                ),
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


def build_settings(config: Config) -> tuple[SelfPlay, ArchetypeCells | None]:
    if config.fixture:
        return _fixture_settings(config), None

    train_by_set = {pop: playable_population_pools(pop, "train") for pop in POPULATIONS}
    source, cells = build_9set_archetype_roster(train_by_set)
    schedule = cells.schedule(
        weights=cells.proportional_weights,
        same_group_prob=0.0,
        same_family_prob=1.0,
        stage_name="9set-archetypes",
    )
    base = tla_trophy.settings(
        config,
        policy=MODEL,
        schedule_transitions=tla_trophy.DEFAULT_SCHEDULE_TRANSITIONS,
        deck_source=source,
        deck_schedule=schedule,
    )
    assert isinstance(base.learning, DampedPolicyLearning)
    _, parent_tau = base.learning.rates(
        ANCHOR_UPDATE + 1, learner_transitions=ANCHOR_TRANSITIONS
    )
    learning = base.learning.model_copy(
        update={
            "warmup_transitions": WARMUP_TRANSITIONS,
            "wsd_schedule": WsdSchedule(
                peak_lr=PEAK_LR,
                final_lr=FINAL_LR,
                decay_start_transitions=DECAY_START_TRANSITIONS,
                decay_transitions=DECAY_TRANSITIONS,
                decay_kind="cosine",
            ),
            "tau_scale": parent_tau,
            "tau_power": 0.0,
            "ema": 0.99,
            "ema_warmup": True,
            "exploration_reset": _exploration_reset_for(
                config.arm, window_transitions=EXPLORATION_WINDOW_TRANSITIONS
            ),
        }
    )
    resolved = base.model_copy(
        update={
            "learning": learning,
            "lp_allocator": _lp_config_for(config.arm, cells),
            "checkpoint_learner": False,
        }
    )
    return resolved, cells


def train(config: Config) -> None:
    from manabot.backends.torch.runtime import admit_execution

    admit_execution(config.device)
    with track(clocks=CLOCKS, config=config, strict=True) as run:
        settings, cells = build_settings(config)
        if not config.fixture:
            settings = settings.model_copy(
                update={"pretrained": run.input("anchor.safetensors")}
            )
        if cells is not None:
            atomic_json(
                run.out / "archetype-cells-audit.json",
                {
                    "populations": list(cells.populations),
                    "num_cells": len(cells.cells),
                    "split_threshold": ARCHETYPE_SPLIT_THRESHOLD,
                    "cells": [
                        {
                            "name": cell.name,
                            "population": cell.population,
                            "guild": cell.guild,
                            "archetype": cell.archetype,
                            "family": cell.family,
                            "count": len(cell.members),
                            "mean_mv": round(cell.mean_mv, 3),
                            "proportional_weight": prop,
                            "balanced_weight": bal,
                        }
                        for cell, prop, bal in zip(
                            cells.cells,
                            cells.proportional_weights,
                            cells.balanced_weights,
                            strict=True,
                        )
                    ],
                },
            )
        self_play(settings, run, updates=config.updates)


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
    hours: float = COLAB_LEASE_HOURS,
    usd_per_run: float = float(TRAIN_MAX_USD),
    fixture: bool = False,
) -> list[TrainingJob[Config]]:
    """Declare the 4 matched warm-start continuation arms."""
    root = str(tla_trophy.ROOT)
    all_inputs = (
        *(corpus_input(pop) for pop in POPULATIONS),
        anchor_input(),
    )
    jobs: list[TrainingJob[Config]] = []
    for arm in ARMS:
        smoke = tla_trophy.smoke_config(
            Config,
            arm=arm,
            fixture=True,
            updates=2,
            checkpoint_every=1,
        )
        full = Config(arm=arm)
        jobs.append(
            TrainingJob(
                name=arm,
                train=train,
                config=smoke if fixture else full,
                smoke=smoke,
                seeds=SEEDS,
                repo=None if fixture else root,
                revision=revision,
                setup=None if fixture else machine_setup(" --extra artifacts"),
                inputs=() if fixture else all_inputs,
                extras=() if fixture else ("artifacts",),
                environment=_env_vars(1 if fixture else full.threads, fixture=fixture),
                resources=None if fixture else TRAIN_RESOURCES,
                max_hours=hours,
                max_usd=Decimal(str(usd_per_run)),
                max_attempts=TRAIN_MAX_ATTEMPTS,
            )
        )
    return jobs


# ---------------------------------------------------------------------------
# Held-out 9-set evaluation (64 deals/set = 576 deals = 2,304 games/endpoint)


class Deal(TrophyDeal):
    population: Population


@cache
def _held_out_pool_count(population: Population) -> int:
    return len(playable_population_pools(population, "held_out"))


def _held_out_deal(population: Population, index: int, *, smoke: bool = False) -> Deal:
    """Resolve 64 distinct held-out deck pairs per set (disjoint up to N // 2)."""
    count = _held_out_pool_count(population)
    half = count // 2
    if index < half:
        first = 2 * index
        second = 2 * index + 1
    else:
        # Sets with 100 held-out pools (FIN, TMT, HOB) have 50 disjoint pairs;
        # deals 50..63 use non-overlapping shifted pairs with fresh seeds.
        offset = index - half
        first = (2 * offset) % count
        second = (2 * offset + 3) % count
    return Deal(
        population=population,
        first=first,
        second=second,
        seed=DEAL_SEEDS[population] + index,
        precision="float32" if smoke else "bf16",
    )


def pairing_spec(match: Match[Deal]) -> PairingSpec:
    deal = Deal.model_validate(match.config)
    pools = playable_population_pools(deal.population, "held_out")
    return filtered_pool_pairing(
        deal,
        pools,
        corpus_input(deal.population).sha256,
        arena=f"warm-start-lp-{deal.population.lower()}",
    )


def play_batch(matches: Sequence[Match[Deal]], emit: Emit[Deal]) -> None:
    play_deals(matches, emit, pairing_spec)


def _eval_job(
    name: str,
    population: Population,
    environment: Environment,
    checkpoint: CheckpointRecord,
    deals: Iterable[int],
    opponent: Code | Aligned | CheckpointPlayer,
    games: int,
    *,
    smoke: bool = False,
    tags: tuple[str, ...] = (),
) -> EvalJob:
    return EvalJob(
        play_batch=play_batch,
        checkpoints=(checkpoint,),
        tournament=Benchmark(
            name=name,
            environment=environment,
            seatings=tuple(
                Seating(
                    name=f"{name} deal {i + 1}",
                    players=(CheckpointSlot(), opponent),
                    config=_held_out_deal(population, i, smoke=smoke),
                    games=games,
                    tags=tags,
                )
                for i in deals
            ),
            rollups=CARD_ROLLUPS,
        ),
        inputs=(corpus_input(population),),
        setup=machine_setup(" --extra artifacts --extra evaluation"),
        extras=("artifacts", "evaluation"),
        workers=1,
        max_hours=2.0,
        max_usd=Decimal("0.10"),
        max_attempts=1,
    )


def _is_smoke_state(state: ExperimentState) -> bool:
    if not state.runs:
        return False
    return all(
        max(
            (
                int(c.at.get("updates", 0))
                for c in run.checkpoints
                if c.role == "policy"
            ),
            default=0,
        )
        <= 10
        for run in state.runs
    )


def eval_jobs(state: ExperimentState) -> list[EvalJob]:
    smoke_mode = _is_smoke_state(state)
    checkpoints: dict[tuple[str, int, int], tuple[str, CheckpointRecord]] = {}
    for run in state.runs:
        if run.launch not in ARMS or run.seed not in SEEDS:
            continue
        for checkpoint in run.checkpoints:
            if checkpoint.role != "policy":
                continue
            update = int(checkpoint.at.get("updates", 0))
            if smoke_mode or update in (0, *LADDER_UPDATES):
                checkpoints[run.launch, run.seed, update] = (run.job, checkpoint)
    if not checkpoints:
        return []

    completed = {
        er.name.rsplit("-", 1)[0] for er in state.eval_runs if er.state == "finished"
    }
    line_count = Counter(line.job for line in state.lines if line.role == "policy")
    files = source_bundle_sha256(
        [
            *scoring_sources(),
            Path(limited_pools.__file__).resolve(),
            Path(__file__).resolve(),
        ]
    )
    heuristic = trophy_heuristic(HEURISTIC_VERSION)
    card_digest = managym.world_identity()["card_digest"]
    pairs = list(combinations(ARMS, 2))
    jobs: list[EvalJob] = []

    eval_pops: tuple[Population, ...] = ("TLA",) if smoke_mode else POPULATIONS
    for population in eval_pops:
        prefix = population.lower()
        environment = Environment(
            name=f"warm-start-lp-{prefix}",
            files=files,
            config={
                "population": population,
                "pools": corpus_input(population).sha256,
                "heuristic_version": HEURISTIC_VERSION,
                "card_digest": card_digest,
            },
        )
        for (arm, seed, update), (job, checkpoint) in sorted(checkpoints.items()):
            # At u0, only warm-uniform (unperturbed anchor) and warm-lp-explore
            # (post-shrink-and-perturb) have distinct weights.
            if (
                not smoke_mode
                and update == 0
                and arm not in ("warm-uniform", "warm-lp-explore")
            ):
                continue
            if smoke_mode and update != 2:
                continue
            base_deals = range(1) if smoke_mode else LADDER_DEALS
            base_name = f"{prefix}-native-v4-{'smoke' if smoke_mode else '16'}-{arm}-{seed}-u{update}"
            if base_name not in completed:
                jobs.append(
                    _eval_job(
                        base_name,
                        population,
                        environment,
                        checkpoint,
                        base_deals,
                        heuristic,
                        line_count[job],
                        smoke=smoke_mode,
                        tags=(f"{prefix}-native-v4",),
                    )
                )
            if not smoke_mode and update == UPDATES:
                extra_name = f"{prefix}-native-v4-extra-48-{arm}-{seed}-u{update}"
                if extra_name not in completed:
                    jobs.append(
                        _eval_job(
                            extra_name,
                            population,
                            environment,
                            checkpoint,
                            ENDPOINT_EXTRA_DEALS,
                            heuristic,
                            line_count[job],
                            tags=(f"{prefix}-native-v4-endpoint",),
                        )
                    )

        if smoke_mode:
            continue

        # Direct pairwise H2H at u600 (6 pairs x 64 deals/set = 2,304 games/pair).
        for left, right in pairs:
            for seed in SEEDS:
                anchor = checkpoints.get((left, seed, UPDATES))
                rival = checkpoints.get((right, seed, UPDATES))
                if anchor is None or rival is None:
                    continue
                h2h_name = f"{prefix}-h2h-64-{left}-{seed}-vs-{right}-{seed}-u{UPDATES}"
                if h2h_name in completed:
                    continue
                job, checkpoint = anchor
                rival_job, _ = rival
                jobs.append(
                    _eval_job(
                        h2h_name,
                        population,
                        environment,
                        checkpoint,
                        ENDPOINT_DEALS,
                        Aligned(
                            clock="updates",
                            job=rival_job,
                            seed=seed,
                            role="policy",
                        ),
                        line_count[job],
                        tags=(f"{prefix}-h2h-u{UPDATES}",),
                    )
                )

        # Direct H2H of each u600 arm vs u0 warm anchor (64 deals/set = 2,304 games/arm).
        for arm in ARMS:
            for seed in SEEDS:
                endpoint = checkpoints.get((arm, seed, UPDATES))
                u0_anchor = checkpoints.get(("warm-uniform", seed, 0))
                if endpoint is None or u0_anchor is None:
                    continue
                vs_u0_name = f"{prefix}-vs-u0-64-{arm}-{seed}-u{UPDATES}"
                if vs_u0_name in completed:
                    continue
                job, checkpoint = endpoint
                _, u0_checkpoint = u0_anchor
                jobs.append(
                    _eval_job(
                        vs_u0_name,
                        population,
                        environment,
                        checkpoint,
                        ENDPOINT_DEALS,
                        checkpoint_player(u0_checkpoint.ref),
                        line_count[job],
                        tags=(f"{prefix}-vs-u0",),
                    )
                )
    return jobs


def held_out_pool_archetypes(
    population: Population,
    *,
    split_threshold: int = ARCHETYPE_SPLIT_THRESHOLD,
) -> dict[str, tuple[str, str]]:
    """Map each held-out pool ID to `(guild, macro-archetype)` using train medians."""
    train_pools = playable_population_pools(population, "train")
    held_out = playable_population_pools(population, "held_out")
    cards = format_cards(limited_format(population))
    stats = deck_stats(cards)

    def summarize_pools(pools: Sequence[Pool]) -> np.ndarray:
        mat = np.empty((len(pools), len(cards.names)), dtype=np.float32)
        for i, pool in enumerate(pools):
            mat[i] = cards.counts(pool.human_build)
        return summarize(stats, mat)

    train_prof = summarize_pools(train_pools)
    train_cells = build_archetype_cells(
        {population: train_prof}, split_threshold=split_threshold
    )
    # Recover per-guild split threshold (midpoint between fast max MV and slow min MV).
    from manabot.training.guild_curriculum import average_mana_value, guild_labels

    train_mvs = average_mana_value(train_prof)
    medians: dict[str, float] = {}
    by_guild_cells: dict[str, dict[str, tuple[int, ...]]] = {}
    for cell in train_cells.cells:
        by_guild_cells.setdefault(cell.guild, {})[cell.archetype] = cell.members
    for guild, parts in by_guild_cells.items():
        if "fast" in parts and "slow" in parts:
            fast_max = float(np.max(train_mvs[list(parts["fast"])]))
            slow_min = float(np.min(train_mvs[list(parts["slow"])]))
            medians[guild] = 0.5 * (fast_max + slow_min)

    held_prof = summarize_pools(held_out)
    held_guilds = guild_labels(held_prof)
    held_mvs = average_mana_value(held_prof)
    mapping: dict[str, tuple[str, str]] = {}
    for pool, guild, mv in zip(held_out, held_guilds, held_mvs, strict=True):
        if guild in medians:
            arch = "fast" if float(mv) <= medians[guild] else "slow"
        else:
            arch = "all"
        mapping[pool.id] = (guild, arch)
    return mapping


def report() -> Report:
    title = (
        "Warm-start Learning-Progress curriculum and exploration reset "
        "over Set x Color x Archetype"
    )
    per_set_curves = tuple(
        Curve(
            title=f"{population} held-out score against native-v4",
            matches=Matches(tag=f"{population.lower()}-native-v4"),
        )
        for population in POPULATIONS
    )
    lp_panels = (
        Series(
            title="LP allocator concentration (effective cells and entropy ratio)",
            keys=("lp/effective_cells", "lp/weight_entropy_ratio"),
        ),
        Series(
            title="LP macro-archetype weight share (fast vs slow vs unsplit)",
            keys=(
                "lp/archetype_weight/fast",
                "lp/archetype_weight/slow",
                "lp/archetype_weight/all",
            ),
        ),
        Series(
            title="LP per-set weight share across the 9 Limited sets",
            keys=tuple(f"lp/set_weight/{pop}" for pop in POPULATIONS),
        ),
    )
    return self_play_report(other_metrics=True).model_copy(
        update={
            "title": title,
            "summary": (
                "Exploratory single seed: closed-loop Learning-Progress deck "
                "allocation and an exploration reset did not beat uniform "
                "continuation from a consolidated 9-set W384L12_P6 checkpoint. "
                "LP arms trailed uniform by 0.76-0.98 pp vs native-v4 (all "
                "intervals include zero) and H2H stayed within 49.2-50.7%; "
                "uniform itself only reached 50.65% vs its own u0 over 9.83M "
                "decisions, so there was little progress to allocate. Keep "
                "uniform sampling; LP and reset stay opt-in."
            ),
            "tier": "experiment",
            "verdict": "rejected",
            "tags": (
                "training",
                "curriculum",
                "learning-progress",
                "warm-start",
                "exploration-reset",
                "scene",
                "multi-set",
            ),
            "revisit": (
                "A continuation budget where uniform clearly beats its own u0 (>= 53% H2H)",
                "An LP signal with enough data per cell (coarser cells, >= 64 probe games per cell, or evidence pooled over hundreds of updates)",
                "Curriculum applied before consolidation, during card-pool expansion",
            ),
            "baseline": "warm-uniform",
            "clock": "updates",
            "score": Score(table="plays", value="score", reference=0.5, range=(0, 1)),
            "evals": per_set_curves,
            "body": markdown_file(
                "reports/warm_start_lp.md",
                section=title,
                include_heading=False,
                slots={"lp_allocation": lp_panels},
            ),
        }
    )
