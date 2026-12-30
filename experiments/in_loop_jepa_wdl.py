"""In-loop neural Action-Effect Play-Dynamics JEPA + 3-bin WDL (actor_critic) on 9-set champion.

Matched-compute 3-arm warm continuation from the consolidated 9-set Scene champion
(`big_scene_9set_jace_r2/jace-geometric-fast@40902` u2500-ema, `W384L12_P6`, 41.4M)
on the 8 non-`MSH` Limited sets (`FDN, VOW, FRA, TLA, FIN, TMT, HOB, SPM`), packed
on Colab (`colab-g4-s8` preferred with `max_hours=11.9`, `colab-l4-4x-s2` fallback,
zero RunPod, `<= $15.00` cap):

1. `control` — standing scalar MSE critic on `filter_scope="actor_critic"`.
2. `action-effect-jepa` — identical RL continuation + in-loop residual Action-Effect
   Play-Dynamics JEPA head `(board_t, chosen_action_emb) -> stop_grad(EMA(board_{t+1}))`
   with per-slot LayerNorm Smooth-L1 loss and NO VICReg.
3. `wdl-3bin-ac` — identical RL continuation with 3-bin WDL cross-entropy critic on
   `filter_scope="actor_critic"`, warm-started via value-preserving projection from
   scalar `value.2` and scaled (`value_loss_weight=1.5`) so critic gradient norm
   matches scalar MSE.

Local `$0` M4 Max MLX (`ETUDE_EVAL_WORKERS=1 MANABOT_EVAL_DEVICE=mlx`) evaluations:
1. 91-position TLA tactics suite (`subset="tla"`).
2. Seen (`TLA, FDN, VOW`) and strictly unseen (`DFT, EOE, TDM`) held-out play vs
   `native-v4` and direct paired H2H (`eval_jobs(state)`).
3. Real-Game Value Lens (`ECE`, `Brier`, `gap_mse`, `bias_pp`, `corr`) + unseen
   card-role Macro-F1 / strictly unseen `DFT` E0 deck-belief probes.

    uv run etude check experiments/in_loop_jepa_wdl.py
    uv run etude smoke experiments/in_loop_jepa_wdl.py --fixture --step train --step report
    doppler run -p manabot -c prd -- uv run etude launch \
        experiments/in_loop_jepa_wdl.py --revision COMMIT --rent colab-g4-s8 --quote
    ETUDE_EVAL_WORKERS=1 MANABOT_EVAL_DEVICE=mlx doppler run -p loopflow -c prd -- \
        uv run etude eval experiments/in_loop_jepa_wdl.py --source r2://manabot/jobs
    uv run python -m experiments.in_loop_jepa_wdl tactics --out .runs/in_loop_jepa_wdl
"""

from __future__ import annotations

import argparse
from collections.abc import Sequence
from dataclasses import asdict
from decimal import Decimal
import json
from pathlib import Path
import re
from typing import Any, Literal, get_args

from etude import Resources
from etude.checkpoints import CheckpointRef
from etude.eval.records import (
    Benchmark,
    CheckpointPlayer,
    Environment,
    Line,
    Match,
    Seating,
)
from etude.eval.result import Emit
from etude.jobs import EvalJob, ExperimentState, TrainingJob
from etude.records import ArtifactRef
from etude.report import Curve, Matches, Report, Score, Series, markdown_file
from etude.spec import Input, Variable
from etude.train.tracking import track
import numpy as np
from pydantic import ConfigDict, Field

from manabot.backends.torch.runtime import admit_execution
from manabot.data import ROOT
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
from manabot.infra.identity import StrictModel
from manabot.infra.provenance import source_bundle_sha256
from manabot.policy.config import PolicyConfig
from manabot.policy.value_head import SCALAR_VALUE_HEAD, WDL_VALUE_HEAD
from manabot.pools import Pool, Population
from manabot.recipes import tla_trophy
from manabot.recipes.builders import gray_ogre_self_play
from manabot.recipes.limited_pools import (
    corpus_input,
    deck as pool_deck,
    playable_population_pools,
)
from manabot.sim.heuristic import HEURISTIC_VERSION
from manabot.sim.registration import EvalPrecision
from manabot.training.deck_schedule import DeckSchedule, DeckStage
from manabot.training.decks import UniformDecks
from manabot.training.in_loop_jepa import ActionEffectJepaConfig
from manabot.training.learning import (
    DampedPolicyLearning,
    LearnerDecisionSchedule,
    WsdSchedule,
)
from manabot.training.loops.self_play import CLOCKS, SelfPlay, self_play
from manabot.training.panels import ML, PERF
from manabot.training.state.game_errors import GameErrorPolicy
import managym

Arm = Literal["control", "action-effect-jepa", "wdl-3bin-ac"]
ARMS: tuple[Arm, ...] = get_args(Arm)
CONTROL: Arm = "control"
SEEDS: tuple[int, ...] = (94001, 94002)

# 8 non-MSH Limited training sets (exclude MSH until defect 4aa838 / PR #1267 lands).
TRAIN_POPULATIONS: tuple[Population, ...] = (
    "FDN",
    "VOW",
    "FRA",
    "TLA",
    "FIN",
    "TMT",
    "HOB",
    "SPM",
)
SEEN_EVAL_POPULATIONS: tuple[Population, ...] = ("TLA", "FDN", "VOW")
UNSEEN_EVAL_POPULATIONS: tuple[Population, ...] = ("DFT", "EOE", "TDM")
EVAL_POPULATIONS: tuple[Population, ...] = (
    *SEEN_EVAL_POPULATIONS,
    *UNSEEN_EVAL_POPULATIONS,
)
DEAL_SEEDS: dict[Population, int] = {
    "TLA": 40900,
    "FDN": 54000,
    "VOW": 58200,
    "DFT": 81100,
    "EOE": 82200,
    "TDM": 83300,
}

