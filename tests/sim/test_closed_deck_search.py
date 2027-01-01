"""Closed search uses viewer evidence and leaves the live game intact."""

from collections.abc import Callable, Sequence
from dataclasses import replace
import json
import math
from pathlib import Path
from typing import Literal

import numpy as np
import pytest

from manabot.belief.deck_belief import (
    DeckBatch,
    DeckBelief,
    DeckEvidence,
    DeckSample,
    UniformDeckBelief,
    deck_counts,
    deck_evidence,
    format_cards,
)
from manabot.belief.deck_mixture import MixtureDeckBelief, fit_archetype_mixture
from manabot.belief.hand_prediction import (
    HandConditions,
    HandDraw,
    HandInputs,
    LearnedHandBelief,
    hand_catalog,
)
from manabot.belief.state import ViewerHistory
from manabot.env.decision_settings import DecisionSettings
from manabot.policy.rows import PolicyRows, PolicySpace, step_buffers
from manabot.sim.search.deck_worlds import (
    EmptyDeckSupport,
    closed_flat_mc_scores,
    hypothesized_worlds,
)
from manabot.verify.text_observation import keep_opening_hands
import managym
from managym.decision import Observation
from managym.disclosure import DecklistDisclosure


def _history(engine: managym.Env, viewer: int) -> ViewerHistory:
    return ViewerHistory.from_observation(
        Observation.from_json(engine.semantic_observation_json(viewer))
    )


def _tla_root(decklists: DecklistDisclosure = "closed") -> managym.Env:
    env = managym.Env(seed=42)
    env.reset(
        managym.GameSetup(
            [
                managym.authored_deck_setup("ur-lessons-vs-gw-allies", key)
                for key in ("ur_lessons", "gw_allies")
            ],
            decklists=decklists,
        )
    )
    return env


def _play_land_or_pass(
    env: managym.Env, obs: managym.Observation
) -> managym.Observation:
    advance = next(
        i
        for i, offer in enumerate(obs.action_space.actions)
        if offer.action_type
        in (
            managym.ActionEnum.PRIORITY_PLAY_LAND,
            managym.ActionEnum.PRIORITY_PASS_PRIORITY,
        )
    )
    return env.step(advance)[0]


def _land_root(
    main: dict[str, int], seed: int
) -> tuple[managym.Env, managym.Observation]:
    env = managym.Env(seed=seed)
    obs, _ = env.reset(
        managym.GameSetup(
            [
                managym.PlayerConfig("viewer", {"Forest": 40}),
                managym.PlayerConfig("opponent", main),
            ],
            decklists="closed",
            mana_payment=("auto", "auto"),
        )
    )
    return env, keep_opening_hands(env, obs)


def _root_after_reveal(main: dict[str, int]) -> managym.Env:
    env, obs = _land_root(main, seed=1)
    for _ in range(4):
        if env.current_agent_index() == 0 and env.known_decklist(0).known_main:
            return env
        obs = _play_land_or_pass(env, obs)
    raise AssertionError("viewer never acted after seeing an opponent land")


def _deck_belief(
    kind: Literal["uniform", "mixture"],
    fmt: managym.format.Limited,
    mains: Sequence[dict[str, int]],
) -> DeckBelief:
    if kind == "uniform":
        return UniformDeckBelief(fmt)
    counts, keys = deck_counts(mains, fmt)
    mixture = fit_archetype_mixture(counts, keys, components=2, alpha=0.0001)
    return MixtureDeckBelief(mixture, fmt)


@pytest.fixture(params=["uniform", "mixture"])
def deck_belief(request: pytest.FixtureRequest) -> DeckBelief:
    fmt = managym.format.Limited.of_boosters(["tla"])
    mains = [
        managym.authored_deck_setup("ur-lessons-vs-gw-allies", key).deck.main
        for key in ("ur_lessons", "gw_allies")
    ]
    return _deck_belief(request.param, fmt, mains)


