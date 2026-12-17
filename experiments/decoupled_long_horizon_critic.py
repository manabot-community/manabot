"""Decoupled long-horizon critic screen: detached MC head, privileged distillation, and aux MC trunk.

Compares four matched-budget Scene (`W256L12_P6`, RMSNorm + SwiGLU, 6-layer
rotary Transformer program encoder, `card_frames=False`, exact-quota
`transitions=64`, post-plateau `3.0e-5` LR and mature `tau`, `ema=0.99` with
warmup, EMA checkpoints) continuations warm-started from `u1500-ema`
(`tla_scene_big_screen/swiglu-w256l12-p6@40903`, 75.31% vs `native-v4`), packed
onto one shared Colab G4 (`--rent colab-g4-s8`, zero RunPod, `3.0` active hours
per arm, `max_hours <= 4.0`, `<= $8.00` total cap):

1. `control` — standing Scene (`filter_scope="actor_critic"`, GAE `value_lambda=0.80`, scalar MSE).
2. `detached-mc-head` — standing GAE critic for policy advantages plus a
   stop-gradient (`detach()`) auxiliary Monte Carlo (`mc_lambda=1.0`, self-bootstrapped
   at exact-quota cuts) value head trained on 4,096 uniform uncensored rows/update.
3. `privileged-critic-distill` — standing GAE critic plus an asymmetric privileged
   critic seeing both viewer and opponent-hand Scene features trained on `mc_lambda=1.0`
   outcomes and distilled into the viewer-safe detached public value head.
4. `aux-mc-trunk` — same decoupled MC head as `detached-mc-head` plus a damped
   (`trunk_weight=0.25`) auxiliary MC gradient into the shared Scene trunk on active
   minibatch rows (keeping GAE advantages untouched), separating representation vs
   readout limits.

Local `$0` scoring on M4 Max MLX (`ETUDE_EVAL_WORKERS=1 MANABOT_EVAL_DEVICE=mlx`):
- Held-out TLA play vs `native-v4` (`64` deals at `1h`, `2h`, `3h` + `0h` anchor).
- Direct paired H2H (`64` deals) at `3h` active time (every challenger vs `control`,
  plus `privileged-critic-distill` and `aux-mc-trunk` vs `detached-mc-head`).
- Real-Game Value Lens (`scripts/run_value_lens.py`, `128` held-out TLA roots,
  `pilot=16`, `half=16`, `seed=78801`, parent + `--self-rollouts`) measuring
  split-half `gap_mse`, RMSE, Brier, 10-bin ECE, and correlation across phases.

    uv run etude check experiments/decoupled_long_horizon_critic.py
    doppler run -p manabot -c prd -- uv run etude launch \
        experiments/decoupled_long_horizon_critic.py --revision COMMIT \
        --rent colab-g4-s8 --quote
    ETUDE_EVAL_WORKERS=1 MANABOT_EVAL_DEVICE=mlx doppler run -p loopflow -c prd -- \
        uv run etude eval experiments/decoupled_long_horizon_critic.py \
        --source r2://manabot/jobs
"""

from decimal import Decimal
from typing import Literal, get_args

from etude import Resources
from etude.checkpoints import CheckpointRef
from etude.eval.records import (
    Benchmark,
    CheckpointPlayer,
    Environment,
    Line,
    Seating,
)
from etude.jobs import EvalJob, ExperimentState, TrainingJob
from etude.records import ArtifactRef
from etude.report import Curve, Matches, Report, Score, Series, markdown_file
from etude.spec import Input, Variable
from etude.train.tracking import track
from pydantic import ConfigDict, Field

from manabot.backends.torch.runtime import admit_execution
from manabot.eval import tla_trophy_deals
from manabot.eval.card_metrics import CARD_ROLLUPS
from manabot.experiment.setup import machine_setup
from manabot.infra.config import validate_training_head_width
from manabot.policy.config import PolicyConfig
from manabot.recipes import tla_trophy
from manabot.recipes.builders import gray_ogre_self_play
from manabot.sim.heuristic import HEURISTIC_VERSION
from manabot.training.decoupled_critic import DecoupledCriticConfig
from manabot.training.learning import (
    DampedPolicyLearning,
    LearnerDecisionSchedule,
    WsdSchedule,
)
from manabot.training.loops.self_play import CLOCKS, SelfPlay, self_play
from manabot.training.panels import ML, PERF
from manabot.training.state.game_errors import GameErrorPolicy

