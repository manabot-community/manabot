"""Standing TLA recipe, decision horizon and job limits."""

from decimal import Decimal
import warnings

from etude import Resources
import pytest

from experiments import tla_trial_template
from manabot.env.decision_settings import DecisionSettings
from manabot.pools import Pool, PoolSplit
from manabot.recipes import tla_trophy
from manabot.recipes.tla_trophy_cohort import (
    LARGE,
    MEDIUM,
    MEDIUM_COLAB_G4,
    SMALL,
    Preset,
)
from manabot.training.learning import LearnerDecisionSchedule


def fixture_pools(split: PoolSplit) -> tuple[Pool, ...]:
    return (
        Pool(
            id="plains",
            cards={"Avatar Enthusiasts": 2},
            human_build={"Plains": 39, "Avatar Enthusiasts": 1},
            split=split,
        ),
        Pool(
            id="islands",
            cards={"Watery Grasp": 1},
            human_build={"Island": 39, "Watery Grasp": 1},
            split=split,
        ),
    )


def test_standing_settings_use_w384l12(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setattr(tla_trophy, "playable", fixture_pools)

    assert tla_trophy.RECIPE_VERSION == "tla-v4"
    default = tla_trophy.Config()
    assert default == tla_trophy.preset_config(MEDIUM)
    with warnings.catch_warnings():
        warnings.simplefilter("error", DeprecationWarning)
        medium = tla_trophy.settings(default)
        cpu_smoke = tla_trophy.settings(tla_trophy.smoke_config())
        smaller = tla_trophy.settings(default, policy=tla_trophy.W256L12_P6)
        large = tla_trophy.settings(tla_trophy.preset_config(LARGE))
        candidate = tla_trial_template.settings(tla_trial_template.Config())
    assert medium.policy == tla_trophy.W384L12_P6
    assert medium.decisions == DecisionSettings(
        max_actions=64, action_overflow="first-legal"
    )
    assert medium.checkpoint_weights == "ema"
    assert medium.batch_closure == "exact-quota"
    assert medium.run_settings.combat_probe_every == 5
    assert (medium.learning.ema, medium.learning.ema_warmup) == (0.99, True)
    assert medium.precision == "bf16"
    assert cpu_smoke.precision == "float32"
    assert medium.learning.minibatch_rows == 256
    assert medium.learning.epochs == 1
    assert medium.learning.decision_schedule == LearnerDecisionSchedule(
        transitions=160_000_000, reference_steps=10_000
    )
    assert large.learning == smaller.learning == cpu_smoke.learning == medium.learning
    batch = large.streams * large.transitions
    assert (
        LARGE.updates * batch / tla_trophy.DEFAULT_SCHEDULE_TRANSITIONS
        == pytest.approx(0.4096)
    )
    assert large.learning.rates(
        LARGE.updates, learner_transitions=(LARGE.updates - 1) * batch
    ) == pytest.approx((5.31e-5, 0.00825), rel=0.001)
    assert medium.learning.logit_z_loss == 1e-4
    assert smaller.policy == tla_trophy.W256L12_P6
    assert tla_trophy.training_resources(medium.policy).vram_gb == 16
    assert tla_trophy.training_resources(smaller.policy).vram_gb == 10
    assert candidate.policy == medium.policy
    assert candidate.learning == medium.learning.model_copy(update={"epochs": 2})


def test_decision_horizon_override(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setattr(tla_trophy, "playable", fixture_pools)
    config = tla_trophy.Config(streams=64)
    with warnings.catch_warnings():
        warnings.simplefilter("error", DeprecationWarning)
        custom = tla_trophy.settings(config, schedule_transitions=1_000_000)
    assert custom.learning.decision_schedule == LearnerDecisionSchedule(
        transitions=1_000_000
    )
    with pytest.raises(ValueError, match="transitions"):
        tla_trophy.settings(config, schedule_transitions=0)


def test_kickstart_fades_by_learner_decisions() -> None:
    with warnings.catch_warnings():
        warnings.simplefilter("error", DeprecationWarning)
        schedule = tla_trophy.kickstart(fade_transitions=8_000_000)
    assert schedule.policy_weight == 0.2
    assert schedule.value_weight == 0.0
    assert schedule.schedule == "linear"
    assert schedule.scale(learner_transitions=4_000_000) == 0.5


@pytest.mark.parametrize("preset", [SMALL, MEDIUM, LARGE], ids=lambda p: p.name)
def test_training_job_uses_its_preset_grid_and_caps(preset: Preset) -> None:
    job = tla_trophy.training_job(
        "example",
        preset=preset,
        train=tla_trophy.train,
        config=tla_trophy.preset_config(preset),
        smoke=tla_trophy.smoke_config(),
    )
    assert job.config.updates == preset.updates
    assert job.config.checkpoint_every == preset.checkpoint_every
    assert job.seeds == preset.seeds
    assert job.max_hours == preset.max_hours
    assert job.max_usd == preset.max_usd
    assert job.max_attempts == preset.max_attempts


def test_standing_trial_horizons_and_caps() -> None:
    assert MEDIUM == Preset("medium", 800, 100, (40901, 40902), 44, Decimal("6.00"), 8)
    assert LARGE == Preset("large", 4000, 200, (40902,), 140, Decimal("18.00"), 16)
    (job,) = tla_trial_template.training_jobs()
    assert (job.config.updates, job.config.checkpoint_every) == (800, 100)


def test_colab_g4_trial_uses_full_lease_allowance(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    (standing,) = tla_trial_template.training_jobs()
    monkeypatch.setattr(tla_trial_template, "PRESET", MEDIUM_COLAB_G4)
    (colab,) = tla_trial_template.training_jobs()

    assert colab.plain() == standing.plain().model_copy(update={"max_hours": 11.9})


@pytest.mark.parametrize("resources", [Resources(vram_gb=16, ram_gb=12, vcpus=4), None])
def test_training_job_resources_do_not_change_run_config(
    resources: Resources | None,
) -> None:
    (standing,) = tla_trial_template.training_jobs()
    default = tla_trophy.training_resources(tla_trophy.W384L12_P6)
    plain = standing.plain()
    assert plain.resources == default == Resources(vram_gb=16, ram_gb=9, vcpus=2)
    assert default.vcpus == tla_trophy.Config().threads
    assert {item.name: item.value for item in standing.environment} == {
        "OMP_NUM_THREADS": str(default.vcpus),
        "MKL_NUM_THREADS": str(default.vcpus),
    }

    override = tla_trophy.training_job(
        standing.name,
        preset=MEDIUM,
        train=standing.train,
        config=standing.config,
        smoke=tla_trophy.smoke_config(tla_trial_template.Config),
        resources=resources,
    )
    assert override.plain() == plain.model_copy(update={"resources": resources})


@pytest.mark.parametrize("override", [{"updates": 400}, {"checkpoint_every": 50}])
def test_job_rejects_configs_off_the_preset(override: dict[str, int]) -> None:
    with pytest.raises(
        ValueError, match="medium requires updates=800, checkpoint_every=100"
    ):
        tla_trophy.training_job(
            "example",
            preset=MEDIUM,
            train=tla_trophy.train,
            config=tla_trophy.preset_config(MEDIUM, **override),
            smoke=tla_trophy.smoke_config(),
        )
