"""Transfer the real EMA through self-play admission and exercise paired evaluation."""

from dataclasses import replace
from itertools import combinations
from pathlib import Path
from random import Random

from etude.checkpoints import CheckpointRecord, PolicyKey
from etude.eval.records import Match
from etude.jobs import Checkpoints, ExperimentState, TrainingRunSummary
from etude.records import ArtifactRef
import numpy as np
import pytest
import torch

from experiments import standard_warm_start as study
from manabot.backends.torch.checkpoint import policy_arrays
from manabot.data import cache_directory
from manabot.infra.artifacts import verify_file
from manabot.policy.checkpoint import read_policy_checkpoint
from manabot.pools import Pool
from manabot.recipes import limited_pools
from manabot.recipes.standard_corpus import STANDARD_CORPUS
from manabot.training.loops import self_play as loop
from manabot.training.state.policy_sources import admit_policies

pytestmark = pytest.mark.experiment_data(STANDARD_CORPUS)


def test_parent_ema_rebinds_without_resuming_learner(tmp_path: Path) -> None:
    path = cache_directory() / study.PARENT_SHA256
    if not path.exists():
        pytest.skip("requires cached geo-fast u2500 EMA")
    verify_file(path, study.PARENT_SHA256, study.PARENT_BYTES)
    config = study.Config(arm="warm-standard-pure", device="cpu", threads=1)
    settings = study.build_settings(config, pretrained=path)
    with (
        loop.device_settings(settings),
        admit_policies(settings, out=tmp_path) as policies,
    ):
        fork = loop.read_pretrained_learner(policies.pretrained, settings=settings)
        learner, ema = loop.create(
            policies.loading_settings(settings), seed=40901, fork=fork
        )
        counts = loop.Counts()
        loop.restore_pretrained_learner(fork, learner=learner, ema=ema, counts=counts)
        assert (
            counts.updates,
            counts.optimizer_updates,
            counts.learner_transitions,
            counts.ema_updates(),
        ) == (0, 0, 0, 0)
        assert isinstance(learner.optimizer, torch.optim.AdamW)
        assert not learner.optimizer.state
        assert ema is not None
        parent = read_policy_checkpoint(path)
        expected = parent.bound_parameters(learner.agent.vocabulary)
        for model in (learner.agent, ema):
            actual = policy_arrays(model)
            assert actual.keys() == expected.keys()
            for name, tensor in expected.items():
                np.testing.assert_array_equal(actual[name], tensor)
        saved = set(parent.vocabulary.words)
        new = [
            word not in saved for word in learner.agent.vocabulary.catalog.ordered_words
        ]
        assert any(new) and not expected["words.weight"][new].any()


