"""Scene V(s) calibration screen: filter_scope=actor, 3-bin WDL, and 21-bin HL-Gauss.

Compares five matched-budget Scene (`W256L12_P6`, RMSNorm + SwiGLU, rotary
Transformer program encoder, `card_frames=False`, exact-quota `transitions=64`,
`160M`-decision `tla-v4` schedule, `ema=0.99` with warmup, EMA checkpoints)
arms over closed-deck TLA trophy self-play, packed onto one shared Colab G4
(`--rent colab-g4-s8`, zero RunPod, `3.0` active hours / arm, `<= $15` cap):

1. `control` — standing Scene (`filter_scope="actor_critic"`, scalar MSE).
2. `critic-all-rows` — `filter_scope="actor"`, scalar MSE (100% critic rows).
3. `critic-wdl` — `filter_scope="actor"` + 3-bin WDL (`categorical_value_loss`).
4. `critic-hl-gauss-filtered` — `filter_scope="actor_critic"` + 21-bin HL-Gauss.
5. `critic-hl-gauss` — `filter_scope="actor"` + 21-bin HL-Gauss.

Local `$0` scoring on M4 Max MLX (`ETUDE_EVAL_WORKERS=1 MANABOT_EVAL_DEVICE=mlx`):
- Held-out TLA play vs `native-v4` (`64` deals at `1h`, `2h`, `3h` + equal-decision).
- Direct paired H2H (`64` deals) at `3h` active time and equal learner decisions.
- Real-Game Value Lens (`scripts/run_value_lens.py`, `128` held-out TLA roots,
  `pilot=16`, `half=16`, `seed=78801`, parent + candidate self-rollouts) measuring
  split-half `gap_mse`, RMSE, correlation, Brier, and 10-bin ECE across phases.

    uv run etude check experiments/scene_value_calibration.py
    doppler run -p manabot -c prd -- uv run etude launch \
        experiments/scene_value_calibration.py --revision COMMIT --rent colab-g4-s8 --quote
    ETUDE_EVAL_WORKERS=1 MANABOT_EVAL_DEVICE=mlx doppler run -p loopflow -c prd -- \
        uv run etude eval experiments/scene_value_calibration.py --source r2://manabot/jobs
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
from manabot.policy.value_head import (
    SCALAR_VALUE_HEAD,
    WDL_VALUE_HEAD,
    ValueHeadConfig,
    hl_gauss_value_head,
)
from manabot.recipes import tla_trophy
from manabot.recipes.builders import gray_ogre_self_play
from manabot.sim.heuristic import HEURISTIC_VERSION
from manabot.training.learning import DampedPolicyLearning, LearnerDecisionSchedule
from manabot.training.loops.self_play import CLOCKS, SelfPlay, self_play
from manabot.training.panels import ML, PERF
from manabot.training.state.game_errors import GameErrorPolicy

Arm = Literal[
    "control",
    "critic-all-rows",
    "critic-wdl",
    "critic-hl-gauss-filtered",
    "critic-hl-gauss",
]
ARMS: tuple[Arm, ...] = get_args(Arm)
CONTROL: Arm = "control"
ACTOR_ONLY_ARMS: tuple[Arm, ...] = (
    "critic-all-rows",
    "critic-wdl",
    "critic-hl-gauss",
)
SEED = 84201

MODEL = tla_trophy.W256L12_P6
validate_training_head_width(MODEL.width, MODEL.heads)

HALF_HOUR = 1800
HOUR = 3600
ACTIVE_HOURS = 3
ACTIVE_SECONDS = ACTIVE_HOURS * HOUR
CHECKPOINT_SECONDS = float(HALF_HOUR)
EVAL_HOURS: tuple[int, ...] = (1, 2, ACTIVE_HOURS)

# Colab G4 only (zero RunPod). All 5 w256l12-p6 arms share one colab-g4-s8
# (10 GiB VRAM / 9 GiB RAM / 2 vCPUs each = 50 GiB VRAM / 45 GiB RAM / 10 vCPUs).
# Keep max_hours=11.9 by default so no job truncates a shared G4 lease; override
# via training_jobs(..., max_hours=...) if a live G4 has a shorter remaining window.
COLAB_LEASE_HOURS = 11.9
TRAIN_RESOURCES: Resources = tla_trophy.training_resources(MODEL)
MAX_USD_PER_ARM = Decimal("2.75")  # 5 x $2.75 = $13.75 <= $15.00 cap
COLAB_MAX_ATTEMPTS = 8

HEURISTIC = HEURISTIC_VERSION  # "native-v4"
PRECISION = "bf16"
DEALS = range(64)
EVAL_SHARD_USD = Decimal("0.20")
EVAL_EXTRAS = ("artifacts", "evaluation", "mlx")
EVAL_SETUP = machine_setup(" --extra artifacts --extra evaluation --extra mlx")

# Direct H2H pairs at the 3h active-time endpoint: every challenger vs control,
# plus direct contrasts among the 100%-critic-row arms and HL-Gauss filter scope.
ENDPOINT_H2H_PAIRS: tuple[tuple[Arm, Arm], ...] = (
    ("critic-all-rows", "control"),
    ("critic-wdl", "control"),
    ("critic-hl-gauss-filtered", "control"),
    ("critic-hl-gauss", "control"),
    ("critic-wdl", "critic-all-rows"),
    ("critic-hl-gauss", "critic-all-rows"),
    ("critic-hl-gauss", "critic-wdl"),
    ("critic-hl-gauss", "critic-hl-gauss-filtered"),
)


def arm_spec(arm: Arm) -> tuple[Literal["actor_critic", "actor"], ValueHeadConfig]:
    match arm:
        case "control":
            return "actor_critic", SCALAR_VALUE_HEAD
        case "critic-all-rows":
            return "actor", SCALAR_VALUE_HEAD
        case "critic-wdl":
            return "actor", WDL_VALUE_HEAD
        case "critic-hl-gauss-filtered":
            return "actor_critic", hl_gauss_value_head()
        case "critic-hl-gauss":
            return "actor", hl_gauss_value_head()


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
    workers: int = Field(default=4, ge=1)
    threads: int = Field(default=2, ge=1)


def settings(config: Config) -> SelfPlay:
    filter_scope, value_head = arm_spec(config.arm)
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
                "value_head": value_head,
                "match": base.match.model_copy(update={"decklists": "closed"}),
                "learning": DampedPolicyLearning(
                    gradient="damped_policy",
                    decision_schedule=LearnerDecisionSchedule(transitions=1024),
                    tau_scale=0.1,
                    advantage_quantile=0.75,
                    min_advantage=0.01,
                    minibatch_rows=4,
                    epochs=1,
                    filter_scope=filter_scope,
                    ema=0.99,
                    ema_warmup=True,
                ),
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
    assert isinstance(base.learning, DampedPolicyLearning)
    return base.model_copy(
        update={
            "value_head": value_head,
            "learning": base.learning.model_copy(update={"filter_scope": filter_scope}),
            "checkpoint_every": config.checkpoint_every,
            "checkpoint_every_seconds": config.checkpoint_every_seconds,
            "checkpoint_weights": "ema",
            "checkpoint_learner": False,
        }
    )


def train(config: Config) -> None:
    admit_execution(config.device)
    with track(clocks=CLOCKS, config=config, strict=True) as run:
        self_play(
            settings(config),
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
    max_hours: float = COLAB_LEASE_HOURS,
) -> list[TrainingJob[Config]]:
    """Declare the 5 matched-budget Scene value-head arms on shared Colab G4."""
    from experiments.scene_value_calibration import Config, train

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
                inputs=() if fixture else (tla_trophy.corpus_input(),),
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
        environment=(Variable(name="SVC_EVAL_SHARD", value=name),),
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
                    tags=(f"svc-{hour}h-native", f"svc-{arm}-native"),
                )
                for i in DEALS
            )
        if seats:
            jobs.append(
                _shard_eval(
                    f"svc-{hour}h-native",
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
                tags=(f"svc-endpoint-{label}", "svc-endpoint-h2h"),
            )
            for i in DEALS
        )
    if endpoint_seats:
        jobs.append(
            _shard_eval(
                "svc-endpoint-h2h",
                endpoint_seats,
                pools=pools,
                environment=environment,
                max_hours=4.0,
            )
        )

    # 3. Equal-decision comparison when 100%-critic-row arms process fewer decisions in 3h.
    actor_finals = [
        int(endpoints[arm].at["learner_transitions"])
        for arm in ACTOR_ONLY_ARMS
        if endpoints.get(arm) is not None and "learner_transitions" in endpoints[arm].at
    ]
    control_end = endpoints.get(CONTROL)
    if (
        actor_finals
        and control_end is not None
        and "learner_transitions" in control_end.at
    ):
        target_transitions = min(actor_finals)
        control_total = int(control_end.at["learner_transitions"])
        if target_transitions < int(0.85 * control_total):
            eq_control = checkpoint_nearest_transitions(
                lines[CONTROL], target_transitions
            )
            eq_hl_filtered = (
                checkpoint_nearest_transitions(
                    lines["critic-hl-gauss-filtered"], target_transitions
                )
                if "critic-hl-gauss-filtered" in lines
                else None
            )
            eq_native_seats: list[Seating] = []
            for arm, ref in (
                (CONTROL, eq_control),
                ("critic-hl-gauss-filtered", eq_hl_filtered),
            ):
                if ref is not None and ref.name not in scheduled_native[arm]:
                    eq_native_seats.extend(
                        Seating(
                            name=f"{arm}-eqdec-native-deal-{i}",
                            players=(
                                CheckpointPlayer(name=arm, checkpoint=ref),
                                heuristic,
                            ),
                            config=tla_trophy_deals.held_out_deal(i, PRECISION),
                            games=1,
                            tags=("svc-eqdec-native", f"svc-{arm}-native"),
                        )
                        for i in DEALS
                    )
            if eq_native_seats:
                jobs.append(
                    _shard_eval(
                        "svc-eqdec-native",
                        eq_native_seats,
                        pools=pools,
                        environment=environment,
                    )
                )

            eq_h2h_seats: list[Seating] = []
            if eq_control is not None:
                for arm in ACTOR_ONLY_ARMS:
                    arm_ref = endpoints.get(arm)
                    if arm_ref is None:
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
                            tags=(f"svc-eqdec-{label}", "svc-eqdec-h2h"),
                        )
                        for i in DEALS
                    )
            hl_all = endpoints.get("critic-hl-gauss")
            if eq_hl_filtered is not None and hl_all is not None:
                label = "critic-hl-gauss-vs-critic-hl-gauss-filtered"
                eq_h2h_seats.extend(
                    Seating(
                        name=f"eqdec-{label}-deal-{i}",
                        players=(
                            CheckpointPlayer(name="critic-hl-gauss", checkpoint=hl_all),
                            CheckpointPlayer(
                                name="critic-hl-gauss-filtered",
                                checkpoint=eq_hl_filtered,
                            ),
                        ),
                        config=tla_trophy_deals.held_out_deal(i, PRECISION),
                        games=1,
                        tags=(f"svc-eqdec-{label}", "svc-eqdec-h2h"),
                    )
                    for i in DEALS
                )
            if eq_h2h_seats:
                jobs.append(
                    _shard_eval(
                        "svc-eqdec-h2h",
                        eq_h2h_seats,
                        pools=pools,
                        environment=environment,
                        max_hours=3.0,
                    )
                )

    return jobs


def report() -> Report:
    return Report(
        title="Scene V(s) calibration screen: filter_scope=actor, WDL (3-bin), and HL-Gauss",
        verdict="rejected",
        summary=(
            "Keep standing Scene defaults (filter_scope=actor_critic, linear scalar MSE). "
            "At 3.0 active hours on shared Colab G4 (~$3.62 total, $0 M4 Max MLX scoring), "
            "control led held-out TLA play vs native-v4 (65.62% [60.55, 70.70]), beat all "
            "four challengers in direct paired H2H (56.6%-57.8% across 64 deals/pairing), "
            "and achieved the lowest Real-Game Value Lens gap_mse (0.0295 overall, 0.0197 "
            "contested). Unscaled 21-bin HL-Gauss CE inflated pre-clip gradient norms "
            "6.3x-8.3x inside Scene's shared 0.267 clip, starving actor steps (-6.64 pp "
            "at 1.0x speed), while filter_scope=actor quadrupled AdamW steps/update "
            "(64 vs 16), halving 3h experience (11.4-11.7M vs 25.8M transitions) despite "
            "+2.3 to +3.1 pp equal-decision H2H and 4.0 pp overall ECE for critic-wdl."
        ),
        tier="experiment",
        tags=(
            "tla",
            "scene",
            "critic",
            "value-head",
            "calibration",
            "credit-assignment",
        ),
        revisit=(
            "test 3-bin WDL under filter_scope=actor_critic (1.0x control speed; WDL kept pre-clip gnorm below control and hit 4.0 pp self-rollout ECE)",
            "re-test 21-bin HL-Gauss only with critic loss down-weighting (value_coef ~ 0.1-0.2) or separate critic gradient clipping so pre-clip gnorm stays near control (~1.0), and match optimizer steps/update if revisiting filter_scope=actor",
        ),
        body=markdown_file("reports/scene_value_calibration.md"),
        clock="training_seconds",
        baseline=CONTROL,
        score=Score(
            table="plays", value="score", unit="games", reference=0.5, range=(0, 1)
        ),
        lead=Curve(
            title=f"Held-out TLA score against {HEURISTIC} (1h-3h active time)",
            caption=(
                "Five Scene w256l12-p6 arms trained from scratch on TLA trophy "
                "self-play for 3.0 active hours on shared Colab G4, scored on "
                "64 held-out deals against native-v4."
            ),
            matches=tuple(Matches(tag=f"svc-{h}h-native") for h in EVAL_HOURS),
            opponent="heuristic",
        ),
        evals=(
            Curve(
                title="3h endpoint direct head-to-head (64 paired deals)",
                matches=Matches(tag="svc-endpoint-h2h"),
            ),
            Curve(
                title="Equal-decision direct head-to-head (64 paired deals)",
                matches=Matches(tag="svc-eqdec-h2h"),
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
                title="Critic explained variance and prediction scale",
                keys=(
                    "value_scale/explained_variance",
                    "value_scale/prediction_std",
                    "value_scale/target_std",
                ),
            ),
        ),
        perf=PERF,
    )
