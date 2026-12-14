"""Warm forks inherit Adam while the learning schedule starts at update one."""

from functools import partial
import json
from pathlib import Path

from etude.train.state import read_state
import numpy as np
from pydantic import ValidationError
import pytest

from manabot.backends.torch import runtime as torch_runtime
from manabot.backends.torch.checkpoint import load_policy, restore_scene_policy
from manabot.backends.torch.learner import Learner
from manabot.backends.torch.state import adam_state, policy_arrays
from manabot.policy.checkpoint import (
    read_safetensors,
)
from manabot.recipes.builders import gray_ogre_self_play
from manabot.training.learning import (
    DampedPolicyLearning,
    LearnerDecisionSchedule,
)
from manabot.training.loops import self_play as loop
from manabot.training.loops.self_play import CLOCKS, Counts, SelfPlay, self_play
from manabot.training.updates.damped_policy import update_damped_iteration
from tests.fixtures.self_play import captured_rollout, same_arrays
from tests.fixtures.training_records import recording


def fork_settings(*, ema: float | None = 0.999) -> SelfPlay:
    return gray_ogre_self_play(horizon=4).model_copy(
        update={
            "learning": DampedPolicyLearning(
                gradient="damped_policy", min_advantage=0, ema=ema
            ),
            "batch_closure": "exact-quota",
            "transitions": 4,
            "checkpoint_every": 2,
        }
    )


@pytest.mark.parametrize("clock", ["update", "decisions"])
def test_warmup_scales_the_clamped_rate_by_completed_decisions(clock: str) -> None:
    cold = DampedPolicyLearning(
        gradient="damped_policy",
        decision_schedule=(
            LearnerDecisionSchedule(transitions=400) if clock == "decisions" else None
        ),
    )
    warm = cold.model_copy(update={"warmup_transitions": 300})
    assert cold.model_dump(mode="json")["warmup_transitions"] == 0
    for update, scale in enumerate((0.0, 1 / 3, 2 / 3, 1.0, 1.0), start=1):
        completed = (update - 1) * 100
        if cold.decision_schedule is not None:
            position = cold.decision_schedule.at(completed)
        else:
            position = update
        rate = cold.learning_rate_scale / position**cold.learning_rate_power
        rate = min(cold.learning_rate_max, max(cold.learning_rate_min, rate))
        tau = cold.tau_scale / position**cold.tau_power
        assert cold.rates(update, learner_transitions=completed) == (rate, tau)
        assert warm.rates(update, learner_transitions=completed) == (rate * scale, tau)


@pytest.mark.parametrize("invalid", [-1, 1.5, "3", True])
def test_warmup_requires_a_nonnegative_integer(invalid: object) -> None:
    field = "warmup_transitions"
    with pytest.raises(ValidationError, match=field):
        DampedPolicyLearning.model_validate(
            {"gradient": "damped_policy", field: invalid}
        )


def test_zero_rate_update_fills_adam_without_moving_weights() -> None:
    with torch_runtime.scoped(1, "float32", "cpu"):
        weights, batch = captured_rollout()
        learner = Learner(
            restore_scene_policy(weights), "cpu", minibatch_rows=batch.actions.size
        )
        agent = learner.agent
        initial = {key: value.copy() for key, value in policy_arrays(agent).items()}
        learning = DampedPolicyLearning(
            gradient="damped_policy",
            warmup_transitions=batch.actions.size,
            min_advantage=0,
        )

        first = update_damped_iteration(
            learner, batch, learning, 1, learner_transitions=0
        )
        assert first["learning_rate"] == 0
        assert first["numerical"]["optimizer_steps"] == 1
        same_arrays(policy_arrays(agent), initial)
        adam = adam_state(learner, step=1)
        assert max(adam.param_steps.values()) == 1
        assert any(np.any(moment) for moment in adam.exp_avg.values())
        assert any(np.any(moment) for moment in adam.exp_avg_sq.values())

        second = update_damped_iteration(
            learner, batch, learning, 2, learner_transitions=batch.actions.size
        )
        assert second["learning_rate"] == learning.learning_rate_max
        assert second["numerical"]["optimizer_steps"] == 1
        assert any(
            not np.array_equal(value, initial[key])
            for key, value in policy_arrays(agent).items()
        )