MODEL = tla_trophy.W384L12_P6
validate_training_head_width(MODEL.width, MODEL.heads)

# Consolidated 9-set champion parent: big_scene_9set_jace_r2/jace-geometric-fast@40902
# u2500-ema (131,781,371 transitions, 71,414.37 active s, W384L12_P6 41.4M).
PARENT_EXPERIMENT = "big_scene_9set_jace_r2"
PARENT_JOB = "jace-geometric-fast"
PARENT_SEED = 40902
PARENT_UPDATE = 2500
PARENT_TRANSITIONS = 131_781_371
PARENT_NAME = "out/policies/00002500-ema.safetensors"
PARENT_SHA256 = "d108602d94f5f6b9b2a5a1763571e0a9b9e3a51d80c555762d178e8cdcfda9ca"
PARENT_SIZE_BYTES = 168_156_896
PARENT_URI = (
    f"r2://manabot/jobs/{PARENT_EXPERIMENT}/"
    f"{PARENT_JOB}@{PARENT_SEED}/{PARENT_NAME}"
)
PARENT_CHECKPOINT = CheckpointRef(
    experiment=PARENT_EXPERIMENT,
    job=PARENT_JOB,
    seed=PARENT_SEED,
    role="policy",
    name=PARENT_NAME,
    at={},
    artifact=ArtifactRef(
        uri=PARENT_URI,
        sha256=PARENT_SHA256,
        size_bytes=PARENT_SIZE_BYTES,
    ),
)

# Warm continuation schedule shared across all 3 arms:
# - Flat 3.0e-5 WSD plateau after 5 updates (81,920 transitions) of warm Adam.
# - Pinned mature tau matching standing 160M-decision tla-v4 curve at 131.78M transitions.
DECISIONS_PER_UPDATE = 256 * 64
WARMUP_TRANSITIONS = 5 * DECISIONS_PER_UPDATE
PLATEAU_LR = 3.0e-5
PARENT_TAU = 0.0066826

DEFAULT_JEPA_LOSS_WEIGHT = 0.25
DEFAULT_WDL_VALUE_LOSS_WEIGHT = 1.5

HOUR = 3600
ACTIVE_HOURS = 4
ACTIVE_SECONDS = ACTIVE_HOURS * HOUR
CHECKPOINT_SECONDS = float(HOUR)
MIDPOINT_HOUR = 2

# Colab ONLY (zero RunPod). Full-pool W384L12_P6 peaked at 18.32 GiB VRAM on L4 in
# `big_scene_9set_geometric_expansion` (5.44 GiB RAM). Reserve 20 GiB VRAM / 20 GiB
# RAM / 5 vCPUs so runs pack either 3+3 symmetrically on `colab-g4-s8` (80 GiB VRAM,
# 16 vCPUs) or 1 run/host on the `colab-l4-4x-s2` fallback (21 GiB usable VRAM, up to
# 4 concurrent L4s). Keep max_hours=11.9 so no job shortens a Colab lease;
# max_training_seconds + max_usd bound spend.
COLAB_LEASE_HOURS = 11.9
TRAIN_RESOURCES: Resources = Resources(vram_gb=20, ram_gb=20, vcpus=5)
MAX_USD_PER_RUN = Decimal("2.40")  # 6 x $2.40 = $14.40 <= $15.00 hard cap
COLAB_MAX_ATTEMPTS = 10

HEURISTIC = HEURISTIC_VERSION
PRECISION: EvalPrecision = "bf16"
CURVE_DEALS = range(16)
ENDPOINT_DEALS = range(32)
PARENT_H2H_DEALS = range(16)
EVAL_SHARD_USD = Decimal("0.20")
EVAL_EXTRAS = ("artifacts", "evaluation", "mlx")
EVAL_SETUP = machine_setup(" --extra artifacts --extra evaluation --extra mlx")

ENDPOINT_H2H_PAIRS: tuple[tuple[Arm, Arm], ...] = (
    ("action-effect-jepa", "control"),
    ("wdl-3bin-ac", "control"),
    ("action-effect-jepa", "wdl-3bin-ac"),
)


def parent_input() -> Input:
    return Input(
        name="parent.safetensors",
        key=f"sha256/{PARENT_SHA256}",
        sha256=PARENT_SHA256,
        size_bytes=PARENT_SIZE_BYTES,
        uri=PARENT_URI,
    )


class Config(tla_trophy.Config):
    model_config = ConfigDict(validate_by_name=True, serialize_by_alias=True)

    arm: Arm = "control"
    fixture: bool = False
    policy: PolicyConfig = Field(default=MODEL, alias="scene")
    updates: int = Field(default=10_000, ge=1)
    checkpoint_every: int = Field(default=10_000, ge=1)
    checkpoint_every_seconds: float | None = Field(default=CHECKPOINT_SECONDS, gt=0)
    max_training_seconds: float | None = Field(
        default=float(ACTIVE_SECONDS), gt=0, allow_inf_nan=False
    )
    plateau_lr: float = Field(default=PLATEAU_LR, gt=0, allow_inf_nan=False)
    jepa_loss_weight: float = Field(
        default=DEFAULT_JEPA_LOSS_WEIGHT, gt=0, allow_inf_nan=False
    )
    wdl_value_loss_weight: float = Field(
        default=DEFAULT_WDL_VALUE_LOSS_WEIGHT, gt=0, allow_inf_nan=False
    )