def test_closed_tla_search_repeats_without_mutating_root(
    deck_belief: DeckBelief,
) -> None:
    engine = _tla_root()
    viewer = engine.current_agent_index()
    assert viewer is not None
    history = _history(engine, viewer)
    root_digest = engine.state_digest()
    args = dict(decks=4, rollouts=2, seed=7, max_steps=35)

    result = closed_flat_mc_scores(engine, deck_belief, history, **args)
    repeated = closed_flat_mc_scores(engine, deck_belief, history, **args)
    assert repeated.batch == result.batch
    assert repeated.scores == result.scores
    assert engine.state_digest() == root_digest
    assert len(result.scores) == engine.action_count()
    assert all(math.isfinite(score) and 0 <= score <= 1 for score in result.scores)
    assert result.infeasible == result.exhausted == 0
    assert result.ess == 4
    assert result.simulations == engine.action_count() * 4 * 2


def test_learned_proposals_open_closed_search_worlds() -> None:
    from manabot.backends.torch.deck_hypothesis import OpponentDeckHypothesizer
    from manabot.belief.deck_hypothesis import LearnedDeckBelief

    fmt = managym.format.Limited.of_boosters(["tla"])
    model = OpponentDeckHypothesizer(
        fmt, sem_dim=8, card_dim=16, hidden_dim=32, context_dim=16
    ).eval()
    belief = LearnedDeckBelief(model, fmt)
    engine = _tla_root()
    viewer = engine.current_agent_index()
    assert viewer is not None
    digest = engine.state_digest()
    result = closed_flat_mc_scores(
        engine,
        belief,
        _history(engine, viewer),
        decks=3,
        rollouts=1,
        seed=7,
        max_steps=15,
    )
    assert engine.state_digest() == digest
    assert result.infeasible == result.exhausted == 0
    assert result.simulations == len(result.scores) * 3

    engine = _root_with_hidden_foretell()
    evidence = deck_evidence(engine, _history(engine, 0), fmt)
    assert evidence.hidden_slots[0].candidates == ("Sozin's Comet",)
    batch = belief.sample(evidence, count=3, seed=7)
    worlds = hypothesized_worlds(engine, batch, fmt, seed=7)
    assert len(worlds.worlds) == 3
    assert worlds.infeasible == worlds.exhausted == 0


@pytest.mark.parametrize("kind", ["uniform", "mixture"])
def test_different_true_decks_produce_same_evidence_and_search_after_a_reveal(
    kind: Literal["uniform", "mixture"],
) -> None:
    # Keep rollout payment to basic taps and give sampled worlds a lethal threat.
    fmt = managym.format.Limited(cards=["Mountain", "Swamp", "Lightning Bolt"])
    belief = _deck_belief(
        kind,
        fmt,
        [
            {"Mountain": 32, "Lightning Bolt": 8},
            {"Mountain": 16, "Swamp": 16, "Lightning Bolt": 8},
        ],
    )
    first = _root_after_reveal({"Mountain": 40})
    second = _root_after_reveal({"Mountain": 24, "Swamp": 16})
    for env in (first, second):
        env.scenario_set_life(0, 1)
        env.scenario_refresh()
    assert first.state_digest() != second.state_digest()
    assert first.semantic_observation_json(0) == second.semantic_observation_json(0)

    left = closed_flat_mc_scores(
        first,
        belief,
        _history(first, 0),
        decks=4,
        rollouts=2,
        seed=89,
        max_steps=60,
    )
    right = closed_flat_mc_scores(
        second,
        belief,
        _history(second, 0),
        decks=4,
        rollouts=2,
        seed=89,
        max_steps=60,
    )
    assert left.batch.evidence.known_main == {"Mountain": 1}
    assert left.batch.evidence.digest == right.batch.evidence.digest
    assert left.batch == right.batch
    assert left.scores == right.scores
    assert min(left.scores) < 0.5


