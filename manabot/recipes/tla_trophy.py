"""The standing TLA trophy self-play recipe and its Etude training job.

A trial derives its settings from this baseline and calls train_settings.
"""

from collections.abc import Callable, Sequence
from dataclasses import replace
from typing import Literal

from etude import Resources
from etude.jobs import TrainingJob
from etude.report import Report
from etude.spec import Input, Variable
from etude.train.tracking import track
from pydantic import Field

from manabot.env.decision_settings import DecisionSettings
from manabot.experiment.setup import machine_setup
from manabot.infra.config import validate_training_head_width
from manabot.policy.config import PolicyConfig
from manabot.recipes.builders import SelfPlayRecipe
from manabot.recipes.tla_trophy_cohort import LARGE, MEDIUM, Preset
from manabot.recipes.tla_trophy_pools import ROOT, corpus_input, deck, playable
from manabot.training.deck_schedule import DeckSchedule
from manabot.training.decks import UniformDecks
from manabot.training.learning import (
    DampedPolicyLearning,
    DecayKind,
    Kickstart,
    LearnerDecisionSchedule,
    recommended_training_precision,
)
from manabot.training.loops.self_play import CLOCKS, SelfPlay, self_play
from manabot.training.panels import self_play_report
from manabot.training.state.game_errors import GameErrorPolicy

RECIPE_VERSION = "tla-v4"
# The TLA complete-games calibration places u4000 at 160M decisions.
REFERENCE_TRANSITIONS_PER_UPDATE = 40_000
DEFAULT_SCHEDULE_TRANSITIONS = REFERENCE_TRANSITIONS_PER_UPDATE * LARGE.updates
DEFAULT_TRAINING_RESOURCES = Resources(vram_gb=10, ram_gb=9, vcpus=2)
W384L12_P6 = PolicyConfig(
    width=384,
    heads=6,
    depth=12,
    encoder="transformer",
    card_frames=False,
    program_depth=6,
    mlp_mult=4,
    backbone="rmsnorm_swiglu",
)
W256L12_P6 = replace(W384L12_P6, width=256, heads=4)


def training_resources(policy: PolicyConfig) -> Resources:
    """One run's share of a GPU."""
    # w384l12 peaks at 14.4 GiB of CUDA allocation and w256l12 at 8.5 GiB.
    if policy.width >= W384L12_P6.width:
        return DEFAULT_TRAINING_RESOURCES.model_copy(update={"vram_gb": 16})
    return DEFAULT_TRAINING_RESOURCES


class Config(SelfPlayRecipe):
    device: Literal["cpu", "mps", "cuda"] = "cuda"
    updates: int = Field(default=MEDIUM.updates, ge=1)
    checkpoint_every: int = Field(default=MEDIUM.checkpoint_every, ge=1)
    streams: int = Field(default=256, ge=2)
    workers: int = Field(default=4, ge=1)
    threads: int = Field(default=2, ge=1)
    rows: int = Field(default=512, ge=1)

    @property
    def transitions_per_stream(self) -> int:
        return 1 if self.device == "cpu" else 64

    @property
    def decisions_per_update(self) -> int:
        """Exact quota for both-seat curricula."""
        return self.streams * self.transitions_per_stream


def kickstart(
    *,
    fade_transitions: int,
    policy_weight: float = 0.2,
    value_weight: float = 0.0,
    schedule: DecayKind = "linear",
) -> Kickstart:
    """Fade teacher supervision over `fade_transitions` completed learner decisions."""
    return Kickstart(
        policy_weight=policy_weight,
        value_weight=value_weight,
        schedule=schedule,
        fade_transitions=fade_transitions,
    )