def _arm_auxiliary(
    config: Config,
) -> tuple[
    Any,
    float,
    bool,
    ActionEffectJepaConfig | None,
]:
    if config.arm == "wdl-3bin-ac":
        return (
            WDL_VALUE_HEAD,
            config.wdl_value_loss_weight,
            not config.fixture,
            None,
        )
    if config.arm == "action-effect-jepa":
        return (
            SCALAR_VALUE_HEAD,
            1.0,
            False,
            ActionEffectJepaConfig(loss_weight=config.jepa_loss_weight),
        )
    return SCALAR_VALUE_HEAD, 1.0, False, None


def _build_eight_set_source() -> tuple[UniformDecks, DeckSchedule]:
    decks: list[managym.Deck] = []
    entry_ids: list[str] = []
    group_sizes: list[int] = []
    for pop in TRAIN_POPULATIONS:
        pools: tuple[Pool, ...] = playable_population_pools(pop, "train")
        decks.extend(pool_deck(pool) for pool in pools)
        entry_ids.extend(f"{pop}:{pool.id}" for pool in pools)
        group_sizes.append(len(pools))
    source = UniformDecks(
        decks=tuple(decks),
        entry_ids=tuple(entry_ids),
        group_sizes=tuple(group_sizes),
        decklists="closed",
        sampling="uniform-independent-v1",
    )
    num_sets = len(TRAIN_POPULATIONS)
    schedule = DeckSchedule(
        groups=TRAIN_POPULATIONS,
        stages=(
            DeckStage(
                name="all-8set-no-msh",
                weights=(1.0 / num_sets,) * num_sets,
            ),
        ),
        same_group_prob=1.0,
    )
    return source, schedule


def settings(config: Config, *, pretrained: Path | None = None) -> SelfPlay:
    """Resolve matched SelfPlay settings for all 3 arms (zero new fields on SelfPlay)."""
    if config.fixture:
        base = gray_ogre_self_play(horizon=1)
        assert base.match is not None
        return base.model_copy(
            update={
                "device": config.device,
                "policy": PolicyConfig(
                    width=32,
                    heads=2,
                    depth=1,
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
                    tau_scale=PARENT_TAU,
                    tau_power=0.0,
                    advantage_quantile=0.75,
                    min_advantage=0.01,
                    minibatch_rows=4,
                    epochs=1,
                    filter_scope="actor_critic",
                    ema=0.99,
                    ema_warmup=True,
                ),
                "batch_closure": "exact-quota",
                "transitions": 4,
                "streams": config.streams,
                "workers": config.workers,
                "threads": config.threads,
                "checkpoint_every": config.checkpoint_every,
                "checkpoint_every_seconds": config.checkpoint_every_seconds,
                "checkpoint_weights": "ema",
                "checkpoint_learner": False,
                "game_errors": GameErrorPolicy(recover_capacity=True),
                "run_settings": config.run_settings,
            }
        )

    source, schedule = _build_eight_set_source()
    base = tla_trophy.settings(
        config,
        policy=config.policy,
        deck_source=source,
        deck_schedule=schedule,
    )
    assert isinstance(base.learning, DampedPolicyLearning)
    learning = base.learning.model_copy(
        update={
            "filter_scope": "actor_critic",
            "decision_schedule": None,
            "warmup_transitions": WARMUP_TRANSITIONS,
            "wsd_schedule": WsdSchedule(
                peak_lr=config.plateau_lr,
                final_lr=config.plateau_lr,
            ),
            "tau_scale": PARENT_TAU,
            "tau_power": 0.0,
        }
    )
    return base.model_copy(
        update={
            "pretrained": pretrained,
            "learning": learning,
            "checkpoint_every": config.checkpoint_every,
            "checkpoint_every_seconds": config.checkpoint_every_seconds,
            "checkpoint_weights": "ema",
            "checkpoint_learner": False,
        }
    )


def train(config: Config) -> None:
    admit_execution(config.device)
    value_head, value_loss_weight, adapt_scalar_to_wdl, jepa_config = _arm_auxiliary(
        config
    )
    with track(clocks=CLOCKS, config=config, strict=True) as run:
        pretrained = None if config.fixture else run.input("parent.safetensors")
        resolved = settings(config, pretrained=pretrained)
        self_play(
            resolved,
            run,
            updates=config.updates,
            max_training_seconds=config.max_training_seconds,
            value_head=value_head,
            value_loss_weight=value_loss_weight,
            adapt_scalar_to_wdl=adapt_scalar_to_wdl,
            jepa_config=jepa_config,
        )