def test_native_roster_conditions_on_a_revealed_land_and_rejects_empty_support() -> (
    None
):
    env = _root_after_reveal({"Mountain": 40})
    assert env.known_decklist(0).known_main == {"Mountain": 1}
    vector = managym.VectorEnv(1, threads=1)
    vector.set_step_outcomes(step_buffers(1))
    roster = [
        managym.Deck(main).player()
        for main in (
            {"Forest": 40},
            {"Mountain": 40},
            {"Mountain": 24, "Swamp": 16},
            {"Mountain": 60},
        )
    ]
    vector.set_training_decks(roster, distinct=False)
    vector.reset_all_into_buffers(managym.GameSetup(roster[:2], decklists="closed"))
    vector.load_slots_into_buffers([managym.SlotLoad.snapshot(0, env.snapshot())])
    digests = vector.state_digests()
    requests = [(0, 21, list(range(12)))]
    [sample] = vector._sample_closed_deck_worlds(requests)
    assert sample is not None
    viewer, _, worlds = sample
    assert viewer == 0 and len(worlds) == 12
    pools = [
        json.loads(world.restore().hidden_hand_constraints_json(viewer))["pool"]
        for world in worlds
    ]
    assert {"Mountain": 39} in pools
    assert {"Mountain": 23, "Swamp": 16} in pools
    assert all(pool.get("Mountain", 0) and sum(pool.values()) == 39 for pool in pools)
    # Neither a deck missing the revealed card nor a different public size fits.
    vector.set_training_decks([roster[0], roster[3]], distinct=False)
    assert vector._sample_closed_deck_worlds(requests) == [None]
    assert vector.state_digests() == digests


def test_deck_world_keeps_closed_observation_and_enables_hand_constraints() -> None:
    engine = _root_after_reveal({"Mountain": 40})
    belief = UniformDeckBelief(managym.format.Limited.of_boosters(["tla"]))
    evidence = deck_evidence(engine, _history(engine, 0), belief.format)
    batch = belief.sample(evidence, count=1, seed=1)
    [world] = hypothesized_worlds(engine, batch, belief.format, seed=1).worlds

    constraints = json.loads(world.engine.hidden_hand_constraints_json(0))
    assert constraints["hand_size"] > 0
    expected_pool = world.sample.deck.main
    expected_pool["Mountain"] -= 1
    assert constraints["pool"] == {name: n for name, n in expected_pool.items() if n}
    assert world.engine.observation_for_player(0).opponent.main_counts is None
    assert (
        world.engine.semantic_decision_frame_json()
        == engine.semantic_decision_frame_json()
    )
    with pytest.raises(managym.AgentError, match="decklist closed"):
        world.engine.hidden_hand_constraints_json(1)


