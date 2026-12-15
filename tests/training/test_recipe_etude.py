"""Recipes use Etude run inputs and keep downstream policy provenance."""

from collections.abc import Callable
from contextlib import closing, nullcontext
import hashlib
import json
import math
import os
from pathlib import Path
import signal
import subprocess
from typing import Literal

from etude.experiment import observe
import numpy as np
import pytest
import torch
import yaml

from experiments import belief
from manabot.backends.torch.policy import Policy
from manabot.belief.sampling_data import read_dataset
from manabot.env.decision_settings import DecisionSettings
from manabot.env.failures import CaptureScope, capture_scope
from manabot.env.match import Match
from manabot.policy.config import PolicyConfig
from manabot.policy.rows import PolicySpace
from manabot.recipes import baseline, elemental
from manabot.recipes.belief_sampler import BeliefConfig, train
from manabot.recipes.builders import (
    gray_ogre_match,
    gray_ogre_self_play,
    move_learning,
    sampled_self_play,
)
from manabot.recipes.local import LocalConfig
from manabot.training.learning import (
    DampedPolicyLearning,
    LearnerDecisionSchedule,
)
from manabot.training.loops.self_play import (
    CLOCKS,
    Counts,
    SelfPlay,
    create,
    fresh_iteration,
    root_match,
    self_play,
    write_policy,
)
from manabot.training.rollout.selection_data import (
    SelectionDataset,
    SelectionGame,
    SelectionGameSpec,
    collect_selection,
    collect_selection_game,
    replay_selection_game,
    selection_prediction,
)
from manabot.verify.learning_regression import BaselineReport
import managym
from managym.decision import Observation
from tests.fixtures.training_records import recording
from tests.training.offer_positions import three_offers


def test_baseline_and_local_share_the_policy_and_scale_decision_horizons() -> None:
    base = baseline.settings(baseline.BaselineConfig(device="cpu"))
    half = baseline.settings(baseline.BaselineConfig(updates=64))
    local = baseline.settings(LocalConfig())
    assert (
        base.policy
        == half.policy
        == local.policy
        == PolicyConfig(width=64, heads=4, depth=2)
    )
    assert base.policy_space == local.policy_space == PolicySpace()
    assert base.learning.decision_schedule == LearnerDecisionSchedule(
        transitions=109_116
    )
    assert half.learning.decision_schedule == LearnerDecisionSchedule(
        transitions=54_558
    )