def settings(
    config: Config,
    *,
    policy: PolicyConfig = W384L12_P6,
    schedule_transitions: int = DEFAULT_SCHEDULE_TRANSITIONS,
    deck_source: UniformDecks | None = None,
    deck_schedule: DeckSchedule | None = None,
) -> SelfPlay:
    """The standing exact-quota run with a fixed learner-decision horizon."""
    validate_training_head_width(policy.width, policy.heads)
    decision_schedule = LearnerDecisionSchedule(transitions=schedule_transitions)
    if deck_source is None:
        pools = playable("train")
        deck_source = UniformDecks(
            decks=tuple(map(deck, pools)),
            entry_ids=tuple(pool.id for pool in pools),
            sampling="uniform-independent-v1",
            decklists="closed",
        )
    learning = DampedPolicyLearning(
        gradient="damped_policy",
        decision_schedule=decision_schedule,
        tau_scale=0.1,
        advantage_quantile=0.75,
        min_advantage=0.01,
        minibatch_rows=256,
        epochs=1,
        logit_z_loss=1e-4,
    )
    return SelfPlay(
        deck_source=deck_source,
        deck_schedule=deck_schedule,
        decisions=DecisionSettings(max_actions=64, action_overflow="first-legal"),
        policy=policy,
        learning=learning,
        device=config.device,
        streams=config.streams,
        threads=config.threads,
        transitions=config.transitions_per_stream,
        batch_closure="exact-quota",
        workers=config.workers,
        precision=recommended_training_precision(config.device, policy),
        collection_rows=config.rows,
        bootstrap_rows=config.rows,
        learner_rows=config.rows,
        checkpoint_every=config.checkpoint_every,
        checkpoint_weights="ema",
        run_settings=config.run_settings,
        game_errors=GameErrorPolicy(
            threshold=0.25,
            window=100,
            warmup=100,
            max_game_actions=40_000,
            recover_capacity=True,
            unreadable_threshold=0.01,
        ),
    )


def train_settings(settings: SelfPlay, config: Config) -> None:
    from manabot.backends.torch.runtime import admit_execution

    admit_execution(settings.device)
    with track(clocks=CLOCKS, config=config) as run:
        resolved = settings
        kickstart = settings.learning.kickstart
        if (
            kickstart is not None
            and (kickstart.policy_weight or kickstart.value_weight)
            and settings.teacher is None
        ):
            resolved = resolved.model_copy(update={"teacher": run.input("teacher")})
        self_play(resolved, run, updates=config.updates)


def train(config: Config) -> None:
    train_settings(settings(config), config)


def preset_config[C: Config](
    preset: Preset, config_type: type[C] = Config, **overrides: object
) -> C:
    values: dict[str, object] = {
        "updates": preset.updates,
        "checkpoint_every": preset.checkpoint_every,
        **overrides,
    }
    return config_type.model_validate(values)


def smoke_config[C: Config](config_type: type[C] = Config, **overrides: object) -> C:
    values: dict[str, object] = {
        "device": "cpu",
        "updates": 1,
        "checkpoint_every": 1,
        "streams": 2,
        "workers": 1,
        "threads": 1,
        "rows": 64,
        **overrides,
    }
    return config_type.model_validate(values)


def training_job[C: Config](
    name: str,
    *,
    preset: Preset,
    train: Callable[[C], None],
    config: C,
    smoke: C,
    revision: str | None = None,
    seeds: tuple[int, ...] | None = None,
    inputs: Sequence[Input] = (),
    resources: Resources | None = training_resources(W384L12_P6),
) -> TrainingJob[C]:
    """Declare a training job with its preset's checkpoint grid, caps and machine share."""
    if (config.updates, config.checkpoint_every) != (
        preset.updates,
        preset.checkpoint_every,
    ):
        raise ValueError(
            f"{preset.name} requires updates={preset.updates}, "
            f"checkpoint_every={preset.checkpoint_every}"
        )
    return TrainingJob(
        name=name,
        train=train,
        config=config,
        smoke=smoke,
        environment=tuple(
            Variable(name=variable, value=str(config.threads))
            for variable in ("OMP_NUM_THREADS", "MKL_NUM_THREADS")
        ),
        seeds=preset.seeds if seeds is None else seeds,
        repo=str(ROOT),
        revision=revision,
        setup=machine_setup(" --extra artifacts"),
        inputs=(corpus_input(), *inputs),
        extras=("artifacts",),
        resources=resources,
        max_hours=preset.max_hours,
        max_usd=preset.max_usd,
        max_attempts=preset.max_attempts,
    )


def report() -> Report:
    return self_play_report()