def test_deck_worlds_retry_only_exhausted_deals(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    engine = _tla_root()
    viewer = engine.current_agent_index()
    assert viewer is not None
    belief = UniformDeckBelief(managym.format.Limited.of_boosters(["tla"]))
    evidence = deck_evidence(engine, _history(engine, viewer), belief.format)
    batch = belief.sample(evidence, count=3, seed=12)
    original = managym.Env.hypothesize_decklist
    seeds: list[int] = []

    def deal(
        env: managym.Env, known: managym.KnownDecklist, deck: managym.Deck, seed: int
    ) -> managym.Env:
        seeds.append(seed)
        if len(seeds) == 2:
            return original(env, known, deck, seed)
        if len(seeds) == 7:
            raise managym.InfeasibleHypothesis("no compatible hidden slot")
        raise managym.SamplingExhausted("no seeded deal")

    monkeypatch.setattr(managym.Env, "hypothesize_decklist", deal)
    result = hypothesized_worlds(engine, batch, belief.format, seed=12)
    assert len(seeds) == len(set(seeds)) == 7
    assert result.infeasible == result.exhausted == 1
    [world] = result.worlds
    assert world.sample == batch.samples[0]
    assert world.deal_seed == seeds[1]


def test_deck_worlds_reject_tampered_batch_before_dealing(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    engine = _root_after_reveal({"Mountain": 40})
    belief = UniformDeckBelief(managym.format.Limited.of_boosters(["tla"]))
    evidence = deck_evidence(engine, _history(engine, 0), belief.format)
    batch = belief.sample(evidence, count=2, seed=1)
    first, last = batch.samples

    def deal(
        env: managym.Env, known: managym.KnownDecklist, deck: managym.Deck, seed: int
    ) -> managym.Env:
        pytest.fail("a tampered batch reached the engine")

    monkeypatch.setattr(managym.Env, "hypothesize_decklist", deal)
    for invalid in (replace(last, weight=-1), replace(last, weight=math.nan)):
        with pytest.raises(ValueError, match="violates public constraints"):
            hypothesized_worlds(
                engine, replace(batch, samples=(first, invalid)), belief.format, seed=1
            )

    assert evidence.known_main == {"Mountain": 1}
    edited = replace(batch, evidence=replace(evidence, known_main={}))
    with pytest.raises(ValueError, match="does not match its bound closed decklist"):
        hypothesized_worlds(engine, edited, belief.format, seed=1)


def test_flat_mc_pools_weights_from_worlds_that_finish(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    engine = _tla_root()
    viewer = engine.current_agent_index()
    assert viewer is not None

    skipped: managym.Deck | None = None

    class WeightedBelief(UniformDeckBelief):
        def sample(
            self,
            evidence: DeckEvidence,
            *,
            count: int,
            seed: int,
            check: Callable[[], None] | None = None,
        ) -> DeckBatch:
            nonlocal skipped
            batch = super().sample(evidence, count=count, seed=seed, check=check)
            skipped = batch.samples[2].deck
            return replace(
                batch,
                samples=tuple(
                    replace(sample, weight=weight)
                    for sample, weight in zip(
                        batch.samples, (3.0, 1.0, 10.0), strict=True
                    )
                ),
            )

    original = managym.Env.hypothesize_decklist
    outcomes = iter((1.0, 0.0))

    def deal(
        env: managym.Env, known: managym.KnownDecklist, deck: managym.Deck, seed: int
    ) -> managym.Env:
        if deck == skipped:
            raise managym.SamplingExhausted("no seeded deal")
        return original(env, known, deck, seed)

    def rollout(
        branch: managym.Env, rollouts: int, seed: int, max_steps: int
    ) -> tuple[list[float], int, int]:
        score = next(outcomes)
        actions = branch.action_count()
        return [score] * actions, actions * rollouts, 0

    monkeypatch.setattr(managym.Env, "hypothesize_decklist", deal)
    monkeypatch.setattr(managym.Env, "flat_mc_scores_fixed_world", rollout)
    result = closed_flat_mc_scores(
        engine,
        WeightedBelief(managym.format.Limited.of_boosters(["tla"])),
        _history(engine, viewer),
        decks=3,
        rollouts=2,
        seed=19,
    )
    assert result.scores == (0.75,) * engine.action_count()
    assert result.ess == pytest.approx(1.6)
    assert (result.infeasible, result.exhausted) == (0, 1)
    assert result.simulations == 4 * engine.action_count()
    assert result.native_worlds == 2
    assert result.hand_belief_identity is None


class RecordingHandModel:
    identity = "test-physical-hand"

    def __init__(self, space: PolicySpace | None = None) -> None:
        self.observation_space = space or PolicySpace()
        self.observations: list[dict[str, bytes]] = []
        self.head_batches: list[int] = []
        self.definitions: list[np.ndarray] = []

    def encode_for_sampling(
        self, observation: PolicyRows, definition_ids: np.ndarray
    ) -> None:
        self.observations.append(observation.tables())
        self.definitions.append(definition_ids)

    def next_card(
        self,
        encoded: None,
        row_indices: np.ndarray,
        inputs: HandInputs,
        partial: np.ndarray,
    ) -> np.ndarray:
        assert not row_indices.any()
        self.head_batches.append(len(partial))
        with np.errstate(divide="ignore"):
            return np.log(inputs.features[..., 3] - partial)


def test_sampled_hands_use_one_viewer_row_and_reach_fixed_world_scoring(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    first = _root_after_reveal({"Mountain": 40})
    second = _root_after_reveal({"Mountain": 24, "Swamp": 16})
    assert first.hand_snapshot(1).cards != second.hand_snapshot(1).cards
    root_digests = [env.state_digest() for env in (first, second)]
    belief = UniformDeckBelief(managym.format.Limited.of_boosters(["tla"]))
    model = RecordingHandModel()
    hands = LearnedHandBelief(model)
    evidence = deck_evidence(first, _history(first, 0), belief.format)
    batch = belief.sample(evidence, count=3, seed=7)
    worlds = hypothesized_worlds(first, batch, belief.format, seed=7, hands=hands)
    assert worlds.native_worlds == worlds.infeasible == worlds.exhausted == 0
    assert model.head_batches[0] == 3
    assert len(model.observations) == 1
    assert model.observations[0] == model.observation_space.encode(first).tables()
    expected: list[dict[str, int]] = []
    for world in worlds.worlds:
        assert world.hand is not None
        counts = dict(world.hand.counts)
        assert counts == world.engine.hand_snapshot(1).cards
        assert (
            world.engine.semantic_decision_frame_json()
            == first.semantic_decision_frame_json()
        )
        expected.append(counts)

    seen: list[dict[str, int]] = []
    original = managym.Env.flat_mc_scores_fixed_world

    def score(
        branch: managym.Env, rollouts: int, seed: int, max_steps: int
    ) -> tuple[list[float], int, int]:
        seen.append(branch.hand_snapshot(1).cards)
        return original(branch, rollouts, seed, max_steps)

    monkeypatch.setattr(managym.Env, "flat_mc_scores_fixed_world", score)
    results = [
        closed_flat_mc_scores(
            env,
            belief,
            _history(env, 0),
            decks=3,
            rollouts=2,
            seed=7,
            max_steps=25,
            hands=hands,
        )
        for env in (first, second)
    ]
    assert seen == expected * 2
    assert model.observations == [model.observations[0]] * 3
    assert all(result.hand_belief_identity == hands.identity for result in results)
    assert results[0].batch == results[1].batch
    assert results[0].scores == results[1].scores
    assert results[0].simulations == first.action_count() * 6
    assert [env.state_digest() for env in (first, second)] == root_digests


def test_fixed_world_playouts_keep_the_lethal_card_in_the_sampled_hand() -> None:
    engine = _root_after_reveal({"Mountain": 40})
    engine.scenario_set_life(0, 1)
    obs = engine.scenario_refresh()
    passed = next(
        i
        for i, offer in enumerate(obs.action_space.actions)
        if offer.action_type == managym.ActionEnum.PRIORITY_PASS_PRIORITY
    )
    known = engine.known_decklist(0)
    branch = engine.hypothesize_decklist(
        known, managym.Deck({"Mountain": 39, "Lightning Bolt": 1}, {}), 7
    )
    constraints = branch.hidden_hand_constraints_json(0)
    size = json.loads(constraints)["hand_size"]
    armed = branch.materialize_sampled_hand(
        0, constraints, {"Mountain": size - 1, "Lightning Bolt": 1}, 7
    )
    unarmed = branch.materialize_sampled_hand(0, constraints, {"Mountain": size}, 7)
    assert unarmed.flat_mc_scores_fixed_world(32, 17, 8)[0][passed] == 0.5
    assert armed.flat_mc_scores_fixed_world(32, 17, 8)[0][passed] < 0.25


def test_hand_belief_scores_known_cards_outside_the_deck_format() -> None:
    engine = _root_after_reveal({"Boros Guildgate": 40})
    fmt = managym.format.Limited.of_boosters(["tla"])
    belief = UniformDeckBelief(fmt)
    model = RecordingHandModel()
    card = "Boros Guildgate"
    assert card not in format_cards(fmt).names
    evidence = deck_evidence(engine, _history(engine, 0), fmt)
    assert evidence.known_main == {"Boros Guildgate": 1}
    batch = belief.sample(evidence, count=1, seed=7)
    result = hypothesized_worlds(
        engine, batch, fmt, seed=7, hands=LearnedHandBelief(model)
    )
    [world] = result.worlds
    assert world.sample.deck.main[card] == 1
    assert result.native_worlds == 0 and world.hand is not None
    assert hand_catalog().by_name[card].definition_id in model.definitions[0]
    assert dict(world.hand.counts) == world.engine.hand_snapshot(1).cards


def test_saved_predictor_materializes_hands_without_reading_the_true_deck(
    tmp_path: Path,
) -> None:
    import torch

    from manabot.backends.torch.hand_prediction import (
        OpponentHandPredictor,
        load_hand_predictor,
        save_hand_predictor,
    )
    from manabot.policy.config import PolicyConfig

    path = tmp_path / "hands.safetensors"
    with torch.random.fork_rng(devices=[]), torch.no_grad():
        torch.random.default_generator.manual_seed(7)
        model = OpponentHandPredictor(PolicyConfig(16, 2, 1), PolicySpace())
        # Make predictions depend on the board and candidate programs.
        model.hand.score.weight.fill_(0.1)
    save_hand_predictor(model, path)
    hands = LearnedHandBelief(load_hand_predictor(path))
    fmt = managym.format.Limited.of_boosters(["tla"])
    belief = UniformDeckBelief(fmt)
    draws = []
    for main in ({"Mountain": 40}, {"Mountain": 24, "Swamp": 16}):
        engine = _root_after_reveal(main)
        evidence = deck_evidence(engine, _history(engine, 0), fmt)
        batch = belief.sample(evidence, count=2, seed=7)
        result = hypothesized_worlds(engine, batch, fmt, seed=7, hands=hands)
        assert len(result.worlds) == 2 and result.native_worlds == 0
        draws.append([world.engine.hand_snapshot(1).cards for world in result.worlds])
    assert draws[0] == draws[1]


@pytest.mark.parametrize("reason", ["capacity", "empty", "unreadable"])
def test_hand_belief_keeps_the_deal_on_unscored_roots(
    reason: str, monkeypatch: pytest.MonkeyPatch
) -> None:
    engine = _root_after_reveal({"Mountain": 40})
    if reason == "empty":
        engine.scenario_clear_hand(1)
        engine.scenario_refresh()
    fmt = managym.format.Limited.of_boosters(["tla"])
    belief = UniformDeckBelief(fmt)
    evidence = deck_evidence(engine, _history(engine, 0), fmt)
    batch = belief.sample(evidence, count=2, seed=7)
    baseline = hypothesized_worlds(engine, batch, fmt, seed=7)
    space = PolicySpace()
    if reason == "capacity":
        space = PolicySpace(DecisionSettings(max_actions=1))
        with pytest.raises(managym.ObservationCapacity):
            space.encode(engine)

    def unexpected_encode(*args: object) -> None:
        pytest.fail("a root without hidden hand cards should never encode")

    def unexpected_materialization(*args: object) -> None:
        pytest.fail("a root without a predicted hand should keep the branch")

    if reason == "empty":
        monkeypatch.setattr(PolicySpace, "encode", unexpected_encode)
    elif reason == "unreadable":

        def unreadable(*args: object) -> None:
            raise managym.AgentError("unreadable decision")

        monkeypatch.setattr(PolicySpace, "encode", unreadable)
    monkeypatch.setattr(
        managym.Env, "materialize_sampled_hand", unexpected_materialization
    )
    model = RecordingHandModel(space)
    result = hypothesized_worlds(
        engine, batch, fmt, seed=7, hands=LearnedHandBelief(model)
    )
    assert (result.native_worlds, result.infeasible, result.exhausted) == (2, 0, 0)
    assert not model.observations
    assert [world.engine.state_digest() for world in result.worlds] == [
        world.engine.state_digest() for world in baseline.worlds
    ]
    if reason == "empty":
        assert all(not world.engine.hand_snapshot(1).cards for world in result.worlds)


def test_hand_belief_refuses_a_root_that_advances_during_dealing(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    engine = _tla_root()
    viewer = engine.current_agent_index()
    assert viewer is not None
    fmt = managym.format.Limited.of_boosters(["tla"])
    belief = UniformDeckBelief(fmt)
    evidence = deck_evidence(engine, _history(engine, viewer), fmt)
    batch = belief.sample(evidence, count=1, seed=7)
    model = RecordingHandModel()
    original = managym.Env.hypothesize_decklist

    def deal(
        env: managym.Env, known: managym.KnownDecklist, deck: managym.Deck, seed: int
    ) -> managym.Env:
        branch = original(env, known, deck, seed)
        env.step(0)
        return branch

    monkeypatch.setattr(managym.Env, "hypothesize_decklist", deal)
    with pytest.raises(ValueError, match="viewer.s current decision"):
        hypothesized_worlds(engine, batch, fmt, seed=7, hands=LearnedHandBelief(model))
    assert not model.observations


def test_hand_belief_rejects_invalid_draws(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    engine = _root_after_reveal({"Mountain": 40})
    fmt = managym.format.Limited.of_boosters(["tla"])
    belief = UniformDeckBelief(fmt)
    evidence = deck_evidence(engine, _history(engine, 0), fmt)
    batch = belief.sample(evidence, count=2, seed=7)
    model = RecordingHandModel()
    hands = LearnedHandBelief(model)
    sample = hands.sample

    def draw_invalid(
        observation: PolicyRows,
        conditions: Sequence[HandConditions],
        *,
        seed: int,
        check: Callable[[], None] | None = None,
    ) -> tuple[HandDraw, ...]:
        _, valid = sample(observation, conditions, seed=seed, check=check)
        return HandDraw((("Forest", 999),)), valid

    monkeypatch.setattr(hands, "sample", draw_invalid)
    result = hypothesized_worlds(engine, batch, fmt, seed=7, hands=hands)
    assert (result.infeasible, result.exhausted, result.native_worlds) == (1, 0, 0)
    assert [world.sample for world in result.worlds] == [batch.samples[1]]


def test_open_stale_and_nonacting_evidence_refused() -> None:
    engine = _tla_root()
    belief = UniformDeckBelief(managym.format.Limited.of_boosters(["tla"]))
    viewer = engine.current_agent_index()
    assert viewer is not None
    history = _history(engine, viewer)
    evidence = deck_evidence(engine, history, belief.format)
    batch = belief.sample(evidence, count=1, seed=2)

    other = _history(engine, 1 - viewer)
    with pytest.raises(ValueError, match="viewer.s active decision"):
        closed_flat_mc_scores(engine, belief, other, decks=1, rollouts=1, seed=2)
    other_evidence = deck_evidence(engine, other, belief.format)
    other_batch = belief.sample(other_evidence, count=1, seed=2)
    model = RecordingHandModel()
    with pytest.raises(ValueError, match="viewer.s active decision"):
        hypothesized_worlds(
            engine,
            other_batch,
            belief.format,
            seed=2,
            hands=LearnedHandBelief(model),
        )
    with pytest.raises(ValueError, match="viewer-bound"):
        hypothesized_worlds(
            engine,
            replace(batch, evidence=replace(evidence, known=None)),
            belief.format,
            seed=2,
        )

    engine.step(0)
    with pytest.raises(ValueError, match="history does not match"):
        deck_evidence(engine, history, belief.format)
    with pytest.raises(managym.AgentError, match="stale or inconsistent"):
        hypothesized_worlds(engine, batch, belief.format, seed=2)

    opened = _tla_root("open")
    with pytest.raises(ValueError, match="open decklists"):
        deck_evidence(opened, _history(opened, viewer), belief.format)


def _root_with_hidden_foretell() -> managym.Env:
    engine, obs = _land_root({"Mountain": 30, "Sozin's Comet": 10}, seed=7)
    for _ in range(30):
        foretell = next(
            (
                i
                for i, offer in enumerate(obs.action_space.actions)
                if offer.description == "Foretell Sozin's Comet"
            ),
            None,
        )
        if foretell is not None:
            engine.step(foretell)
            break
        obs = _play_land_or_pass(engine, obs)
    else:
        pytest.fail("opponent never foretold a card")
    return engine


def test_hidden_foretell_binds_deck_support(deck_belief: DeckBelief) -> None:
    engine = _root_with_hidden_foretell()
    [slot_class] = engine.hidden_slot_classes(0)
    assert slot_class.kind == "foretold"
    assert slot_class.count == 1
    assert "Sozin's Comet" in slot_class.candidates
    assert managym.HiddenSlotClass.from_dict(slot_class.to_dict()) == slot_class

    evidence = deck_evidence(engine, _history(engine, 0), deck_belief.format)
    [slot] = evidence.hidden_slots
    assert (slot.kind, slot.candidates, slot.count) == (
        "foretold",
        ("Sozin's Comet",),
        1,
    )
    assert "Sozin's Comet" not in evidence.known_main

    batch = deck_belief.sample(evidence, count=4, seed=1)
    assert all("Sozin's Comet" in sample.deck.main for sample in batch.samples)
    result = hypothesized_worlds(engine, batch, deck_belief.format, seed=0)
    assert len(result.worlds) == 4
    assert result.infeasible == result.exhausted == 0

    model = RecordingHandModel()
    with_hands = hypothesized_worlds(
        engine,
        batch,
        deck_belief.format,
        seed=0,
        hands=LearnedHandBelief(model),
    )
    assert with_hands.native_worlds == 4
    assert not model.observations

    # A deck with only the public cards and basic lands cannot fill the Foretell slot.
    main = dict(evidence.known_main)
    main["Mountain"] = main.get("Mountain", 0) + evidence.remaining_main
    unsupported = managym.Deck(main, dict(evidence.known_sideboard))
    unconditioned = replace(
        batch,
        evidence=replace(evidence, hidden_slots=()),
        samples=(DeckSample(unsupported),) * len(batch.samples),
    )
    with pytest.raises(EmptyDeckSupport) as rejected:
        hypothesized_worlds(engine, unconditioned, deck_belief.format, seed=0)
    assert (rejected.value.infeasible, rejected.value.exhausted) == (4, 0)


def _carryover_root(
    decklists: DecklistDisclosure, *, revealed: bool = False, favor: bool = False
) -> managym.Env:
    from managym import _managym

    fight = dict(json.loads(_managym._pitfight_presets()))["carryover"]
    upgrade = fight["builds"][1]["upgrades"][0]
    upgrade["revealed"] = revealed
    if favor:
        upgrade.update(kind="bragos_favor", chosen_name="Mantis Rider")
    players, format_json = _managym._pitfight_format(json.dumps(fight))
    setup = managym.GameSetup(players, decklists=decklists)
    object.__setattr__(setup, "_format_json", format_json)
    engine = managym.Env(seed=7)
    engine.reset(setup)
    assert engine.current_agent_index() == 0
    return engine


_HIDDEN_COMMAND = "^cannot sample while an opponent has a hidden command-zone card$"


def test_hidden_command_search_preserves_viewer_evidence() -> None:
    from manabot.backends.torch.belief import PhysicalDistribution
    from manabot.sim.search.puct import determinized_puct
    from manabot.sim.search.sampling import PhysicalHandSampler
    from managym.possible_worlds import PossibleWorldError, PossibleWorldSpace

    roots = [_carryover_root("open", favor=favor) for favor in (False, True)]
    assert roots[0].state_digest() != roots[1].state_digest()
    assert _history(roots[0], 0) == _history(roots[1], 0)
    for frames in (False, True):
        space = PolicySpace(card_frames=frames)
        a, b = (space.encode(root).inputs[0] for root in roots)
        assert a.batch.handle.tables() == b.batch.handle.tables()

    sampler = PhysicalHandSampler(PhysicalDistribution())
    for engine in roots:
        digest = engine.state_digest()
        with pytest.raises(managym.AgentError, match=_HIDDEN_COMMAND):
            determinized_puct(engine, simulations=1, worlds=1, seed=42, max_steps=4)
        with pytest.raises(managym.AgentError, match=_HIDDEN_COMMAND):
            engine.flat_mc_scores(1, 1, 42, max_steps=4)
        with pytest.raises(managym.AgentError, match=_HIDDEN_COMMAND):
            engine.rollout_pool(1, 1, 42, max_steps=4)
        with pytest.raises(managym.AgentError, match=_HIDDEN_COMMAND):
            engine.snapshot().restore(managym.RestoreOptions.determinize(0, 42))
        with pytest.raises(managym.AgentError, match=_HIDDEN_COMMAND):
            sampler.prepare(engine, _history(engine, 0))
        with pytest.raises(PossibleWorldError, match=_HIDDEN_COMMAND) as exc:
            PossibleWorldSpace.from_engine(engine, 0)
        assert isinstance(exc.value.__cause__, managym.AgentError)
        assert engine.state_digest() == digest

    public = _carryover_root("open", revealed=True)
    result = determinized_puct(public, simulations=1, worlds=1, seed=42, max_steps=4)
    assert result.visit_counts.sum() == 1
    PossibleWorldSpace.from_engine(public, 0)
    sampler.prepare(public, _history(public, 0))


def test_hidden_command_blocks_closed_deck_search_until_revealed() -> None:
    belief = UniformDeckBelief(managym.format.Limited(cards=["Forest"]))

    def scores(engine: managym.Env) -> tuple[float, ...]:
        return closed_flat_mc_scores(
            engine,
            belief,
            _history(engine, 0),
            decks=1,
            rollouts=1,
            seed=42,
            max_steps=4,
        ).scores

    for favor in (False, True):
        engine = _carryover_root("closed", favor=favor)
        with pytest.raises(managym.AgentError, match=_HIDDEN_COMMAND):
            scores(engine)
    public = _carryover_root("closed", revealed=True)
    assert len(scores(public)) == public.action_count()