def _env_vars(threads: int, *, fixture: bool) -> tuple[Variable, ...]:
    root = str(ROOT)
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
    fixture: bool = False,
    max_hours: float = COLAB_LEASE_HOURS,
) -> list[TrainingJob[Config]]:
    """Declare the 3 matched-compute warm-continuation arms on Colab (<= $15 cap)."""
    from experiments.in_loop_jepa_wdl import Config, train

    root = str(ROOT)
    train_inputs = (
        parent_input(),
        *(corpus_input(pop) for pop in TRAIN_POPULATIONS),
    )
    jobs: list[TrainingJob[Config]] = []
    for arm in ARMS:
        smoke = tla_trophy.smoke_config(
            Config,
            arm=arm,
            fixture=True,
            updates=1,
            checkpoint_every=1,
            checkpoint_every_seconds=None,
            max_training_seconds=None,
        )
        full = Config(arm=arm)
        jobs.append(
            TrainingJob(
                name=arm,
                train=train,
                config=smoke if fixture else full,
                smoke=smoke,
                seeds=(SEEDS[0],) if fixture else SEEDS,
                repo=None if fixture else root,
                revision=revision,
                setup=None if fixture else machine_setup(" --extra artifacts"),
                inputs=() if fixture else train_inputs,
                extras=() if fixture else ("artifacts",),
                environment=_env_vars(1 if fixture else full.threads, fixture=fixture),
                resources=None if fixture else TRAIN_RESOURCES,
                max_hours=max_hours,
                max_usd=MAX_USD_PER_RUN,
                max_attempts=COLAB_MAX_ATTEMPTS,
            )
        )
    return jobs


# ---------------------------------------------------------------------------
# Held-out multi-set evaluation (local $0 M4 Max MLX, ETUDE_EVAL_WORKERS=1)


class MultiSetDeal(StrictModel):
    population: Population
    first: int
    second: int
    seed: int
    precision: EvalPrecision = Field(
        default="bf16", exclude_if=lambda value: value == "float32"
    )


def _deal_for(population: Population, index: int) -> MultiSetDeal:
    return MultiSetDeal(
        population=population,
        first=index * 2,
        second=index * 2 + 1,
        seed=DEAL_SEEDS[population] + index,
        precision=PRECISION,
    )


def _multi_set_pairing(match: Match) -> PairingSpec:
    deal = MultiSetDeal.model_validate(match.config)
    pools = playable_population_pools(deal.population, "held_out")
    if max(deal.first, deal.second) >= len(pools):
        raise ValueError(
            f"{deal.population} held-out pool index {max(deal.first, deal.second)} "
            f"out of range ({len(pools)} playable pools)"
        )
    return filtered_pool_pairing(
        TrophyDeal(
            first=deal.first,
            second=deal.second,
            seed=deal.seed,
            precision=deal.precision,
        ),
        pools,
        corpus_input(deal.population).sha256,
        arena=f"iljw-{deal.population.lower()}",
    )


def play_batch(matches: Sequence[Match], emit: Emit) -> None:
    play_deals(matches, emit, _multi_set_pairing)


def _eval_environment(populations: Sequence[Population]) -> Environment:
    sources = (*scoring_sources(), Path(__file__).resolve())
    pop_hashes = {pop: corpus_input(pop).sha256 for pop in populations}
    return Environment(
        name="iljw-6set-closed-mlx",
        files=source_bundle_sha256(sources),
        config={
            "populations": pop_hashes,
            "heuristic_version": HEURISTIC,
            "precision": PRECISION,
            "card_digest": managym.world_identity()["card_digest"],
        },
    )


def checkpoint_at_hour(line: Line, hour: int) -> CheckpointRef | None:
    """First saved EMA checkpoint crossing `hour` active hours (or final at endpoint)."""
    if not line.ended:
        return None
    trained = [c for c in line.checkpoints if c.at.get("updates", 0) > 0]
    if not trained:
        return None
    if hour == ACTIVE_HOURS:
        return max(
            trained,
            key=lambda ref: (ref.at.get("training_seconds", 0), ref.at["updates"]),
        )
    return min(
        (
            ref
            for ref in trained
            if hour * HOUR <= ref.at.get("training_seconds", -1) < (hour + 1) * HOUR
        ),
        key=lambda ref: (ref.at["training_seconds"], ref.at["updates"]),
        default=None,
    )


def checkpoint_nearest_transitions(line: Line, target: int) -> CheckpointRef | None:
    trained = [
        ref
        for ref in line.checkpoints
        if ref.at.get("updates", 0) > 0 and "learner_transitions" in ref.at
    ]
    if not trained:
        return None
    return min(
        trained,
        key=lambda ref: (
            abs(int(ref.at["learner_transitions"]) - target),
            ref.at["updates"],
        ),
    )


def _is_smoke_state(state: ExperimentState) -> bool:
    if not state.runs:
        return False
    return all(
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
        for run in state.runs
    )


def _ended_lines(state: ExperimentState) -> dict[tuple[Arm, int], Line]:
    found: dict[tuple[Arm, int], Line] = {}
    for line in state.lines:
        if line.role != "policy" or not line.ended:
            continue
        if line.launch not in ARMS or line.seed not in SEEDS:
            continue
        key = (line.launch, int(line.seed))
        if key in found:
            raise ValueError(
                f"multiple ended lines for {line.launch}@{line.seed}; scope --source"
            )
        found[key] = line  # type: ignore[index]
    return found


def _shard_eval(
    name: str,
    seatings: list[Seating],
    *,
    inputs: tuple[Input, ...],
    environment: Environment,
    max_hours: float = 3.0,
) -> EvalJob:
    return EvalJob(
        play_batch=play_batch,
        tournament=Benchmark(
            name=name,
            environment=environment,
            rollups=CARD_ROLLUPS,
            seatings=tuple(seatings),
        ),
        inputs=inputs,
        environment=(Variable(name="ILJW_EVAL_SHARD", value=name),),
        setup=EVAL_SETUP,
        extras=EVAL_EXTRAS,
        max_hours=max_hours,
        max_usd=EVAL_SHARD_USD,
        max_attempts=3,
    )