Arm = Literal[
    "control",
    "detached-mc-head",
    "privileged-critic-distill",
    "aux-mc-trunk",
]
ARMS: tuple[Arm, ...] = get_args(Arm)
CONTROL: Arm = "control"
CHALLENGERS: tuple[Arm, ...] = (
    "detached-mc-head",
    "privileged-critic-distill",
    "aux-mc-trunk",
)
SEED = 87701

MODEL = tla_trophy.W256L12_P6
validate_training_head_width(MODEL.width, MODEL.heads)

# Canonical warm post-plateau Scene champion pinned on main (experiments/post_plateau_exit.py):
# tla_scene_big_screen / swiglu-w256l12-p6@40903 update 1500 EMA (76.8M decisions,
# 75.31% +- 1.60% vs native-v4 on 160 held-out TLA deals).
ANCHOR_EXPERIMENT = "tla_scene_big_screen"
ANCHOR_JOB = "swiglu-w256l12-p6"
ANCHOR_SEED = 40903
ANCHOR_UPDATE = 1500
ANCHOR_TRANSITIONS = 76_824_433
ANCHOR_NAME = "out/policies/00001500-ema.safetensors"
ANCHOR_SHA256 = "2bd2fafef222673338866102e8dec5069a5a0ac73143a4226706f8399f75d5c8"
ANCHOR_SIZE_BYTES = 76_535_328
ANCHOR_URI = (
    f"r2://manabot/jobs/{ANCHOR_EXPERIMENT}/{ANCHOR_JOB}@{ANCHOR_SEED}/{ANCHOR_NAME}"
)
ANCHOR_CHECKPOINT = CheckpointRef(
    experiment=ANCHOR_EXPERIMENT,
    job=ANCHOR_JOB,
    seed=ANCHOR_SEED,
    role="policy",
    name=ANCHOR_NAME,
    at={},
    artifact=ArtifactRef(
        uri=ANCHOR_URI,
        sha256=ANCHOR_SHA256,
        size_bytes=ANCHOR_SIZE_BYTES,
    ),
)

PLATEAU_LR = 3.0e-5
HALF_HOUR = 1800
HOUR = 3600
ACTIVE_HOURS = 3
ACTIVE_SECONDS = ACTIVE_HOURS * HOUR
CHECKPOINT_SECONDS = float(HALF_HOUR)
EVAL_HOURS: tuple[int, ...] = (1, 2, ACTIVE_HOURS)

# Colab G4 ONLY (zero RunPod). Pack all 4 w256l12-p6 arms onto one colab-g4-s8
# (4 x 10 GiB VRAM = 40 GiB / 96 GiB; 4 x 9 GiB RAM; 4 x 2 vCPUs = 8 vCPUs).
# Keep max_hours <= 4.0 and hard cap <= $8.00 total (4 x $2.00 = $8.00).
COLAB_MAX_HOURS = 4.0
TRAIN_RESOURCES: Resources = tla_trophy.training_resources(MODEL)
MAX_USD_PER_ARM = Decimal("2.00")
COLAB_MAX_ATTEMPTS = 8

HEURISTIC = HEURISTIC_VERSION  # "native-v4"
PRECISION = "bf16"
DEALS = range(64)
EVAL_SHARD_USD = Decimal("0.20")
EVAL_EXTRAS = ("artifacts", "evaluation", "mlx")
EVAL_SETUP = machine_setup(" --extra artifacts --extra evaluation --extra mlx")

ENDPOINT_H2H_PAIRS: tuple[tuple[Arm, Arm], ...] = (
    ("detached-mc-head", "control"),
    ("privileged-critic-distill", "control"),
    ("aux-mc-trunk", "control"),
    ("privileged-critic-distill", "detached-mc-head"),
    ("aux-mc-trunk", "detached-mc-head"),
)


def anchor_input() -> Input:
    return Input(
        name="anchor.safetensors",
        key=f"sha256/{ANCHOR_SHA256}",
        sha256=ANCHOR_SHA256,
        size_bytes=ANCHOR_SIZE_BYTES,
        uri=ANCHOR_URI,
    )


