"""The Warmup-Stable-Decay learning rate on the damped policy rule."""

from pathlib import Path

from etude.train.read import read
from pydantic import ValidationError
import pytest

from manabot.training.learning import (
    DampedPolicyLearning,
    LearnerDecisionSchedule,
    WsdSchedule,
)
from manabot.training.loops.self_play import resume_learning
from tests.fixtures.scheduled_self_play import self_play_settings
from tests.fixtures.self_play import train


def damped(**changes: object) -> DampedPolicyLearning:
    return DampedPolicyLearning(gradient="damped_policy", **changes)


def wsd(**changes: object) -> WsdSchedule:
    values = {"peak_lr": 1e-3, "final_lr": 1e-4} | changes
    return WsdSchedule.model_validate(values)


@pytest.mark.filterwarnings("error::DeprecationWarning")
@pytest.mark.parametrize("kind,quarter", [("linear", 7.75e-4), ("cosine", 8.68198e-4)])
def test_rates_follow_completed_decisions(kind: str, quarter: float) -> None:
    decay = wsd(decay_start_transitions=60, decay_transitions=40, decay_kind=kind)
    cold = damped(decision_schedule=LearnerDecisionSchedule(transitions=100))
    learning = damped(
        decision_schedule=cold.decision_schedule,
        warmup_transitions=20,
        wsd_schedule=decay,
    )
    for completed, expected in (
        (0, 0),
        (5, 2.5e-4),
        (20, 1e-3),
        (60, 1e-3),
        (70, quarter),
        (80, 5.5e-4),
        (100, 1e-4),
        (130, 1e-4),
    ):
        lr, tau = learning.rates(2, learner_transitions=completed)
        assert lr == pytest.approx(expected)
        assert tau == cold.rates(2, learner_transitions=completed)[1]
        assert learning.rates(99, learner_transitions=completed) == (lr, tau)
    assert wsd().at(learner_transitions=0) == 1e-3


@pytest.mark.parametrize("completed", [None, -1])
def test_each_decision_phase_requires_a_clock(completed: int | None) -> None:
    decay = wsd(decay_start_transitions=0, decay_transitions=1)
    for learning in (damped(warmup_transitions=1), damped(wsd_schedule=decay)):
        with pytest.raises(ValueError, match="nonnegative learner_transitions"):
            learning.rates(1, learner_transitions=completed)


@pytest.mark.parametrize(
    "build",
    [
        lambda: wsd(final_lr=2e-3),
        lambda: wsd(decay_start_update=5),
        lambda: wsd(decay_updates=5),
        lambda: wsd(decay_start_transitions=0),
        lambda: wsd(decay_transitions=5),
        lambda: wsd(decay_start_transitions=-1, decay_transitions=5),
        lambda: wsd(decay_start_transitions=0, decay_transitions=0),
        lambda: damped(
            warmup_transitions=3,
            wsd_schedule=wsd(decay_start_transitions=2, decay_transitions=5),
        ),
    ],
)
def test_inconsistent_schedules_are_refused(build) -> None:
    with pytest.raises(ValidationError):
        build()


def test_resume_keeps_the_schedule_it_started_with() -> None:
    saved, moved = (
        damped(
            wsd_schedule=wsd(decay_start_transitions=start, decay_transitions=2)
        ).model_dump(mode="json")
        for start in (5, 6)
    )
    with pytest.raises(ValueError, match="differ"):
        resume_learning(saved, moved)


def test_a_self_play_run_logs_the_schedule(tmp_path: Path) -> None:
    settings = self_play_settings()
    batch = settings.streams * settings.transitions
    schedule = wsd(
        decay_start_transitions=batch, decay_transitions=2 * batch, decay_kind="linear"
    )
    learning = settings.learning.model_copy(
        update={"warmup_transitions": batch, "wsd_schedule": schedule}
    )
    settings = settings.model_copy(update={"learning": learning})
    train(tmp_path, settings, updates=2)
    train(tmp_path, settings, updates=4, resume=True)
    recorded = read(tmp_path / "track", "test", "portable")
    assert list(recorded.points("learning_rate", "updates").y) == pytest.approx(
        [0, 1e-3, 5.5e-4, 1e-4]
    )


def test_rates_follow_decisions_independently_of_update_count() -> None:
    learning = DampedPolicyLearning(
        gradient="damped_policy",
        decision_schedule=LearnerDecisionSchedule(transitions=1000),
    )
    assert learning.rates(1, learner_transitions=0) == (1e-4, 0.05)
    assert learning.rates(2, learner_transitions=500) == learning.rates(
        99, learner_transitions=500
    )
    assert learning.rates(20, learner_transitions=1000) == learning.rates(
        21, learner_transitions=1200
    )
    with pytest.raises(ValueError, match="completed transitions"):
        learning.rates(1)
    with pytest.raises(ValueError, match="nonnegative"):
        learning.rates(1, learner_transitions=-1)


@pytest.mark.parametrize("ceiling", [1, 5])
def test_decision_target_stops_the_run_or_reports_a_shortfall(
    tmp_path: Path, ceiling: int
) -> None:
    base = self_play_settings()
    schedule = LearnerDecisionSchedule(transitions=12)
    settings = base.model_copy(
        update={
            "learning": base.learning.model_copy(
                update={"decision_schedule": schedule}
            ),
            "learner_transitions": 12,
        }
    )
    if ceiling == 1:
        with pytest.raises(RuntimeError, match="before learner-decision target"):
            train(tmp_path, settings, updates=ceiling)
    else:
        saved = train(tmp_path, settings, updates=ceiling)
        assert saved.name == "00000002-ema.safetensors"