def eval_jobs(state: ExperimentState) -> list[EvalJob]:
    """Schedule local $0 M4 Max MLX bf16 6-set (seen + unseen) evals and direct H2H."""
    if _is_smoke_state(state):
        return []

    lines = _ended_lines(state)
    if not lines:
        return []

    eval_inputs = tuple(corpus_input(pop) for pop in EVAL_POPULATIONS)
    environment = _eval_environment(EVAL_POPULATIONS)
    heuristic = trophy_heuristic(HEURISTIC)
    jobs: list[EvalJob] = []

    # 1. Parent 0h anchor vs native-v4 across all 6 eval sets (32 deals/set).
    parent_seats = [
        Seating(
            name=f"parent-0h-{pop.lower()}-native-deal-{i}",
            players=(
                CheckpointPlayer(name="geo-fast-u2500", checkpoint=PARENT_CHECKPOINT),
                heuristic,
            ),
            config=_deal_for(pop, i),
            games=1,
            tags=(
                "iljw-0h-native",
                f"iljw-set-{pop.lower()}",
                "iljw-seen" if pop in SEEN_EVAL_POPULATIONS else "iljw-unseen",
            ),
        )
        for pop in EVAL_POPULATIONS
        for i in ENDPOINT_DEALS
    ]
    jobs.append(
        _shard_eval(
            "iljw-0h-parent-native",
            parent_seats,
            inputs=eval_inputs,
            environment=environment,
        )
    )

    # 2. Midpoint (2h, 16 deals/set) and endpoint (4h, 32 deals/set) vs native-v4.
    for hour, deal_range in (
        (MIDPOINT_HOUR, CURVE_DEALS),
        (ACTIVE_HOURS, ENDPOINT_DEALS),
    ):
        seats: list[Seating] = []
        for seed in SEEDS:
            for arm in ARMS:
                line = lines.get((arm, seed))
                if line is None:
                    continue
                ref = checkpoint_at_hour(line, hour)
                if ref is None:
                    continue
                for pop in EVAL_POPULATIONS:
                    kind_tag = (
                        "iljw-seen" if pop in SEEN_EVAL_POPULATIONS else "iljw-unseen"
                    )
                    seats.extend(
                        Seating(
                            name=f"{arm}-s{seed}-{hour}h-{pop.lower()}-native-deal-{i}",
                            players=(CheckpointPlayer(name=arm, checkpoint=ref), heuristic),
                            config=_deal_for(pop, i),
                            games=1,
                            tags=(
                                f"iljw-{hour}h-native",
                                f"iljw-{arm}-native",
                                f"iljw-set-{pop.lower()}",
                                kind_tag,
                            ),
                        )
                        for i in deal_range
                    )
        if seats:
            jobs.append(
                _shard_eval(
                    f"iljw-{hour}h-native",
                    seats,
                    inputs=eval_inputs,
                    environment=environment,
                    max_hours=4.0,
                )
            )

    # 3. Direct same-seed pairwise H2H at 4h endpoint (32 deals/set x 6 sets).
    endpoints = {
        key: checkpoint_at_hour(line, ACTIVE_HOURS) for key, line in lines.items()
    }
    h2h_seats: list[Seating] = []
    for seed in SEEDS:
        for left, right in ENDPOINT_H2H_PAIRS:
            left_ref = endpoints.get((left, seed))
            right_ref = endpoints.get((right, seed))
            if left_ref is None or right_ref is None:
                continue
            pair_label = f"{left}-vs-{right}"
            for pop in EVAL_POPULATIONS:
                kind_tag = (
                    "iljw-seen" if pop in SEEN_EVAL_POPULATIONS else "iljw-unseen"
                )
                h2h_seats.extend(
                    Seating(
                        name=f"h2h-{pair_label}-s{seed}-{pop.lower()}-deal-{i}",
                        players=(
                            CheckpointPlayer(name=left, checkpoint=left_ref),
                            CheckpointPlayer(name=right, checkpoint=right_ref),
                        ),
                        config=_deal_for(pop, i),
                        games=1,
                        tags=(
                            f"iljw-h2h-{pair_label}",
                            "iljw-endpoint-h2h",
                            f"iljw-set-{pop.lower()}",
                            kind_tag,
                        ),
                    )
                    for i in ENDPOINT_DEALS
                )
    if h2h_seats:
        jobs.append(
            _shard_eval(
                "iljw-4h-h2h",
                h2h_seats,
                inputs=eval_inputs,
                environment=environment,
                max_hours=4.0,
            )
        )

    # 4. Direct 4h endpoint vs 0h parent geo-fast-u2500 (16 deals/set x 6 sets).
    vs_parent_seats: list[Seating] = []
    for seed in SEEDS:
        for arm in ARMS:
            ref = endpoints.get((arm, seed))
            if ref is None:
                continue
            for pop in EVAL_POPULATIONS:
                kind_tag = (
                    "iljw-seen" if pop in SEEN_EVAL_POPULATIONS else "iljw-unseen"
                )
                vs_parent_seats.extend(
                    Seating(
                        name=f"{arm}-s{seed}-4h-vs-parent-{pop.lower()}-deal-{i}",
                        players=(
                            CheckpointPlayer(name=arm, checkpoint=ref),
                            CheckpointPlayer(
                                name="geo-fast-u2500", checkpoint=PARENT_CHECKPOINT
                            ),
                        ),
                        config=_deal_for(pop, i),
                        games=1,
                        tags=(
                            f"iljw-vs-parent-{arm}",
                            "iljw-vs-parent",
                            f"iljw-set-{pop.lower()}",
                            kind_tag,
                        ),
                    )
                    for i in PARENT_H2H_DEALS
                )
    if vs_parent_seats:
        jobs.append(
            _shard_eval(
                "iljw-4h-vs-parent",
                vs_parent_seats,
                inputs=eval_inputs,
                environment=environment,
                max_hours=4.0,
            )
        )

    # 5. Equal-transitions H2H if action-effect-jepa trails control by >15% transitions.
    eq_seats: list[Seating] = []
    for seed in SEEDS:
        ctrl_line = lines.get((CONTROL, seed))
        ctrl_end = endpoints.get((CONTROL, seed))
        jepa_end = endpoints.get(("action-effect-jepa", seed))
        if (
            ctrl_line is None
            or ctrl_end is None
            or jepa_end is None
            or "learner_transitions" not in ctrl_end.at
            or "learner_transitions" not in jepa_end.at
        ):
            continue
        jepa_t = int(jepa_end.at["learner_transitions"])
        ctrl_t = int(ctrl_end.at["learner_transitions"])
        if jepa_t < int(0.85 * ctrl_t):
            ctrl_eq = checkpoint_nearest_transitions(ctrl_line, jepa_t)
            if ctrl_eq is not None and ctrl_eq != ctrl_end:
                for pop in EVAL_POPULATIONS:
                    eq_seats.extend(
                        Seating(
                            name=f"eqtrans-jepa-vs-control-s{seed}-{pop.lower()}-deal-{i}",
                            players=(
                                CheckpointPlayer(
                                    name="action-effect-jepa", checkpoint=jepa_end
                                ),
                                CheckpointPlayer(name=CONTROL, checkpoint=ctrl_eq),
                            ),
                            config=_deal_for(pop, i),
                            games=1,
                            tags=(
                                "iljw-eqtrans-h2h",
                                f"iljw-set-{pop.lower()}",
                            ),
                        )
                        for i in ENDPOINT_DEALS
                    )
    if eq_seats:
        jobs.append(
            _shard_eval(
                "iljw-eqtrans-h2h",
                eq_seats,
                inputs=eval_inputs,
                environment=environment,
                max_hours=3.0,
            )
        )

    return jobs