def decoupled_config(
    arm: Arm, *, fixture: bool = False
) -> DecoupledCriticConfig | None:
    rows = 8 if fixture else 4096
    minibatch = 4 if fixture else 256
    match arm:
        case "control":
            return None
        case "detached-mc-head":
            return DecoupledCriticConfig(
                mode="detached_mc",
                mc_lambda=1.0,
                learning_rate=1e-4,
                rows_per_update=rows,
                minibatch_rows=minibatch,
                ema=0.99,
            )
        case "privileged-critic-distill":
            return DecoupledCriticConfig(
                mode="privileged_distill",
                mc_lambda=1.0,
                learning_rate=1e-4,
                rows_per_update=rows,
                minibatch_rows=minibatch,
                distill_outcome_blend=0.0,
                ema=0.99,
            )
        case "aux-mc-trunk":
            return DecoupledCriticConfig(
                mode="aux_mc_trunk",
                mc_lambda=1.0,
                learning_rate=1e-4,
                rows_per_update=rows,
                minibatch_rows=minibatch,
                trunk_weight=0.25,
                ema=0.99,
            )


def _parent_tau(base: SelfPlay) -> float:
    """Read standing tla-v4 tau at u1500's 76.8M learner decisions."""
    learning = base.learning
    assert isinstance(learning, DampedPolicyLearning)
    _, tau = learning.rates(ANCHOR_UPDATE + 1, learner_transitions=ANCHOR_TRANSITIONS)
    return tau


class Config(tla_trophy.Config):
    model_config = ConfigDict(validate_by_name=True, serialize_by_alias=True)

    arm: Arm = CONTROL
    fixture: bool = False
    policy: PolicyConfig = Field(default=MODEL, alias="scene")
    updates: int = Field(default=10_000, ge=1)
    checkpoint_every: int = Field(default=10_000, ge=1)
    checkpoint_every_seconds: float | None = Field(default=CHECKPOINT_SECONDS, gt=0)
    max_training_seconds: float | None = Field(
        default=float(ACTIVE_SECONDS), gt=0, allow_inf_nan=False
    )
    plateau_lr: float = Field(default=PLATEAU_LR, gt=0, allow_inf_nan=False)
    workers: int = Field(default=4, ge=1)
    threads: int = Field(default=2, ge=1)


def settings(config: Config) -> SelfPlay:
    decoupled = decoupled_config(config.arm, fixture=config.fixture)
    if config.fixture:
        base = gray_ogre_self_play(horizon=2)
        assert base.match is not None
        return base.model_copy(
            update={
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
                    wsd_schedule=WsdSchedule(
                        peak_lr=config.plateau_lr, final_lr=config.plateau_lr
                    ),
                    tau_scale=0.008,
                    tau_power=0.0,
                    advantage_quantile=0.75,
                    min_advantage=0.01,
                    minibatch_rows=4,
                    warmup_transitions=4,
                    epochs=1,
                    ema=0.99,
                    ema_warmup=True,
                ),
                "decoupled_critic": decoupled,
                "batch_closure": "exact-quota",
                "transitions": 2,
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

    base = tla_trophy.settings(config, policy=config.policy)
    parent_tau = _parent_tau(base)
    learning = base.learning
    assert isinstance(learning, DampedPolicyLearning)
    minibatch_rows = learning.minibatch_rows or 256
    return base.model_copy(
        update={
            "learning": learning.model_copy(
                update={
                    "decision_schedule": LearnerDecisionSchedule(
                        transitions=tla_trophy.DEFAULT_SCHEDULE_TRANSITIONS
                    ),
                    "wsd_schedule": WsdSchedule(
                        peak_lr=config.plateau_lr,
                        final_lr=config.plateau_lr,
                    ),
                    "warmup_transitions": 5 * minibatch_rows,
                    "tau_scale": parent_tau,
                    "tau_power": 0.0,
                    "ema": 0.99,
                    "ema_warmup": True,
                }
            ),
            "decoupled_critic": decoupled,
            "batch_closure": "exact-quota",
            "checkpoint_every": config.checkpoint_every,
            "checkpoint_every_seconds": config.checkpoint_every_seconds,
            "checkpoint_weights": "ema",
            "checkpoint_learner": False,
        }
    )


def train(config: Config) -> None:
    admit_execution(config.device)
    with track(clocks=CLOCKS, config=config, strict=True) as run:
        resolved = settings(config)
        if not config.fixture:
            resolved = resolved.model_copy(
                update={"pretrained": run.input("anchor.safetensors")}
            )
        self_play(
            resolved,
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
    fixture: bool = False,
    max_hours: float = COLAB_MAX_HOURS,
) -> list[TrainingJob[Config]]:
    """Declare the 4 matched-budget decoupled critic arms on shared Colab G4."""
    from experiments.decoupled_long_horizon_critic import Config, train

    root = str(tla_trophy.ROOT)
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
                seeds=(SEED,),
                repo=None if fixture else root,
                revision=revision,
                setup=None if fixture else machine_setup(" --extra artifacts"),
                inputs=() if fixture else (tla_trophy.corpus_input(), anchor_input()),
                extras=() if fixture else ("artifacts",),
                environment=_env_vars(1 if fixture else full.threads, fixture=fixture),
                resources=None if fixture else TRAIN_RESOURCES,
                max_hours=max_hours,
                max_usd=MAX_USD_PER_ARM,
                max_attempts=COLAB_MAX_ATTEMPTS,
            )
        )
    return jobs