def test_fresh_warmup_preserves_parent_damping_and_isolates_formats(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    pool = Pool(id="anchor", cards={}, human_build={"Island": 40}, split="train")
    monkeypatch.setattr(
        limited_pools, "playable_population_pools", lambda pop, split: (pool,)
    )
    # Frozen IterationSchedule.at(2501), the next step after the u2500 EMA.
    position = 1 + (2501 - 1) / (4000 - 1) * 9999
    assert study.PARENT_TAU == pytest.approx(0.1 / position**0.3)
    for job in study.training_jobs():
        config = job.config
        inputs = {entry.name: entry for entry in job.inputs}
        assert "msh_pools.json" not in inputs
        warm = job.name != "cold-standard"
        assert ("pretrained" in inputs) == warm
        if warm:
            assert inputs["pretrained"].sha256 == study.GEO_FAST_U2500.artifact.sha256
        settings = study.build_settings(
            config, pretrained=Path("parent") if warm else None
        )
        rule = settings.learning
        assert rule.adamw_weight_decay == 0.01
        assert rule.rates(1, learner_transitions=0) == (
            0,
            study.PARENT_TAU if warm else 0.1,
        )
        for transitions in (25 * 16384, rule.decision_schedule.transitions):
            lr, tau = rule.rates(1, learner_transitions=transitions)
            assert lr == 1e-4
            if warm:
                assert tau == study.PARENT_TAU
        if job.name == "warm-standard-mix":
            assert settings.deck_schedule.same_group_prob == 1.0
            assert settings.deck_schedule.groups == (
                "standard",
                "FDN",
                "TLA",
                "FIN",
                "VOW",
            )
        else:
            assert settings.deck_schedule is None


@pytest.mark.experiment_data(
    *(limited_pools.corpus_relpath(p) for p in study.RETENTION)
)
def test_shared_grid_ignores_hourly_saves_and_keeps_full_endpoints() -> None:
    runs = []
    for arm in study.ARMS:
        for seed in study.SEEDS:
            name = f"{arm}@{seed}"
            run = TrainingRunSummary.queued(name, "standard_warm_start", arm, seed)
            points = (50, 100, 111, 114 + len(runs))
            checkpoints = Checkpoints(
                CheckpointRecord(
                    experiment=run.experiment,
                    run=name,
                    policy=PolicyKey(job=arm, seed=seed),
                    ordinal=i,
                    at={
                        "updates": u,
                        "training_seconds": 14400 if u == points[-1] else u * 100,
                    },
                    artifact=ArtifactRef(
                        uri=f"file:///tmp/{name}/{u}.safetensors",
                        sha256=f"{u:064x}",
                        size_bytes=1,
                    ),
                )
                for i, u in enumerate(points, 1)
            )
            runs.append(replace(run, state="finished", checkpoints=checkpoints))
    state = ExperimentState(experiment="standard_warm_start", runs=tuple(runs))
    assert len(list(study._comparisons(replace(state, runs=tuple(runs[:-1]))))) == 1

    def finish_at_grid(run: TrainingRunSummary) -> TrainingRunSummary:
        stop = run.checkpoints[1].model_copy(
            update={"at": {"updates": 100, "training_seconds": 14400}}
        )
        return replace(run, checkpoints=Checkpoints([stop]))

    shorter = finish_at_grid(runs[0])
    shared = list(study._comparisons(replace(state, runs=(shorter, *runs[1:]))))
    assert (
        sum("matched-parent" in c.tags and "endpoint-parent" in c.tags for c in shared)
        == 1
    )
    second = finish_at_grid(runs[2])
    shared_pair = replace(state, runs=(shorter, runs[1], second, *runs[3:]))
    pair = "h2h-warm-standard-pure-warm-standard-mix"
    assert (
        sum(
            f"matched-{pair}" in c.tags and f"endpoint-{pair}" in c.tags
            for c in study._comparisons(shared_pair)
        )
        == 1
    )
    jobs = study.eval_jobs(state)
    assert {j.name for j in jobs} == {
        f"standard-{p}" for p in (*study.SPLITS, "TLA", "FDN", "DFT")
    }
    curves = {curve.matches.tag for curve in study.report().evals}
    for job in jobs:
        panel = job.name.removeprefix("standard-")
        for clock, updates in (("matched", {100}), ("endpoint", set(range(114, 120)))):
            seats = [
                s
                for s in job.tournament.seatings
                if f"{panel}-{clock}-parent" in s.tags
            ]
            assert len(seats) == 6 * 64
            assert {s.players[0].checkpoint.at["updates"] for s in seats} == updates
            if panel == "train":
                tags = {
                    f"train-{clock}-h2h-{a}-{b}" for a, b in combinations(study.ARMS, 2)
                }
                assert tags <= curves
                h2h = [s for s in job.tournament.seatings if tags.intersection(s.tags)]
                assert len(h2h) == 3 * 2 * 64
                assert {
                    p.checkpoint.at["updates"] for s in h2h for p in s.players
                } == updates
                for s in h2h:
                    a, b = (p.checkpoint.policy for p in s.players)
                    assert a.seed == b.seed
                    assert f"train-{clock}-h2h-{a.job}-{b.job}" in s.tags
        if panel in study.RETENTION:
            pairs = set()
            for seat in seats[::6]:
                spec = study.pairing_spec(
                    Match[study.Deal](
                        players=seat.players, config=seat.config, index=0, games=1
                    )
                )
                a, b = spec.matchup.entries
                assert a != b
                pairs.add(frozenset((a, b)))
            assert len(pairs) == 64
        else:
            seat = seats[0]
            spec = study.pairing_spec(
                Match[study.Deal](
                    players=seat.players, config=seat.config, index=0, games=1
                )
            )
            assert spec.matchup.decklists == "closed" and spec.legs == 4
            assert spec.matchup.entries[0] != spec.matchup.entries[1]


def test_wide_replay_attributes_decisions_to_the_acting_deck() -> None:
    decks = study.playable_standard_decks(study.load_standard_corpus())
    games = study._audit_games(32, decks)
    game = next(games)
    reverse = next(games)
    assert game.decks == reverse.decks[::-1] and game.seed == reverse.seed
    labels = {d.archetype for d in game.decks}
    labels.update(d.archetype for g in games for d in g.decks)
    assert labels == {d.archetype for d in decks}
    expected = []
    rng = Random(42)
    while not game.env.is_game_over():
        actor = game.env.current_agent_index()
        expected.append((game.decks[actor].archetype, game.env.action_count()))
        game.play(rng.randrange(game.env.action_count()))
    assert game.replay() == expected