# ---------------------------------------------------------------------------
# Report declaration


def report() -> Report:
    return Report(
        title=(
            "In-Loop Action-Effect Play-Dynamics JEPA and 3-Bin WDL (actor_critic) "
            "on the 9-Set Scene Champion"
        ),
        summary=(
            "Paused after a 10-minute solo G4 abort (~$0.21 spent of $15 cap, 0 "
            "checkpoints): Colab then returned HTTP 503 across both G4 and L4 even "
            "after a 20-min quiet cooldown. The 0h geo-fast u2500-ema parent anchor "
            "is measured (TLA tactics 35/91, Value Lens ECE 6.91 pp, unseen card-role "
            "Macro-F1 0.769); in-loop Action-Effect JEPA and 3-bin WDL on "
            "actor_critic remain untested."
        ),
        tier="experiment",
        verdict="inconclusive",
        revisit=(
            "Colab G4/L4 capacity returns or RunPod is authorized for this experiment",
            "4aa838 (MSH) lands",
            "a newer multi-set champion replaces geo-fast u2500-ema",
        ),
        tags=(
            "jepa",
            "wdl",
            "scene",
            "tactics",
            "calibration",
            "unseen-sets",
            "training",
        ),
        body=markdown_file("reports/in_loop_jepa_wdl.md"),
        clock="training_seconds",
        baseline=CONTROL,
        score=Score(
            table="plays", value="score", unit="games", reference=0.5, range=(0, 1)
        ),
        evals=(
            Curve(
                title="Seen sets vs native-v4 (TLA, FDN, VOW)",
                matches=Matches(tag="iljw-seen"),
                opponent="heuristic",
            ),
            Curve(
                title="Strictly unseen sets vs native-v4 (DFT, EOE, TDM)",
                matches=Matches(tag="iljw-unseen"),
                opponent="heuristic",
            ),
            *(
                Curve(
                    title=f"{pop} vs native-v4",
                    matches=Matches(tag=f"iljw-set-{pop.lower()}"),
                    opponent="heuristic",
                )
                for pop in EVAL_POPULATIONS
            ),
            Curve(
                title="4h endpoint direct pairwise head-to-head (6 sets)",
                matches=Matches(tag="iljw-endpoint-h2h"),
            ),
            Curve(
                title="4h endpoint vs 0h geo-fast-u2500 parent (6 sets)",
                matches=Matches(tag="iljw-vs-parent"),
            ),
        ),
        ml=(
            *ML,
            Series(
                title="In-loop JEPA dynamics cosine similarity",
                keys=(
                    "jepa/cosine_sim",
                    "jepa/identity_cosine",
                    "jepa/delta_gain",
                    "jepa/board_cosine",
                    "jepa/viewer_cosine",
                    "jepa/turn_cosine",
                ),
                unit="cosine",
            ),
            Series(
                title="In-loop JEPA loss & predictor gradient norm",
                keys=(
                    "jepa/loss",
                    "jepa/valid_fraction",
                    "jepa/predictor_grad_norm",
                ),
                unit="value",
            ),
        ),
        perf=PERF,
    )


# ---------------------------------------------------------------------------
# Local $0 Pillar 1 (Tactics) & Pillar 3 (Value Lens + Card-Role / DFT Probes)