def checkpoint_at_hour(line: Line, hour: int) -> CheckpointRef | None:
    """First saved EMA checkpoint crossing `hour` active hours within `[h, h+1)`."""
    if not line.ended:
        return None
    if hour == ACTIVE_HOURS:
        trained = [c for c in line.checkpoints if c.at.get("updates", 0) > 0]
        return max(
            trained,
            key=lambda ref: (ref.at.get("training_seconds", 0), ref.at["updates"]),
            default=None,
        )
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


def checkpoint_nearest_transitions(line: Line, target: int) -> CheckpointRef | None:
    """Saved EMA checkpoint closest to `target` learner transitions."""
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


def _ended_lines(state: ExperimentState) -> dict[Arm, Line]:
    found: dict[Arm, Line] = {}
    for line in state.lines:
        if line.role != "policy" or not line.ended or line.seed != SEED:
            continue
        if line.launch not in ARMS:
            continue
        arm: Arm = line.launch  # type: ignore[assignment]
        if arm in found:
            raise ValueError(
                f"multiple ended lines for {arm}@{SEED}; scope --source to one cohort"
            )
        found[arm] = line
    return found


def _is_smoke_state(state: ExperimentState) -> bool:
    if not state.runs:
        return False
    return all(
        not any(
            c.at.get("training_seconds", 0) >= HALF_HOUR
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


def _shard_eval(
    name: str,
    seatings: list[Seating],
    *,
    pools: Input,
    environment: Environment,
    max_hours: float = 2.0,
) -> EvalJob:
    return EvalJob(
        play_batch=tla_trophy_deals.play_batch,
        tournament=Benchmark(
            name=name,
            environment=environment,
            rollups=CARD_ROLLUPS,
            seatings=tuple(seatings),
        ),
        inputs=(pools,),
        environment=(Variable(name="DLHC_EVAL_SHARD", value=name),),
        setup=EVAL_SETUP,
        extras=EVAL_EXTRAS,
        max_hours=max_hours,
        max_usd=EVAL_SHARD_USD,
        max_attempts=3,
    )


def eval_jobs(state: ExperimentState) -> list[EvalJob]:
    """Schedule local $0 M4 Max MLX bf16 held-out play vs native-v4 and direct H2H."""
    if _is_smoke_state(state):
        return []

    lines = _ended_lines(state)
    if not lines:
        return []

    pools = tla_trophy.corpus_input()
    environment = tla_trophy_deals.trophy_environment(pools.sha256)
    heuristic = tla_trophy_deals.trophy_heuristic(HEURISTIC)
    jobs: list[EvalJob] = []

    # 1. Held-out play vs native-v4 at 1h, 2h, and 3h active-time milestones.
    scheduled_native: dict[Arm, set[str]] = {arm: set() for arm in ARMS}
    for hour in EVAL_HOURS:
        seats: list[Seating] = []
        for arm in ARMS:
            line = lines.get(arm)
            if line is None:
                continue
            ref = checkpoint_at_hour(line, hour)
            if ref is None:
                continue
            scheduled_native[arm].add(ref.name)
            seats.extend(
                Seating(
                    name=f"{arm}-{hour}h-native-deal-{i}",
                    players=(CheckpointPlayer(name=arm, checkpoint=ref), heuristic),
                    config=tla_trophy_deals.held_out_deal(i, PRECISION),
                    games=1,
                    tags=(f"dlhc-{hour}h-native", f"dlhc-{arm}-native"),
                )
                for i in DEALS
            )
        if seats:
            jobs.append(
                _shard_eval(
                    f"dlhc-{hour}h-native",
                    seats,
                    pools=pools,
                    environment=environment,
                )
            )

    # 2. Direct paired H2H at the 3h active-time endpoint (64 deals / 256 games each).
    endpoints = {
        arm: checkpoint_at_hour(line, ACTIVE_HOURS) for arm, line in lines.items()
    }
    endpoint_seats: list[Seating] = []
    for left, right in ENDPOINT_H2H_PAIRS:
        left_ref = endpoints.get(left)
        right_ref = endpoints.get(right)
        if left_ref is None or right_ref is None:
            continue
        label = f"{left}-vs-{right}"
        endpoint_seats.extend(
            Seating(
                name=f"endpoint-{label}-deal-{i}",
                players=(
                    CheckpointPlayer(name=left, checkpoint=left_ref),
                    CheckpointPlayer(name=right, checkpoint=right_ref),
                ),
                config=tla_trophy_deals.held_out_deal(i, PRECISION),
                games=1,
                tags=(f"dlhc-endpoint-{label}", "dlhc-endpoint-h2h"),
            )
            for i in DEALS
        )
    if endpoint_seats:
        jobs.append(
            _shard_eval(
                "dlhc-endpoint-h2h",
                endpoint_seats,
                pools=pools,
                environment=environment,
                max_hours=3.0,
            )
        )

    # 3. Equal-decision comparison if any challenger trails control by >15% transitions.
    control_end = endpoints.get(CONTROL)
    challenger_finals = [
        int(endpoints[arm].at["learner_transitions"])
        for arm in CHALLENGERS
        if endpoints.get(arm) is not None and "learner_transitions" in endpoints[arm].at
    ]
    if (
        challenger_finals
        and control_end is not None
        and "learner_transitions" in control_end.at
    ):
        target_transitions = min(challenger_finals)
        control_total = int(control_end.at["learner_transitions"])
        if target_transitions < int(0.85 * control_total):
            eq_control = checkpoint_nearest_transitions(
                lines[CONTROL], target_transitions
            )
            if eq_control is not None:
                if eq_control.name not in scheduled_native[CONTROL]:
                    jobs.append(
                        _shard_eval(
                            "dlhc-eqdec-native",
                            [
                                Seating(
                                    name=f"{CONTROL}-eqdec-native-deal-{i}",
                                    players=(
                                        CheckpointPlayer(
                                            name=CONTROL, checkpoint=eq_control
                                        ),
                                        heuristic,
                                    ),
                                    config=tla_trophy_deals.held_out_deal(i, PRECISION),
                                    games=1,
                                    tags=(
                                        "dlhc-eqdec-native",
                                        f"dlhc-{CONTROL}-native",
                                    ),
                                )
                                for i in DEALS
                            ],
                            pools=pools,
                            environment=environment,
                        )
                    )
                eq_h2h_seats: list[Seating] = []
                for arm in CHALLENGERS:
                    arm_ref = endpoints.get(arm)
                    if arm_ref is None:
                        continue
                    if "learner_transitions" in arm_ref.at and int(
                        arm_ref.at["learner_transitions"]
                    ) >= int(0.85 * control_total):
                        continue
                    label = f"{arm}-vs-{CONTROL}"
                    eq_h2h_seats.extend(
                        Seating(
                            name=f"eqdec-{label}-deal-{i}",
                            players=(
                                CheckpointPlayer(name=arm, checkpoint=arm_ref),
                                CheckpointPlayer(name=CONTROL, checkpoint=eq_control),
                            ),
                            config=tla_trophy_deals.held_out_deal(i, PRECISION),
                            games=1,
                            tags=(f"dlhc-eqdec-{label}", "dlhc-eqdec-h2h"),
                        )
                        for i in DEALS
                    )
                if eq_h2h_seats:
                    jobs.append(
                        _shard_eval(
                            "dlhc-eqdec-h2h",
                            eq_h2h_seats,
                            pools=pools,
                            environment=environment,
                            max_hours=2.0,
                        )
                    )

    return jobs


def report() -> Report:
    return Report(
        title="Decoupled long-horizon critic: detached MC head, privileged distillation, and aux MC trunk",
        summary=(
            "Four-arm, 3.0-active-hour Scene w256l12-p6 continuation screen "
            "warm-started from u1500-ema on a shared 2-slot Colab L4 (~$1.94 total). "
            "Asymmetric privileged critic distillation (privileged-critic-distill) "
            "beat control on self-rollout Value Lens overall (0.0276 vs 0.0282), "
            "contested midgame (0.0329 vs 0.0335, corr 0.650 vs 0.508), and "
            "contested late (0.0353 vs 0.0399, corr 0.595 vs 0.461) while preserving "
            "full held-out play (80.08% vs native-v4; 49.61% equal-decision H2H vs "
            "control). All three mc_lambda=1.0 arms developed a +6.1 to +7.6 pp "
            "over-optimism bias traced to 87.5% exact-quota cut self-bootstrapping "
            "amplifying a 1.61x winner-vs-loser decision-count skew (63.9% row-weighted "
            "terminal win rate). Piping MC gradients into the shared trunk (aux-mc-trunk) "
            "regressed 3h H2H to 43.75% [39.45, 48.05] vs control and is rejected."
        ),
        tier="experiment",
        verdict="kept",
        tags=(
            "tla",
            "scene",
            "critic",
            "credit-assignment",
            "value-lens",
            "privileged-critic",
        ),
        revisit=(
            "Retest privileged-critic-distill and detached-mc-head using completed-game, "
            "per-game-weighted (unbootstrapped) terminal MC targets to eliminate the "
            "exact-quota decision-count over-optimism bias.",
            "Test downstream search (flat_mirror / PUCT) strength once debiased "
            "privileged-critic-distill calibration is verified.",
        ),
        body=markdown_file("reports/decoupled_long_horizon_critic.md"),
        clock="training_seconds",
        baseline=CONTROL,
        score=Score(
            table="plays", value="score", unit="games", reference=0.5, range=(0, 1)
        ),
        lead=Curve(
            title=f"Held-out TLA score against {HEURISTIC} (1h-3h active time)",
            caption=(
                "Four Scene w256l12-p6 arms warm-started from u1500-ema on TLA "
                "trophy self-play for 3.0 active hours on shared Colab G4, scored "
                "on 64 held-out deals against native-v4."
            ),
            matches=tuple(Matches(tag=f"dlhc-{h}h-native") for h in EVAL_HOURS),
            opponent="heuristic",
        ),
        evals=(
            Curve(
                title="3h endpoint direct head-to-head (64 paired deals)",
                matches=Matches(tag="dlhc-endpoint-h2h"),
            ),
            Curve(
                title="Equal-decision direct head-to-head (64 paired deals)",
                matches=Matches(tag="dlhc-eqdec-h2h"),
            ),
        ),
        ml=(
            *ML,
            Series(
                title="Online fresh critic Brier",
                keys=("fresh_critic_brier/overall",),
                unit="score",
            ),
            Series(
                title="Decoupled critic MC Brier (public vs privileged)",
                keys=(
                    "decoupled_critic/aux_mc_brier",
                    "decoupled_critic/priv_mc_brier",
                ),
                unit="score",
            ),
            Series(
                title="Decoupled critic explained variance (public vs privileged)",
                keys=(
                    "decoupled_critic/aux_explained_variance",
                    "decoupled_critic/priv_explained_variance",
                ),
            ),
            Series(
                title="Privileged distillation MSE and |V_priv - V_pub|",
                keys=(
                    "decoupled_critic/distill_mse",
                    "decoupled_critic/priv_minus_pub_delta_abs",
                ),
            ),
        ),
        perf=PERF,
    )