def test_resume_with_default_learner_milestones_after_opt_out(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    settings = fork_settings()
    out = tmp_path / "out"
    monkeypatch.setenv("ETUDE_OUT", str(out))
    record = partial(
        recording,
        experiment="test",
        run="milestones",
        clocks=CLOCKS,
        directory=tmp_path / "track",
    )
    with record() as run:
        disabled = settings.model_copy(update={"checkpoint_learner": False})
        policy = self_play(disabled, run, updates=2)
    assert policy.is_file()
    policies = out / "policies"
    assert not list(policies.glob("*-learner.safetensors"))
    selected = read_state(out / "state")
    assert selected is not None and selected.record.at["updates"] == 2
    saved, _ = read_safetensors(selected.path / "learner.safetensors")

    records = out / "runs/test/milestones/_training"
    config_path = records / "config.json"
    original_config = config_path.read_bytes()
    first = json.loads(original_config)
    assert first["settings"]["checkpoint_learner"] is False
    with record(resume=True) as run:
        self_play(settings, run, updates=3)

    backfilled = policies / "00000002-learner.safetensors"
    assert sorted(policies.glob("*-learner.safetensors")) == [
        backfilled,
        policies / "00000003-learner.safetensors",
    ]
    resumed = json.loads((records / "attempts/2.json").read_bytes())
    assert resumed["settings"]["checkpoint_learner"] is True
    assert resumed["learner_digest"] == first["learner_digest"]
    assert config_path.read_bytes() == original_config

    expected, header = read_safetensors(backfilled)
    _, raw_header = read_safetensors(policies / "00000002-raw.safetensors")
    assert json.loads(header["policy"]) == raw_header
    same_arrays({key: expected[key] for key in saved}, saved)
    assert int(expected["adam/step"]) > 0

    arm_out = tmp_path / "arm"
    monkeypatch.setenv("ETUDE_OUT", str(arm_out))
    with record(run="arm") as run:
        arm = settings.model_copy(update={"pretrained": backfilled})
        self_play(arm, run, updates=1)
    initial, initial_header = read_safetensors(
        arm_out / "policies/00000000-learner.safetensors"
    )
    same_arrays(initial, expected)
    assert initial_header["param_steps"] == header["param_steps"]


def test_fresh_iteration_forks_without_an_ema(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    parent = fork_settings(ema=None)
    result = loop.fresh_iteration(parent, seed=42, out=tmp_path / "parent")
    source = result.checkpoint.with_name("00000001-learner.safetensors")
    expected, _ = read_safetensors(source)
    raw = {
        key.removeprefix("raw/"): value
        for key, value in expected.items()
        if key.startswith("raw/")
    }
    arm = parent.model_copy(
        update={
            "pretrained": source,
            "checkpoint_learner": False,
            "learning": parent.learning.model_copy(
                update={"ema": 0.5, "warmup_transitions": 1}
            ),
        }
    )
    fork = loop.fresh_iteration(arm, seed=92, out=tmp_path / "arm")
    assert fork.checkpoint.is_file()
    assert not list(fork.checkpoint.parent.glob("*-learner.safetensors"))
    assert fork.counts.ema_update_offset is None
    assert fork.counts.optimizer_updates > int(expected["adam/step"])
    same_arrays(policy_arrays(fork.raw), raw)
    assert fork.ema is not None
    same_arrays(policy_arrays(fork.ema), raw)
    published, _ = load_policy(result.checkpoint)
    cold, _ = loop.create(
        arm.model_copy(update={"pretrained": result.checkpoint}),
        seed=92,
    )
    same_arrays(policy_arrays(published), policy_arrays(cold.agent))


def set_header(path: Path, **changes: str | None) -> None:
    """Rewrite safetensors metadata in place; None removes a key."""
    raw = path.read_bytes()
    size = int.from_bytes(raw[:8], "little")
    header = json.loads(raw[8 : 8 + size])
    for key, value in changes.items():
        if value is None:
            header["__metadata__"].pop(key, None)
        else:
            header["__metadata__"][key] = value
    encoded = json.dumps(header, separators=(",", ":")).encode()
    path.write_bytes(len(encoded).to_bytes(8, "little") + encoded + raw[8 + size :])


def test_warm_fork_carries_the_ema_clock(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    parent = fork_settings(ema=0.99)
    decays: list[float] = []
    update_ema = loop.update_ema

    def recording(ema, agent, decay: float) -> None:
        decays.append(decay)
        update_ema(ema, agent, decay)

    monkeypatch.setattr(loop, "update_ema", recording)
    result = loop.fresh_iteration(parent, seed=42, out=tmp_path / "parent")
    assert decays == [pytest.approx(0.1)]
    source = result.checkpoint.with_name("00000001-learner.safetensors")
    _, header = read_safetensors(source)
    assert header["update"] == header["ema_updates"] == "1"

    def fork(name: str, **changes: str | None):
        staged = tmp_path / f"{name}-start.safetensors"
        staged.write_bytes(source.read_bytes())
        set_header(staged, **changes)
        arm = parent.model_copy(update={"pretrained": staged})
        decays.clear()
        return loop.fresh_iteration(arm, seed=92, out=tmp_path / name)

    # (a) A mature parent blends at the capped rate on the fork's first update.
    mature = fork("mature", ema_updates="1000")
    assert mature.counts.ema_update_offset == 1000
    assert mature.counts.updates == 1 and mature.counts.ema_updates() == 1001
    assert decays == [0.99]
    resumed = Counts.model_validate_json(mature.counts.model_dump_json())
    assert resumed.ema_update_offset == 1000
    # (b) An early parent continues the warmup instead of restarting it.
    early = fork("early", ema_updates="2")
    assert early.counts.ema_update_offset == 2
    assert decays == [pytest.approx(3 / 12)]
    # (c) A chained fork writes the cumulative clock.
    _, chained = read_safetensors(
        tmp_path / "mature/policies/00000001-learner.safetensors"
    )
    assert chained["ema_updates"] == "1001"
    # Milestones from before the key fall back to `update`.
    legacy = fork("legacy", ema_updates=None)
    assert legacy.counts.ema_update_offset == 1
    assert decays == [pytest.approx(2 / 11)]
    with pytest.raises(ValueError):
        fork("negative", ema_updates="-1")