def _fetch_checkpoint(ref: CheckpointRef, cache_dir: Path) -> Path:
    from manabot.infra.artifacts import fetch_etude_checkpoint

    cache_dir.mkdir(parents=True, exist_ok=True)
    prefix = (
        f"{ref.policy.job}_{ref.policy.seed}"
        if ref.policy is not None
        else (ref.address or "checkpoint")
    )
    safe = re.sub(
        r"[^a-zA-Z0-9._-]+",
        "_",
        f"{prefix}_{Path(ref.name or ref.artifact.uri).name}",
    )
    return fetch_etude_checkpoint(ref.artifact, cache_dir / safe)


def _resolve_endpoints(
    source: str, experiment: str, cache_dir: Path
) -> dict[str, Path]:
    from etude.experiment import observe

    resolved: dict[str, Path] = {
        "geo-fast-u2500": _fetch_checkpoint(PARENT_CHECKPOINT, cache_dir)
    }
    state = observe(source, experiment)
    for (arm, seed), line in sorted(_ended_lines(state).items()):
        ref = checkpoint_at_hour(line, ACTIVE_HOURS)
        if ref is not None:
            resolved[f"{arm}@s{seed}"] = _fetch_checkpoint(ref, cache_dir)
    return resolved


def run_tactics(
    checkpoints: dict[str, Path],
    *,
    out_dir: Path,
    backend: Literal["mlx", "torch"] = "mlx",
    max_positions: int | None = None,
) -> dict[str, Any]:
    """Score the 91-position TLA tactics suite (`subset='tla'`) sequentially."""
    from dataclasses import replace as dc_replace

    from manabot.tactics.admission import SUITE_ROOT, load_suite
    from manabot.tactics.matrix import MatrixEntry, score_matrix, write_matrix

    out_dir.mkdir(parents=True, exist_ok=True)
    suite = load_suite(SUITE_ROOT, subset="tla")
    if max_positions is not None:
        suite = dc_replace(suite, positions=suite.positions[:max_positions])
    entries: list[MatrixEntry] = [
        MatrixEntry(label="random", solver="random", group="baseline"),
        MatrixEntry(label="heuristic", solver="heuristic", group="baseline"),
        *(
            MatrixEntry(label=label, solver=path, group="checkpoint")
            for label, path in checkpoints.items()
        ),
    ]
    matrix = score_matrix(suite, entries, workers=1, backend=backend)
    write_matrix(out_dir / "tactics_matrix", matrix)
    summary = {
        "suite_identity": matrix.suite_identity,
        "positions": len(suite.positions),
        "backend": backend,
        "rows": [
            {
                "label": row.label,
                "overall_solved": row.score.overall.solved if row.score.overall else 0,
                "overall_trials": row.score.overall.trials if row.score.overall else 0,
                "overall_rate": row.score.overall.rate if row.score.overall else None,
                "failures": len(row.score.failures),
                "categories": {
                    cat: {
                        "solved": agg.solved,
                        "trials": agg.trials,
                        "rate": agg.rate,
                    }
                    for cat, agg in row.score.categories.items()
                },
            }
            for row in matrix.rows
        ],
    }
    atomic_json(out_dir / "tactics_summary.json", summary)
    return summary


def run_value_lens_audit(
    checkpoints: dict[str, Path],
    *,
    out_dir: Path,
    backend: Literal["mlx", "torch"] = "mlx",
    precision: EvalPrecision = "bf16",
    roots: int = 128,
    pilot: int = 16,
    half: int = 16,
    streams: int = 16,
    seed: int = 94801,
) -> dict[str, Any]:
    """Capture 1 shared TLA+FDN root pack on parent and score all checkpoints."""
    from manabot.backends.inference import load_evaluator
    from manabot.eval.probe_decks import deck_populations
    from manabot.eval.value_lens import (
        LensCapture,
        capture_root_pack,
        load_root_pack,
        save_root_pack,
        score_root_pack,
    )
    from manabot.infra.identity import file_sha256

    out_dir.mkdir(parents=True, exist_ok=True)
    pack_path = out_dir / "root-pack.json"
    device = "mlx" if backend == "mlx" else "cpu"
    parent_path = checkpoints["geo-fast-u2500"]
    if not pack_path.is_file():
        parent_eval = load_evaluator(parent_path, precision, device=device)
        pack, failures = capture_root_pack(
            parent_eval,
            file_sha256(parent_path),
            deck_populations("tla-fdn"),
            LensCapture(
                games=roots,
                roots=roots,
                streams=streams,
                pilot=pilot,
                half=half,
                seed=seed,
            ),
        )
        save_root_pack(pack_path, pack)
        atomic_json(out_dir / "capture_failures.json", dict(failures))
    else:
        pack = load_root_pack(pack_path)

    results: dict[str, Any] = {}
    for label, path in checkpoints.items():
        evaluator = load_evaluator(path, precision, device=device)
        modes = ("parent",) if label == "geo-fast-u2500" else ("parent", "self")
        scored = score_root_pack(evaluator, pack, streams=streams, continuations=modes)
        results[label] = {
            mode: {
                "roots": rep.roots,
                "critic_reads": rep.critic_reads,
                "failed_scoring_rollouts": rep.failed_scoring_rollouts,
                "slices": {k: asdict(v) for k, v in rep.slices.items()},
            }
            for mode, rep in scored.items()
        }
    atomic_json(out_dir / "value_lens_summary.json", results)
    return results