def test_nightly_baseline_produces_the_paired_deal_report(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    root = Path(__file__).resolve().parents[2]
    workflow = yaml.safe_load((root / ".github/workflows/baseline.yml").read_text())
    training = next(
        step["run"]
        for step in workflow["jobs"]["train"]["steps"]
        if step.get("name") == "Ordinary baseline training"
    )
    home = tmp_path / ".runs/baseline"
    env = {
        **os.environ,
        "UV_PROJECT": str(root),
        "PYTHONPATH": str(root),
        "ETUDE_HOME": str(home),
        "BASELINE_SEED": "197",
        "BASELINE_STEPS": "1",
        "BASELINE_TRAIN_SECONDS": "90",
        "GITHUB_STEP_SUMMARY": str(tmp_path / "summary.md"),
    }
    env.pop("ETUDE_SERVER_URL", None)
    env.pop("ETUDE_SERVER_KEY", None)
    with subprocess.Popen(
        ["bash", "-eo", "pipefail", "-c", training],
        cwd=tmp_path,
        env=env,
        start_new_session=True,
    ) as process:
        try:
            assert process.wait(timeout=100) == 0
        finally:
            if process.poll() is None:
                os.killpg(process.pid, signal.SIGKILL)

    monkeypatch.setattr(baseline, "BASELINE_DEALS", (1_915_100_000, 1_915_100_001))
    out = home / "track/baseline/baseline@197/out"
    threads = torch.get_num_threads()
    report = baseline.evaluate(
        baseline.BaselineConfig(updates=1, device="cpu"), out, seed=197
    )
    assert torch.get_num_threads() == threads
    assert report.software == "passed", report.error
    assert report.learning.verdict == "inconclusive"
    assert len(report.paired) == 2
    assert all(len(deal.legs) == 4 for deal in report.paired)
    assert [policy.updates for policy in report.policies] == [0, 1]
    assert sum(item.retained for item in report.exposure) > 0
    assert (
        BaselineReport.model_validate_json((out / "learning.json").read_text())
        == report
    )


def test_move_learning_maps_decisions_onto_the_reference_curve() -> None:
    mapped = move_learning(
        LearnerDecisionSchedule(transitions=128, reference_steps=2048)
    )
    assert mapped.rates(3, learner_transitions=128) == move_learning().rates(2048)


def test_elemental_records_games_for_one_update(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    out = tmp_path / "out"
    monkeypatch.setenv("ETUDE_HOME", str(tmp_path / "home"))
    monkeypatch.setenv("ETUDE_OUT", str(out))
    monkeypatch.setenv("ETUDE_EXPERIMENT", "elemental")
    monkeypatch.setenv("ETUDE_RUN", "elemental@0")
    monkeypatch.setenv("ETUDE_SEED", "197")
    monkeypatch.setenv("ETUDE_TRACK_DIR", str(tmp_path / "track"))
    elemental.train(
        elemental.ElementalConfig.model_validate_json(
            '{"record_games": 1, "updates": 1, "streams": 2}'
        )
    )
    assert any(path.stat().st_size for path in (out / "games").glob("*.jsonl"))


@pytest.mark.parametrize(
    "config",
    [
        lambda: LocalConfig(backend="mlx", device="cuda"),
        lambda: elemental.ElementalConfig(backend="mlx", device="cuda"),
        lambda: BeliefConfig(backend="mlx"),
    ],
)
def test_recipe_refuses_retired_backend_before_opening_a_run(
    config: Callable[[], object],
) -> None:
    # A refusal inside `track` would leave a failed run the corrected config cannot reuse.
    with pytest.raises(
        ValueError,
        match=r"backend.*\n.*Extra inputs",
    ):
        config()


@pytest.mark.parametrize(
    ("width", "heads", "accepted"),
    [(160, 5, True), (160, 8, False), (64, 16, False), (16, 2, True)],
)
def test_sampled_recipe_validates_new_attention_head_widths(
    width: int, heads: int, accepted: bool
) -> None:
    model = PolicyConfig(width, heads, 2)
    error = "training attention head width must be divisible by 8"
    with nullcontext() if accepted else pytest.raises(ValueError, match=error):
        settings = sampled_self_play(
            policy=model,
            decisions=DecisionSettings(),
            match=gray_ogre_match(),
            wall_seconds=61,
            seconds_per_update=2,
        )
        assert settings.policy == model
        assert settings.learning.decision_schedule == LearnerDecisionSchedule(
            transitions=30 * 256 * 64
        )


def test_unavailable_device_refused_before_creating_run(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr("torch.cuda.is_available", lambda: False)
    settings = elemental.settings(elemental.ElementalConfig(device="cuda"))
    out = tmp_path / "training"
    with pytest.raises(ValueError, match="CUDA requested but unavailable"):
        fresh_iteration(settings, seed=1, out=out)
    assert not out.exists()
    monkeypatch.setattr(elemental, "track", lambda **kwargs: pytest.fail("opened run"))
    with pytest.raises(ValueError, match="CUDA requested but unavailable"):
        elemental.train(elemental.ElementalConfig(device="cuda"))


def test_retired_execution_shapes_are_refused() -> None:
    settings = elemental.settings(elemental.ElementalConfig(device="cpu"))
    saved = {**settings.model_dump(), "bucketed_shapes": False, "live_tokens": True}
    with pytest.raises(ValueError, match="bucketed_shapes"):
        SelfPlay.model_validate(saved)


def test_belief_sampler_uses_given_policy_and_restarts_its_work(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setenv("ETUDE_HOME", str(tmp_path / "home"))
    monkeypatch.setenv("ETUDE_OUT", str(tmp_path / "policy"))
    monkeypatch.setenv("ETUDE_JOB_NAME", belief.POLICY)
    with recording(
        experiment="belief",
        run="policy@0",
        clocks=CLOCKS,
        directory=tmp_path / "track",
    ) as run:
        policy = self_play(gray_ogre_self_play(horizon=1), run, updates=1)
    monkeypatch.delenv("ETUDE_JOB_NAME")
    # The experiment declares the sampler from the finished policy run it reads.
    state = observe(tmp_path / "track", "belief")
    declared = belief.training_jobs(state)
    assert [job.name for job in declared] == [belief.POLICY, belief.SAMPLER]
    job = declared[1].plain()
    assert len(job.inputs) == 1
    assert job.inputs[0].name == "start"
    assert job.inputs[0].sha256 == hashlib.sha256(policy.read_bytes()).hexdigest()
    assert job.inputs[0].run == "belief/policy@0"
    # Exercise the recipe with the verified input supplied, as a launch delivers it.
    given = tmp_path / "inputs"
    given.mkdir()
    (given / "start").write_bytes(policy.read_bytes())
    original = policy.read_bytes()
    monkeypatch.setenv("ETUDE_OUT", str(tmp_path / "sampler"))
    monkeypatch.setenv("ETUDE_EXPERIMENT", "belief")
    monkeypatch.setenv("ETUDE_RUN", "sampler@0")
    monkeypatch.setenv("ETUDE_TRACK_DIR", str(tmp_path / "track"))
    monkeypatch.setenv("ETUDE_INPUTS_DIR", str(given))
    train(BeliefConfig())
    dataset = read_dataset(tmp_path / "sampler/histories.json")
    assert dataset.policy_identity == hashlib.sha256(original).hexdigest()
    assert policy.read_bytes() == original
    assert (tmp_path / "sampler/belief.safetensors").is_file()


@pytest.mark.parametrize(
    ("reference", "expected_kl"),
    [
        ("uniform", 0.5 * math.log(1.5) + 0.5 * math.log(0.75)),
        ("action_type_uniform", 0.25 * math.log(2)),
    ],
)
def test_selection_statistics_follow_the_draw_and_legal_offer_types(
    reference: Literal["uniform", "action_type_uniform"], expected_kl: float
) -> None:
    # The first two offers share a type. The final slot is padding.
    prediction = selection_prediction(
        three_offers(),
        np.array([0.5, 0.25, 0.25, 0], dtype=np.float32),
        reference,
        step=0,
        observation_identity="priority",
        action=2,
        value=-0.75,
    )
    assert (prediction.action, prediction.value, prediction.action_probability) == (
        2,
        -0.75,
        0.25,
    )
    assert prediction.entropy == pytest.approx(1.5 * math.log(2))
    assert prediction.reference_kl == pytest.approx(expected_kl)


def check_opening_draws(
    agent: Policy, match: Match, game: SelectionGame, journal: Path
) -> None:
    """Reproduce the start of each stream with the uncached policy."""
    if game.spec.assignment:
        match = match.swapped()
    env = managym.Env(seed=game.spec.seed, skip_trivial=True, decision_memory=False)
    env.reset(match.to_rust())
    generator = torch.Generator().manual_seed(game.spec.action_seed)
    with journal.open() as source:
        header = json.loads(next(source))
        assert header["decision_memory"] is False
        for row in game.rows[:3]:
            raw = env.observation_for_player(env.current_agent_index())
            observation = Observation.from_json(
                env.semantic_observation_json(row.actor)
            )
            assert row.observation_identity == observation.viewer_state_hash
            assert row.actor == env.current_agent_index()
            inputs = agent.observation_space.encode(env)
            logits, values = agent.evaluate(agent.prepare(inputs, inference=True))
            probabilities = torch.from_numpy(logits[0]).softmax(-1)
            assert row.action == int(
                torch.multinomial(probabilities, 1, generator=generator)
            )
            assert row.value == pytest.approx(values[0], abs=1e-6)
            assert row.action_probability == pytest.approx(
                float(probabilities[row.action])
            )
            assert row.action_type == int(
                raw.action_space.actions[row.action].action_type
            )
            entry = json.loads(next(source))
            assert entry["prediction"] == row.model_dump()
            env.execute_semantic_command_json(json.dumps(entry["command"]))


@pytest.mark.parametrize("weights", ["raw", "ema"])
def test_selection_step_keeps_replayed_population_and_refuses_stale_output(
    tmp_path: Path,
    weights: Literal["raw", "ema"],
) -> None:
    torch.set_num_threads(1)
    settings = SelfPlay(
        match=gray_ogre_match(),
        policy=PolicyConfig(16, 2, 1, card_frames=weights == "ema"),
        learning=DampedPolicyLearning(gradient="damped_policy"),
    )
    learner, ema = create(settings, seed=197)
    agent = learner.agent if weights == "raw" else ema
    assert isinstance(agent, Policy)
    policy = write_policy(
        agent, settings, Counts(), tmp_path / "policy.safetensors", weights, seed=197
    )
    population = tuple(
        SelectionGameSpec(
            seed=100 + i,
            action_seed=200 + i,
            assignment=i % 2,
            split="development" if i < 2 else "held_out",
        )
        for i in range(4)
    )
    target = tmp_path / "selection.json"
    rng = torch.get_rng_state()
    with capture_scope(CaptureScope(tmp_path / "private")):
        collect_selection(policy, target, population, match=root_match(settings))
    dataset = SelectionDataset.model_validate_json(target.read_bytes())
    assert torch.equal(torch.get_rng_state(), rng)
    assert dataset.weights == weights
    assert tuple(game.spec for game in dataset.games) == population
    assert all(game.rows for game in dataset.games)
    assert dataset.policy_sha256 == hashlib.sha256(policy.read_bytes()).hexdigest()
    journals = sorted(tmp_path.glob("selection-games-*/*.jsonl"))
    assert len(journals) == 4
    for game, journal in zip(dataset.games, journals, strict=True):
        check_opening_draws(agent, Match(root_match(settings)), game, journal)

    before = target.read_bytes()
    assert (
        collect_selection(policy, target, population, match=root_match(settings))
        == target
    )
    assert target.read_bytes() == before
    with pytest.raises(ValueError, match="other collection inputs"):
        collect_selection(
            policy,
            target,
            population,
            match=root_match(settings),
            reference="uniform",
        )
    learner, _ = create(settings, seed=198)
    other = write_policy(
        learner.agent,
        settings,
        Counts(),
        tmp_path / "other.safetensors",
        "raw",
        seed=198,
    )
    with pytest.raises(ValueError, match="another policy"):
        collect_selection(other, target, population, match=root_match(settings))


@pytest.mark.parametrize("prefix", [True, False])
def test_selection_retains_partial_journal_on_offer_or_step_cap(
    tmp_path: Path, prefix: bool
) -> None:
    torch.set_num_threads(1)
    space = PolicySpace(
        DecisionSettings(max_actions=1, action_overflow="first-legal")
        if prefix
        else DecisionSettings()
    )
    agent = Policy(width=16, heads=2, depth=1, space=space)
    journal = tmp_path / "prefix.jsonl"
    with (
        closing(agent.open_inference()) as inference,
        capture_scope(CaptureScope(tmp_path / "private")),
        pytest.raises(
            ValueError if prefix else RuntimeError,
            match="complete legal offers" if prefix else "step cap",
        ),
    ):
        collect_selection_game(
            inference,
            Match(gray_ogre_match()),
            SelectionGameSpec(
                seed=100, action_seed=200, assignment=0, split="development"
            ),
            journal,
            reference="uniform",
            max_steps=1,
        )
    # An incomplete offer set stops before the first draw. A step cap
    # retains the committed command but cannot supply a terminal label.
    assert len(journal.read_text().splitlines()) == (1 if prefix else 2)
    with pytest.raises(ValueError, match="incomplete"):
        replay_selection_game(journal)
