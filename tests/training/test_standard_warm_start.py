"""Transfer the real EMA through self-play admission and exercise paired evaluation."""

from collections import Counter
from dataclasses import replace
from decimal import Decimal
from itertools import combinations, product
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


@pytest.mark.experiment_data(STANDARD_CORPUS)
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
        assert type(learner.optimizer) is torch.optim.Adam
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


@pytest.mark.experiment_data(STANDARD_CORPUS)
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
    jobs = study.training_jobs()
    assert sum(job.max_usd * len(job.seeds) for job in jobs) == Decimal("18.00")
    for job in jobs:
        assert job.max_usd == Decimal("3.00")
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
        assert rule.adamw_weight_decay is None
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
            assert settings.deck_schedule.groups == ("standard", *study.ANCHOR_SETS)
            for population in study.ANCHOR_SETS:
                assert limited_pools.pool_input_name(population) in inputs
        else:
            assert settings.deck_schedule is None


def _finished_runs(*endpoints: int) -> ExperimentState:
    runs = []
    for (arm, seed), last in zip(
        product(study.ARMS, study.SEEDS), endpoints, strict=True
    ):
        name = f"{arm}@{seed}"
        run = TrainingRunSummary.queued(name, "standard_warm_start", arm, seed)
        points = (50, 100) if last == 100 else (50, 100, 111, last)
        checkpoints = Checkpoints(
            CheckpointRecord(
                experiment=run.experiment,
                run=name,
                policy=PolicyKey(job=arm, seed=seed),
                ordinal=i,
                at={"updates": u, "training_seconds": 14400 if u == last else u * 100},
                artifact=ArtifactRef(
                    uri=f"file:///tmp/{name}/{u}.safetensors",
                    sha256=f"{u:064x}",
                    size_bytes=1,
                ),
            )
            for i, u in enumerate(points, 1)
        )
        runs.append(replace(run, state="finished", checkpoints=checkpoints))
    return ExperimentState(experiment="standard_warm_start", runs=tuple(runs))


def test_coincident_clocks_share_each_match_once() -> None:
    state = _finished_runs(100, 115, 100, 117, 118, 119)
    partial = replace(state, runs=state.runs[:-1])
    assert [c.name for c in study._comparisons(partial)] == ["zero-shot"]
    tags = Counter(c.tags for c in study._comparisons(state))
    assert tags["matched-parent", "endpoint-parent"] == 2
    pair = "h2h-warm-standard-pure-warm-standard-mix"
    assert tags[f"matched-{pair}", f"endpoint-{pair}"] == 1


@pytest.mark.experiment_data(
    STANDARD_CORPUS, *(limited_pools.corpus_relpath(p) for p in study.RETENTION)
)
def test_shared_grid_ignores_hourly_saves_and_keeps_full_endpoints() -> None:
    jobs = study.eval_jobs(_finished_runs(*range(114, 120)))
    assert {j.name for j in jobs} == {
        f"standard-{p}" for p in (*study.SPLITS, "TLA", "FDN", "DFT")
    }
    curves = {curve.matches.tag for curve in study.report().evals}
    for job in jobs:
        panel = job.name.removeprefix("standard-")
        deals = {}
        for clock, updates in (("matched", {100}), ("endpoint", set(range(114, 120)))):
            seats = [
                s
                for s in job.tournament.seatings
                if f"{panel}-{clock}-parent" in s.tags
            ]
            assert len(seats) == 6 * 64
            assert {s.players[0].checkpoint.at["updates"] for s in seats} == updates
            deals.update({(s.config.first, s.config.second): s for s in seats})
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
        # Resolve each deal once, independent of how Etude orders the six players.
        pairs = set()
        for seat in deals.values():
            spec = study.pairing_spec(
                Match[study.Deal](
                    players=seat.players, config=seat.config, index=0, games=1
                )
            )
            assert spec.matchup.decklists == "closed" and spec.legs == 4
            a, b = spec.matchup.entries
            assert a != b
            pairs.add(frozenset((a, b)))
        assert len(pairs) == 64


@pytest.mark.experiment_data(STANDARD_CORPUS)
def test_wide_replay_attributes_decisions_to_the_acting_deck(tmp_path: Path) -> None:
    decks = study._audit_admission(tmp_path)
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