_ROLE_PATTERNS: dict[str, re.Pattern[str]] = {
    "sweeper": re.compile(
        r"\b(destroy all|exile all|all creatures get -|deals \d+ damage to each creature)\b",
        re.IGNORECASE,
    ),
    "removal": re.compile(
        r"\b(destroy target|exile target|deals \d+ damage to target|target creature gets -|fight target)\b",
        re.IGNORECASE,
    ),
    "ramp": re.compile(
        r"\b(search your library for a basic land|add \{[wubrgc]\}|treasure token)\b",
        re.IGNORECASE,
    ),
    "cantrip": re.compile(r"\bdraw a card\b", re.IGNORECASE),
    "trick": re.compile(
        r"\btarget creature gets \+\d+/\+\d+ until end of turn\b", re.IGNORECASE
    ),
}


def run_card_role_probe(
    checkpoints: dict[str, Path],
    *,
    out_dir: Path,
    device: str = "cpu",
) -> dict[str, Any]:
    """5-fold ridge/linear Macro-F1 on unseen card functional roles via `encode_card_rules`."""
    import torch

    from manabot.backends.torch.arrays import to_numpy
    from manabot.backends.torch.checkpoint import restore_policy
    from manabot.policy.checkpoint import read_metadata, read_policy_checkpoint

    out_dir.mkdir(parents=True, exist_ok=True)
    seen_cards: set[str] = set()
    for pop in (*TRAIN_POPULATIONS, "MSH"):
        for split in ("train", "held_out"):
            for pool in playable_population_pools(pop, split):
                seen_cards.update(pool.cards.keys())
                seen_cards.update(pool.human_build.keys())

    catalog = json.loads(managym.card_definitions_json())
    defs: list[int] = []
    labels: list[int] = []
    role_names = tuple(_ROLE_PATTERNS)
    for def_id, card in enumerate(catalog):
        name = card.get("name", "")
        if not name or name in seen_cards:
            continue
        text = str(card.get("text_box") or "")
        matched = [i for i, role in enumerate(role_names) if _ROLE_PATTERNS[role].search(text)]
        if len(matched) == 1:
            defs.append(def_id)
            labels.append(matched[0])

    y = np.asarray(labels, dtype=np.int64)
    n_classes = len(role_names)
    rng = np.random.default_rng(94901)
    perm = rng.permutation(len(defs))
    folds = np.array_split(perm, 5)

    out: dict[str, Any] = {"n_unseen_cards": len(defs), "roles": list(role_names), "arms": {}}
    for label, path in checkpoints.items():
        meta = read_metadata(path)
        ckpt = read_policy_checkpoint(path, meta)
        pol = restore_policy(ckpt).to(device).eval()
        chunks = []
        with torch.inference_mode():
            for start in range(0, len(defs), 256):
                batch_ids = tuple(defs[start : start + 256])
                chunks.append(to_numpy(pol.encode_card_rules(batch_ids).float()))
        x = np.concatenate(chunks, axis=0) if chunks else np.zeros((0, pol.config.width))
        x = x / np.maximum(np.linalg.norm(x, axis=1, keepdims=True), 1e-8)
        preds = np.zeros_like(y)
        for fold in folds:
            train_mask = np.ones(len(defs), dtype=bool)
            train_mask[fold] = False
            x_tr, y_tr = x[train_mask], y[train_mask]
            y_oh = np.eye(n_classes, dtype=np.float32)[y_tr]
            w = np.linalg.solve(
                x_tr.T @ x_tr + 1.0 * np.eye(x.shape[1], dtype=np.float32),
                x_tr.T @ y_oh,
            )
            preds[fold] = (x[fold] @ w).argmax(axis=1)
        f1s: dict[str, float] = {}
        for c, rname in enumerate(role_names):
            tp = int(((preds == c) & (y == c)).sum())
            fp = int(((preds == c) & (y != c)).sum())
            fn = int(((preds != c) & (y == c)).sum())
            denom = 2 * tp + fp + fn
            f1s[rname] = (2.0 * tp / denom) if denom else 0.0
        out["arms"][label] = {
            "macro_f1": float(np.mean(list(f1s.values()))),
            "per_role_f1": f1s,
        }
    atomic_json(out_dir / "card_role_probe.json", out)
    return out


def _cli() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="cmd", required=True)
    for name in ("tactics", "value-lens", "probes"):
        p = sub.add_parser(name)
        p.add_argument("--source", default="r2://manabot/jobs")
        p.add_argument("--experiment", default="in_loop_jepa_wdl")
        p.add_argument("--out", type=Path, default=ROOT / ".runs/in_loop_jepa_wdl")
        p.add_argument("--backend", choices=("mlx", "torch"), default="mlx")
        if name == "tactics":
            p.add_argument("--max-positions", type=int, default=None)
        if name == "value-lens":
            p.add_argument("--roots", type=int, default=128)
            p.add_argument("--pilot", type=int, default=16)
            p.add_argument("--half", type=int, default=16)
            p.add_argument("--streams", type=int, default=16)
    args = parser.parse_args()
    cache = args.out / "checkpoints"
    ckpts = _resolve_endpoints(args.source, args.experiment, cache)
    if args.cmd == "tactics":
        res = run_tactics(
            ckpts,
            out_dir=args.out / "tactics",
            backend=args.backend,
            max_positions=args.max_positions,
        )
        print(json.dumps(res, indent=2))
    elif args.cmd == "value-lens":
        res = run_value_lens_audit(
            ckpts,
            out_dir=args.out / "value_lens",
            backend=args.backend,
            roots=args.roots,
            pilot=args.pilot,
            half=args.half,
            streams=args.streams,
        )
        print(json.dumps(res, indent=2))
    else:
        res = run_card_role_probe(ckpts, out_dir=args.out / "probes")
        print(json.dumps(res, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(_cli())
