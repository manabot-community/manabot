"""Exercise closed-deck search targets through real native games and Adam."""

from contextlib import closing, nullcontext
from copy import deepcopy
from dataclasses import replace
from functools import partial
from itertools import islice
from math import ceil
from pathlib import Path
from unittest.mock import Mock, patch

from etude.stopping import Stopped
from etude.train.state import read_state
import numpy as np
import pytest
import torch

from manabot.backends.torch.arrays import on_device
from manabot.backends.torch.checkpoint import load_policy
from manabot.backends.torch.policy import Policy, fixed_inference
from manabot.backends.torch.rl import NumericalError
from manabot.env.decision_settings import DecisionSettings
from manabot.env.match import Match
from manabot.infra.profiler import Profiler
from manabot.policy.checkpoint import read_safetensors
from manabot.policy.config import Encoder, PolicyConfig
from manabot.policy.rows import (
    PolicyRow,
    PolicyRows,
    PolicySpace,
    ReadFailure,
    step_buffers,
)
from manabot.recipes.builders import gray_ogre_match
from manabot.sim.search.decision_bucket import classify_decision
from manabot.training.learning import DampedPolicyLearning
from manabot.training.loops import search_exit as exit_loop, self_play as play_loop
from manabot.training.loops.self_play import (
    CLOCKS,
    Counts,
    FreshRun,
    SelfPlay,
    create,
    device_settings,
    self_play,
    write_milestone,
)
from manabot.training.state.game_errors import (
    GameAttempt,
    GameErrorPolicy,
    GameErrorState,
    UnreadableAttempt,
    settle,
)
from manabot.training.state.training_setup import admitted_setup
from manabot.training.updates.search_target import (
    AnchorTarget,
    SearchScores,
    SearchTarget,
    SearchTargetLearning,
    cross_fitted_value,
    distillation_policy,
    held_out_q_gain,
    partition_search_targets,
    search_policy,
    search_target_loss,
    search_target_quality,
    update_search_target_iteration,
)
from manabot.verify.text_observation import keep_opening_hands
import managym
from managym.decision import DecisionFrame
from managym.search import Root, physical_search_worlds
from tests.fixtures.training_records import recording


def settings(
    *,
    warmup_transitions: int = 0,
    card_frames: bool = False,
    encoder: Encoder = "transformer",
) -> exit_loop.SearchExit:
    base = SelfPlay(
        match=gray_ogre_match().model_copy(update={"decklists": "closed"}),
        policy=PolicyConfig(16, 2, depth=1, encoder=encoder, card_frames=card_frames),
        learning=DampedPolicyLearning(
            gradient="damped_policy",
            ema=None,
            minibatch_rows=4,
            learning_rate_min=5e-5,
            learning_rate_max=5e-5,
            warmup_transitions=warmup_transitions,
        ),
        game_errors=GameErrorPolicy(recover_capacity=True),
        checkpoint_learner=False,
        checkpoint_every=1,
        streams=2,
        transitions=1,
    )
    return exit_loop.SearchExit(
        self_play=base,
        teacher=exit_loop.SearchTeacher(rollouts=4, depth=2),
        target_learning=SearchTargetLearning(epochs=1),
        batch_roots=6,
        search_streams=2,
    )


def test_mana_payment_is_gated_before_world_sampling() -> None:
    teacher = exit_loop.SearchTeacher(
        worlds=3, depth=2, turn_horizon=1, gate="no_mana_payment"
    )
    ex = settings().model_copy(update={"teacher": teacher})
    base = ex.self_play
    deck = {"Mountain": 16, "Forest": 16, "Gray Ogre": 16}
    setup = managym.GameSetup(
        [managym.PlayerConfig(name, deck) for name in ("a", "b")], decklists="closed"
    )
    engine = managym.Env(seed=42)
    engine.reset(setup)
    opening = engine.snapshot()
    engine.step(0)
    engine.step(0)
    viewer = engine.current_agent_index()
    assert viewer is not None
    engine.scenario_clear_hand(viewer)
    engine.scenario_force_card_in_hand(viewer, "Gray Ogre")
    for land in ("Mountain", "Mountain", "Forest", "Forest"):
        engine.scenario_force_battlefield(viewer, land)
    ready = engine.scenario_refresh()
    cast = next(
        i
        for i, action in enumerate(ready.action_space.actions)
        if action.action_type == managym.ActionEnum.PRIORITY_CAST_SPELL
    )
    engine.step(cast)
    payment = engine.decision_observation()
    assert classify_decision(payment).decision_kind == "mana_payment"
    assert len(payment.action_space.actions) >= 2

    space = PolicySpace(base.decisions)
    vector = managym.VectorEnv(2, threads=1)
    vector.set_step_outcomes(step_buffers(2))
    vector.reset_all_into_buffers(setup)
    vector.load_slots_into_buffers(
        [
            managym.SlotLoad.snapshot(0, engine.snapshot()),
            managym.SlotLoad.snapshot(1, opening),
        ]
    )
    tracked = Mock(wraps=vector)
    profiler = Profiler()

    def uniform_logits(
        batch: PolicyRows,
    ) -> tuple[np.ndarray, np.ndarray]:
        logits = np.zeros((len(batch), batch.action_capacity))
        return logits, np.zeros(len(batch))

    seed = 17
    selected = exit_loop.select_search_roots(
        ex,
        tracked,
        [True, True],
        space,
        uniform_logits,
        np.random.default_rng(seed),
        profiler,
    )
    assert selected.gate_skipped == 1 and selected.contested == 2
    [decision] = selected.roots
    assert decision.slot == 1
    assert decision.bucket is not None and decision.bucket.turn_number == 0
    raw = np.full(
        len(payment.action_space.actions), 1 / len(payment.action_space.actions)
    )
    assert selected.actions[0] == np.random.default_rng(seed).choice(len(raw), p=raw)
    [drawn] = exit_loop.determinize_search_roots(
        tracked,
        [exit_loop.GameTrace(setup, 42) for _ in range(2)],
        selected.roots,
        teacher.world_count,
        profiler,
        lambda: None,
    )
    assert len(drawn.root.worlds) == 3
    tracked.decision_observations.assert_called_once_with([True, True])
    [(slot, _, _)] = tracked._sample_closed_deck_worlds.call_args.args[0]
    assert slot == 1
    tracked.snapshot_slots.assert_not_called()


def test_default_teacher_sees_the_reply_without_seeing_the_hidden_deck() -> None:
    teacher = exit_loop.SearchTeacher()
    assert teacher.turn_horizon == 2 and teacher.depth == 96
    ex = settings().model_copy(update={"teacher": teacher})
    roster = [
        managym.Deck({land: 40}).player() for land in ("Forest", "Mountain", "Swamp")
    ]
    vector = managym.VectorEnv(2, threads=2)
    vector.set_step_outcomes(step_buffers(2))
    vector.set_training_decks(roster, distinct=True)
    # Seed 3 deals Forest to seat zero. Hold that draw and the shuffle fixed
    # while substituting the other possible opponent in the second slot.
    vector.reset_each_into_buffers(
        [managym.GameSetup(roster[:2], decklists="closed")] * 2, seeds=[3, 3]
    )
    assert vector.current_player_configs()[0][0].deck == roster[0].deck
    games = []
    for opponent in roster[1:]:
        game = managym.Env(seed=3)
        opening, _ = game.reset(
            managym.GameSetup([roster[0], opponent], decklists="closed")
        )
        keep_opening_hands(game, opening)
        games.append(game)
    left, right = games
    assert left.hand_snapshot(1).cards != right.hand_snapshot(1).cards
    assert left.semantic_observation_json(0) == right.semantic_observation_json(0)
    vector.load_slots_into_buffers(
        [managym.SlotLoad.snapshot(i, game.snapshot()) for i, game in enumerate(games)]
    )
    profiler = Profiler()
    with device_settings(ex.self_play):
        learner, _ = create(ex.self_play, seed=17)
        space = learner.agent.observation_space
        with closing(
            fixed_inference(learner.agent, learner.device, learner.precision)
        ) as inference:
            evaluate = partial(
                exit_loop.evaluate_search_batch, learner, inference, profiler
            )
            selected = exit_loop.select_search_roots(
                ex,
                vector,
                [True, True],
                space,
                evaluate,
                np.random.default_rng(17),
                profiler,
            )
            first, second = selected.roots
            assert first.bucket is not None and first.bucket.turn_number == 1
            roots = exit_loop.determinize_search_roots(
                vector,
                [],
                [first, replace(second, seed=first.seed)],
                teacher.world_count,
                profiler,
                lambda: None,
            )
            a, b = roots
            assert [w.state_digest for w in a.root.worlds] == [
                w.state_digest for w in b.root.worlds
            ]
            scores = exit_loop.score_search_roots(
                ex.self_play, teacher, roots, evaluate, space, profiler, lambda: None
            )
    np.testing.assert_array_equal(scores[0].values, scores[1].values)
    for score in scores:
        assert not score.terminal.any()
        assert (score.leaf_turns == 3).all()
        assert (score.commands < teacher.depth).all()


def test_native_sampling_matches_python_on_overflow_and_fallback() -> None:
    deck = {"Mountain": 16, "Forest": 16, "Gray Ogre": 16}
    setup = managym.GameSetup(
        [managym.PlayerConfig(name, deck) for name in ("a", "b")], decklists="closed"
    )
    engine = managym.Env(seed=42)
    engine.reset(setup)
    opening = engine.snapshot()
    engine.step(0)
    engine.step(0)
    viewer = engine.current_agent_index()
    assert viewer is not None
    engine.scenario_clear_hand(viewer)
    for card in ("Forest", "Gray Ogre"):
        engine.scenario_force_card_in_hand(viewer, card)
    for land in ("Mountain", "Mountain", "Forest"):
        engine.scenario_force_battlefield(viewer, land)
    engine.scenario_refresh()
    rich = engine.snapshot()
    space = PolicySpace(DecisionSettings(max_actions=2, action_overflow="first-legal"))
    vector = managym.VectorEnv(6, threads=2)
    vector.set_step_outcomes(step_buffers(6))
    # Slot 4's configured fixed matchup cannot explain the loaded snapshot.
    setups = [setup] * 6
    setups[4] = managym.GameSetup(
        [managym.PlayerConfig(name, {"Forest": 40}) for name in ("a", "b")],
        decklists="closed",
    )
    vector.reset_each_into_buffers(setups)
    vector.load_slots_into_buffers(
        [
            managym.SlotLoad.snapshot(slot, root)
            for slot, root in ((5, rich), (4, opening), (1, opening))
        ]
    )
    digests = vector.state_digests()
    assert engine.action_count() > 2
    batch = space.read(vector, [True] * 6, "first-legal")
    assert batch.action_counts[5] == 2
    selected = [
        exit_loop.SelectedRoot(
            slot,
            batch.inputs[slot],
            [0, 1],
            np.full(2, 0.5),
            0,
            71 + row,
            None,
            slot == 5,
        )
        for row, slot in enumerate((5, 4, 1))
    ]

    drawn = exit_loop.determinize_search_roots(
        vector, [], selected, lambda count: 3, Profiler(), lambda: None
    )
    assert [sample.decision.slot for sample in drawn] == [5, 1]
    for sample, snapshot in zip(drawn, (rich, opening), strict=True):
        env = snapshot.restore()
        seed = sample.decision.seed
        actor = env.current_agent_index()
        assert actor is not None
        hidden = env.hypothesize_decklist(
            env.known_decklist(actor), setup[1 - actor].deck, seed
        )
        frame = DecisionFrame.from_json(hidden.semantic_decision_frame_json())
        worlds = physical_search_worlds(
            hidden,
            frame,
            hidden.semantic_viewer_state_hash(actor),
            seed=seed,
            check=lambda: None,
        )
        expected = Root.from_physical_worlds(actor, list(islice(worlds, 3)), [0, 1])
        assert sample.root.rollout_seeds == expected.rollout_seeds
        assert sample.root.viewer == expected.viewer
        assert sample.root.weights == expected.weights
        assert [world.state_digest for world in sample.root.worlds] == [
            world.state_digest for world in expected.worlds
        ]
    assert vector.state_digests() == digests
    with pytest.raises(managym.AgentError, match="invalid or duplicate slot"):
        vector._sample_closed_deck_worlds([(6, 0, [1, 2])])
    with pytest.raises(managym.AgentError, match="reset"):
        managym.VectorEnv(1)._sample_closed_deck_worlds([(0, 0, [1, 2])])


def test_search_forward_validates_unclipped_scores_in_one_readback(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    logits = torch.tensor([[0, 1, float("nan")], [1, float("-inf"), float("inf")]])
    scores = torch.tensor([2.0, -3.0])
    learner = Mock()
    learner.forward_precision.return_value = nullcontext()
    inference = Mock()
    inference.policy.words.weight.device = torch.device("cpu")
    inputs = Mock(legal=torch.tensor([[True, True, False], [True, False, False]]))
    monkeypatch.setattr(exit_loop, "on_device", lambda *_: inputs)
    inference.forward_distribution.return_value = logits, scores[:, None]
    batch = Mock(spec=PolicyRows, action_counts=np.array([2, 1]))
    readback = Mock(wraps=exit_loop.to_numpy)
    monkeypatch.setattr(exit_loop, "to_numpy", readback)

    policy, value = exit_loop.evaluate_search_batch(
        learner, inference, Profiler(), batch
    )
    readback.assert_called_once()
    np.testing.assert_array_equal(
        policy, logits.masked_fill(~inputs.legal, -torch.inf).numpy()
    )
    np.testing.assert_array_equal(value, [1.0, -1.0])
    _, raw = exit_loop.evaluate_search_batch(
        learner, inference, Profiler(), batch, clip_value=False
    )
    np.testing.assert_array_equal(raw, [2.0, -3.0])

    for legal_logit, score, failed in (
        (1, float("inf"), [False, True]),
        (float("-inf"), -3, [True, False]),
    ):
        logits[0, 1] = legal_logit
        scores[1] = score
        readback.reset_mock()
        with pytest.raises(NumericalError, match="nonfinite_search_forward") as exc:
            exit_loop.evaluate_search_batch(learner, inference, Profiler(), batch)
        readback.assert_called_once()
        assert exc.value.tensors["failed"].tolist() == failed
        assert exc.value.tensors["value"].tolist() == [2.0, score]
        assert exc.value.tensors["logits"][0, 1] == legal_logit


def test_zero_label_generation_finishes_without_adam_or_ema(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    ex = settings().model_copy(
        update={"teacher": exit_loop.SearchTeacher(prior_floor=1)}
    )
    for name in (
        "update_search_target_iteration",
        "update_ema",
        "search_target_quality",
    ):
        monkeypatch.setattr(exit_loop, name, Mock(side_effect=AssertionError(name)))
    check = Mock()

    def bounded() -> None:
        check()
        assert check.call_count < 200, "empty streams should drain their initial games"

    counts = Counts()
    with device_settings(ex.self_play):
        learner, _ = create(ex.self_play, seed=17)
        row, errors = exit_loop.search_exit_step(
            ex,
            learner,
            Mock(),
            counts,
            np.random.default_rng(12),
            seed=4,
            check=bounded,
            game_errors=GameErrorState(),
            label_entropy_betas=(0.02,),
        )
    assert counts.updates == 1 and counts.training_seconds > 0
    assert (
        counts.learner_transitions
        == counts.optimizer_updates
        == counts.optimizer_exposures
        == 0
    )
    assert errors.completed == row["exit/games"] == ex.search_streams
    assert row["exit/roots"] == row["exit/searched"] == 0
    assert row["exit/depth_capped_fraction"] == 0
    assert not any(key.startswith(("labels/", "exit/loss")) for key in row)


def test_search_exit_blends_ema_on_the_forked_ema_clock(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    base = settings()
    ex = base.model_copy(
        update={
            "target_learning": SearchTargetLearning(epochs=1, min_q_gain=None),
            "self_play": base.self_play.model_copy(
                update={
                    "learning": base.self_play.learning.model_copy(update={"ema": 0.99})
                }
            ),
        }
    )
    decays: list[float] = []
    update_ema = exit_loop.update_ema
    monkeypatch.setattr(
        exit_loop,
        "update_ema",
        lambda ema, agent, decay: (decays.append(decay), update_ema(ema, agent, decay))[
            1
        ],
    )
    error_policy = ex.self_play.game_errors
    assert error_policy is not None

    def record_attempt(state: GameErrorState, attempt: GameAttempt) -> GameErrorState:
        next_state = settle(state, attempt, error_policy)
        assert next_state.attempted <= ex.search_streams, (
            "fixture should finish its quota and drain"
        )
        return next_state

    counts = Counts(ema_update_offset=1000)
    with device_settings(ex.self_play):
        learner, ema = create(ex.self_play, seed=17)
        row, _ = exit_loop.search_exit_step(
            ex,
            learner,
            ema,
            counts,
            np.random.default_rng(79101),
            seed=4,
            check=lambda: None,
            game_errors=GameErrorState(),
            record_attempt=record_attempt,
        )
    assert row["exit/games"] == ex.search_streams
    assert decays == [0.99]
    assert counts.updates == 1 and counts.ema_updates() == 1001


def test_real_closed_deck_rollouts_learn_and_reopen(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    ex = settings()
    base = ex.self_play
    rng = np.random.default_rng(79101)
    rollout_values = exit_loop.rollout_values
    determinize = exit_loop.determinize_search_roots
    calls: list[int] = []
    attempted = 0
    attempts: list[GameAttempt] = []
    error_policy = base.game_errors
    assert error_policy is not None

    def record_attempt(state: GameErrorState, attempt: GameAttempt) -> GameErrorState:
        attempts.append(attempt)
        assert len(attempts) <= ex.search_streams, (
            "fixture should finish its quota and drain"
        )
        return settle(state, attempt, error_policy)

    def sometimes_unavailable(vector, *args, **kwargs):
        def sample(requests):
            nonlocal attempted
            results = vector._sample_closed_deck_worlds(requests)
            if not attempted:
                results[0] = None
            attempted += len(results)
            return results

        tracked = Mock(wraps=vector)
        tracked._sample_closed_deck_worlds.side_effect = sample
        return determinize(tracked, *args, **kwargs)

    def inspect_rollouts(roots, evaluate, layout, **kwargs):
        calls.append(len(roots))
        for root in roots:
            assert len(root.worlds) == 2
            for world in root.worlds:
                assert world.restore().decision_observation().decklists_closed

        return rollout_values(roots, evaluate, layout, **kwargs)

    monkeypatch.setattr(exit_loop, "determinize_search_roots", sometimes_unavailable)
    monkeypatch.setattr(exit_loop, "rollout_values", inspect_rollouts)
    with device_settings(base):
        learner, ema = create(base, seed=17)
        assert isinstance(learner.agent, Policy)
        collection = exit_loop.collect_search_targets(
            ex,
            learner,
            rng,
            seed=4,
            check=lambda: None,
            record_attempt=record_attempt,
        )
        assert max(calls) == 2
        assert collection.fallbacks == 1
        assert 0 < collection.depth_capped_fraction <= 1
        assert attempted == collection.searched + 1
        assert collection.games == 2
        assert collection.game_errors.completed == 2
        targets = collection.targets
        assert ex.batch_roots is not None
        assert len(targets) == collection.searched > ex.batch_roots
        # Both games start together: the decision index of the Nth root is
        # the wave where the quota was crossed, regardless of settlement order.
        quota_wave = sorted(t.decision_index for t in targets)[ex.batch_roots - 1]
        assert all(
            t.outcome in (-1, 0, 1) and t.played_action in t.actions for t in targets
        )
        assert all(t.values.shape == (2, len(t.actions)) for t in targets)
        assert all(np.isfinite(t.raw_value) for t in targets)
        cursor = 0
        positions = []
        for attempt in attempts:
            env = managym.Env(seed=attempt.seed)
            env.reset(Match(attempt.matchup).to_rust())
            game_targets = targets[cursor : cursor + attempt.valid_samples]
            by_decision = {target.decision_index: target for target in game_targets}
            for index, action in enumerate(attempt.actions):
                if index in by_decision:
                    assert env.decision_observation().decklists_closed
                    row = by_decision[index].observation
                    expected = learner.agent.observation_space.encode(env).inputs[0]
                    np.testing.assert_array_equal(
                        row.action_metadata, expected.action_metadata
                    )
                    assert row.viewer == expected.viewer
                assert isinstance(action, int)
                _, _, terminated, truncated, info = env.step(action)
                assert not truncated
            assert terminated
            winner = info.get("winner_index")
            assert any(target.decision_index > quota_wave for target in game_targets)
            for target in game_targets:
                assert attempt.actions[target.decision_index] == target.played_action
                positions.append(target.decision_index / len(attempt.actions))
                assert target.outcome == (
                    0 if winner is None else 1 if winner == target.viewer else -1
                )
            cursor += attempt.valid_samples
        assert cursor == len(targets)
        assert collection.root_position_sum == pytest.approx(sum(positions))
        agent = learner.agent
        assert agent.training
        batch = PolicyRows(
            tuple(t.observation for t in targets),
            agent.observation_space.settings.max_actions,
        )
        prepared = on_device(agent.prepare(batch), learner.device)
        with torch.no_grad(), closing(agent.open_inference()) as inference:
            collected_logits, collected_value = inference.forward_distribution(
                on_device(agent.prepare(batch, inference=True), learner.device)
            )
            learned_logits, learned_value = agent.forward_distribution(prepared)
        torch.testing.assert_close(collected_logits, learned_logits)
        torch.testing.assert_close(collected_value, learned_value)

        def update(learning):
            return update_search_target_iteration(
                learner,
                targets,
                learning,
                rng,
                learning_rate=5e-5,
                max_grad_norm=0.267,
                minibatch_rows=4,
            )

        first = update(ex.target_learning)
        assert first["optimizer_steps"] == ceil(len(targets) / 4)
        assert first["value_mse"] > 0
        path = write_milestone(
            base,
            FreshRun(tmp_path, 17),
            learner,
            ema,
            Counts(updates=1),
            setup=admitted_setup(base, agent, None),
        )
        load_policy(path)


@pytest.mark.parametrize(
    ("card_frames", "encoder"), [(False, "transformer"), (True, "gru")]
)
def test_rollouts_distill_under_graph_budgets(
    tmp_path: Path, card_frames: bool, encoder: Encoder
) -> None:
    ex = settings(card_frames=card_frames, encoder=encoder)
    ex = ex.model_copy(
        update={
            "teacher": exit_loop.SearchTeacher(
                rollouts=4, depth=4, turn_horizon=1, gate="no_mana_payment"
            )
        }
    )
    base = ex.self_play
    with device_settings(base):
        learner, ema = create(base, seed=17)
        assert isinstance(learner.agent, Policy)
        collection = exit_loop.collect_search_targets(
            ex, learner, np.random.default_rng(79101), seed=4, check=lambda: None
        )
        targets = collection.targets
        assert targets and collection.searched == len(targets)
        assert collection.game_errors.completed == collection.games == 2
        for target in targets:
            row = target.observation
            assert isinstance(row, PolicyRow)
            assert row.viewer == target.viewer
            assert row.card_frames == card_frames
            assert row.action_count == len(target.prior)
            assert target.outcome in (-1, 0, 1)

        initial = deepcopy(learner.agent.state_dict())

        def update() -> tuple[dict[str, float | int], dict[str, torch.Tensor], int]:
            learner.agent.load_state_dict(initial)
            learner.optimizer.state.clear()
            accumulate = Mock(wraps=learner.accumulate)
            with patch.object(learner, "accumulate", accumulate):
                metrics = update_search_target_iteration(
                    learner,
                    targets,
                    ex.target_learning,
                    np.random.default_rng(3),
                    learning_rate=5e-5,
                    max_grad_norm=0.267,
                    minibatch_rows=4,
                )
            gradients = {
                name: param.grad.clone()
                for name, param in learner.agent.named_parameters()
                if param.grad is not None
            }
            return metrics, gradients, accumulate.call_count

        whole, whole_grads, accumulated = update()
        assert accumulated == 0
        # A one-node budget runs every row alone and accumulates one step.
        learner.execution_nodes = 1
        split, split_grads, accumulated = update()
        # A trailing one-row minibatch fits the budget and steps directly.
        assert accumulated == len(targets) - (len(targets) % 4 == 1)
        for name in ("loss", "policy_ce", "value_mse"):
            assert split[name] == pytest.approx(whole[name], rel=1e-5)
        assert split["optimizer_steps"] == ceil(len(targets) / 4)
        torch.testing.assert_close(split_grads, whole_grads, rtol=1e-3, atol=1e-5)
        # Card rules and the board both receive gradients.
        for prefix in ("words", "blocks", "score", "value"):
            assert any(
                name.startswith(prefix) and grad.any()
                for name, grad in split_grads.items()
            ), prefix

        path = write_milestone(
            base,
            FreshRun(tmp_path, 17),
            learner,
            ema,
            Counts(updates=1),
            setup=admitted_setup(base, learner.agent, None),
        )
        load_policy(path)


def test_unreadable_decision_settles_its_game(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    ex = settings()
    base = ex.self_play.model_copy(
        update={
            "game_errors": GameErrorPolicy(
                recover_capacity=True, unreadable_threshold=0.5
            )
        }
    )
    ex = ex.model_copy(update={"self_play": base})
    read_slots = PolicySpace.read_slots
    refused = False

    def refuse_first(self, vector, live, action_overflow):
        nonlocal refused
        rows, failures = read_slots(self, vector, live, action_overflow)
        if refused:
            return rows, failures
        refused = True
        return rows.select(slice(1, None)), {
            0: ReadFailure("fixture", "unreadable fixture")
        }

    monkeypatch.setattr(PolicySpace, "read_slots", refuse_first)
    attempts: list[GameAttempt] = []

    def record_attempt(state: GameErrorState, attempt: GameAttempt) -> GameErrorState:
        attempts.append(attempt)
        assert base.game_errors is not None
        return settle(state, attempt, base.game_errors)

    with device_settings(base):
        learner, _ = create(base, seed=17)
        collection = exit_loop.collect_search_targets(
            ex,
            learner,
            np.random.default_rng(79101),
            seed=4,
            check=lambda: None,
            record_attempt=record_attempt,
        )
    failed, *completed = attempts
    assert isinstance(failed, UnreadableAttempt)
    assert (failed.stream, failed.outcome, failed.unreadable_site) == (
        0,
        "unreadable",
        "fixture",
    )
    assert failed.scene_settings is not None
    assert [attempt.outcome for attempt in completed] == ["completed"]
    assert collection.games == 1 and collection.targets


def test_disagreement_requires_reproducible_gain_on_disjoint_worlds() -> None:
    learning = SearchTargetLearning()
    assert learning.min_q_gain == 0.02

    def root(gaps: np.ndarray) -> SearchTarget:
        return SearchTarget(
            prior=np.array([0.50, 0.01, 0.49]),
            actions=[2, 0],
            values=np.column_stack((gaps, np.zeros_like(gaps))),
            raw_value=0.0,
            observation=Mock(spec=PolicyRow),
            viewer=1,
            played_action=2,
            decision_index=3,
            outcome=-1,
        )

    # Unequal halves distinguish the symmetric estimate from the pooled gain.
    clear = root(np.array([0.01, 0.01, 0.04]))
    threshold = root(np.full(4, 0.02))
    unstable = root(np.array([0.2, 0.2, -0.01, -0.01]))
    agreed = root(np.full(4, -0.5))
    targets = [clear, threshold, unstable, agreed]
    retained, gated = partition_search_targets(targets, learning)
    assert retained == [clear]
    assert [a.observation for a in gated] == [t.observation for t in targets[1:]]
    for anchor, source in zip(gated, targets[1:], strict=True):
        assert anchor.prior is source.prior
        assert anchor.outcome == source.outcome
    assert partition_search_targets(targets, SearchTargetLearning(min_q_gain=None)) == (
        targets,
        [],
    )
    quality = search_target_quality(
        [clear], target_beta=learning.target_beta, entropy_betas=()
    )
    assert quality["held_out_top_q_gain"] == pytest.approx(0.025)
    assert quality["reproducible_overrides"] == 1

    # A strong prior resists this gain under mirror descent, but argmax overrides it.
    strong = replace(clear, prior=np.array([0.9, 0.01, 0.09]))
    assert not partition_search_targets([strong], learning)[0]
    hard = SearchTargetLearning(target_shaping="argmax")
    assert partition_search_targets([strong], hard)[0] == [strong]
    assert search_target_quality(
        [strong],
        target_beta=hard.target_beta,
        shaping=hard.target_shaping,
        entropy_betas=(),
    )["held_out_top_q_gain"] == pytest.approx(0.025)

    # With 16 noisy paired gaps of sd .04 and zero true gain, the mean gap's
    # standard error is .01. Fewer than 4% should clear the two-SE threshold.
    rng = np.random.default_rng(23)
    noise = rng.normal(0, 0.04, size=(512, 16))
    null = [
        replace(clear, values=np.column_stack((gaps, np.zeros_like(gaps))))
        for gaps in noise
    ]
    passed, _ = partition_search_targets(null, learning)
    assert 0 < len(passed) / len(null) < 0.04


def test_sharper_contested_targets_preserve_unscored_mass_and_ties() -> None:
    learning = SearchTargetLearning()
    assert learning.target_beta == 0.05 and learning.target_shaping == "mirror"
    prior = np.array([0.5, 0.01, 0.49])
    q = np.array([0.0, 0.1])
    old = distillation_policy(prior, [0, 2], q, beta=0.1)
    sharp = distillation_policy(prior, [0, 2], q, beta=learning.target_beta)
    hard = distillation_policy(
        prior, [0, 2], q, beta=learning.target_beta, shaping="argmax"
    )
    np.testing.assert_allclose(hard, [0, 0.01, 0.99])
    tied = distillation_policy(prior, [0, 2], q * 0, beta=0.05, shaping="argmax")
    np.testing.assert_allclose(tied, prior)

    def entropy(policy):
        p = policy[policy > 0]
        return -p @ np.log(p)

    assert entropy(hard) < entropy(sharp) < entropy(old)


def test_label_quality_pairs_worlds_and_requires_both_halves_to_confirm() -> None:
    prior = np.array([0.65, 0.25, 0.10])
    actions = [0, 2]
    # Shared world difficulty varies much more than the gap. One genuine
    # override, one noise-sensitive override, and one decision that stays raw.
    difficulty = np.array([-0.6, 0.6, -0.5, 0.5])
    gaps = ([0.4] * 4, [0.6, 0.6, -0.1, -0.1], [0.0] * 4)
    targets = [
        SearchScores(
            prior,
            actions,
            np.column_stack((difficulty, difficulty + gap)),
            raw_value=-0.2,
        )
        for gap in gaps
    ]

    def measure(rows, teacher, *, target_beta=0.1):
        return search_target_quality(
            rows,
            alpha=teacher.alpha,
            target_beta=target_beta,
            entropy_betas=(0.02, 0.3),
        )

    teacher = exit_loop.SearchTeacher(beta=0.02)
    softer_actor = teacher.model_copy(update={"beta": 0.3})
    q = targets[0].values.mean(0)
    assert (
        search_policy(
            prior, actions, q, alpha=teacher.alpha, beta=teacher.beta
        ).argmax()
        == 1
    )
    assert (
        search_policy(
            prior, actions, q, alpha=softer_actor.alpha, beta=softer_actor.beta
        ).argmax()
        == 0
    )
    summary = measure(targets, teacher)
    assert measure(targets, softer_actor) == summary
    assert measure(targets, teacher, target_beta=0.3)["reproducible_overrides"] == 0
    assert summary["split_half_agreement"] == pytest.approx(2 / 3)
    assert summary["override_roots"] == 2
    assert summary["override_split_half_agreement"] == 0.5
    assert summary["reproducible_overrides"] == 1
    assert summary["kl_search_to_raw"] > 0
    assert summary["abs_value_delta"] > 0
    assert summary["median_top_two_gap_se"] == pytest.approx(0, abs=1e-12)
    assert summary["mean_top_two_gap_se"] > 0
    assert summary["held_out_q_gain"] > 0
    assert summary["held_out_top_q_gain"] > 0
    assert summary["mean_discarded_prior_mass"] == pytest.approx(0.25)
    assert summary["max_discarded_prior_mass"] == pytest.approx(0.25)
    noisy = measure(targets[1:2], teacher)
    assert noisy["median_top_two_gap_se"] == pytest.approx(np.std(gaps[1], ddof=1) / 2)
    assert noisy["entropy_beta_0.02"] < noisy["entropy_beta_0.3"]
    assert "override_split_half_agreement" not in measure(targets[2:], teacher)


def test_q_gain_uses_the_judge_horizon_and_compares_to_the_restricted_prior() -> None:
    prior = np.array([0.3, 0.5, 0.2])
    actions = [1, 2]
    fit = np.array([[-0.1, 0.5], [0.1, 0.3]])
    judge = np.array([[0.5, -0.1], [0.3, -0.3], [0.4, -0.2]])
    params = {"alpha": 0.02, "beta": 0.05}
    teacher = search_policy(prior, actions, fit.mean(0), **params)
    expected = (teacher - np.array([5 / 7, 2 / 7])) @ judge.mean(0)
    assert expected < 0  # what looks better at fit depth loses on the judge
    assert held_out_q_gain(prior, actions, fit, judge, **params) == pytest.approx(
        expected
    )


def test_target_temperature_changes_loss_without_recollecting() -> None:
    prior = np.array([0.7, 0.3])
    q = np.array([-0.1, 0.3])
    logits = torch.tensor([[2.0, -1.0, -torch.inf]], requires_grad=True)
    valid = torch.tensor([[True, True, False]])

    def objective(beta: float):
        target = search_policy(prior, [0, 1], q, alpha=0.02, beta=beta)
        policy = torch.tensor([[*target, 0.0]], dtype=torch.float32)
        return search_target_loss(
            logits,
            torch.zeros(1),
            valid,
            policy,
            None,
            None,
            SearchTargetLearning(),
        )[0]

    sharp, soft = objective(0.02), objective(0.3)
    assert sharp > soft
    sharp.backward()
    assert torch.isfinite(logits.grad).all()
    assert logits.grad[0, 2] == 0
    with torch.no_grad():
        logits[0, 0] = torch.nan
    with pytest.raises(NumericalError, match="nonfinite_legal_logits"):
        objective(0.02)


def test_unsearched_action_has_no_initial_distillation_gradient() -> None:
    prior = np.array([0.6, 0.395, 0.005])
    policy = distillation_policy(
        prior, [0, 1], np.array([-0.2, 0.2]), alpha=0.02, beta=0.1
    )
    assert policy.sum() == pytest.approx(1)
    assert policy[2] == prior[2]
    logits = torch.tensor(np.log(prior)[None, :], requires_grad=True)
    loss, _, _ = search_target_loss(
        logits,
        torch.zeros(1),
        torch.ones((1, 3), dtype=torch.bool),
        torch.from_numpy(policy[None, :]).float(),
        None,
        None,
        SearchTargetLearning(logit_z_loss=0, tau=0),
    )
    loss.backward()
    assert logits.grad[0, 0] > 0
    assert logits.grad[0, 1] < 0
    assert logits.grad[0, 2] == pytest.approx(0, abs=1e-8)


def test_cross_fit_does_not_reward_selecting_the_luckiest_action() -> None:
    rng = np.random.default_rng(10)
    prior = np.full(4, 0.25)
    actions = list(range(4))
    cross_fit, same_sample = [], []
    for scores in rng.choice([-1.0, 1.0], size=(512, 8, 4)):
        cross_fit.append(
            cross_fitted_value(prior, actions, scores, alpha=0.02, beta=0.02)
        )
        q = scores.mean(axis=0)
        same_sample.append(search_policy(prior, actions, q, alpha=0.02, beta=0.02) @ q)
    assert abs(np.mean(cross_fit)) < 0.05
    assert np.mean(same_sample) > 0.25


def test_canonical_rl_stops_and_publishes_on_active_time(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setenv("ETUDE_OUT", str(tmp_path / "out"))
    with recording(
        experiment="search_exit",
        run="pure_rl",
        seed=17,
        clocks=CLOCKS,
        directory=tmp_path / "track",
    ) as run:
        path = self_play(
            settings().self_play, run, updates=4, max_training_seconds=1e-9
        )
        assert run.at("updates") == 1
        assert run.at("training_seconds") > 1e-9
        assert run.at("learner_transitions") > 0
    assert path.name == "00000001-raw.safetensors"
    load_policy(path)
    saved = read_state(path.parents[1] / "state")
    assert saved is not None and saved.record.at["updates"] == 1


def test_active_time_checkpoints_compose_with_update_cadence_after_resume(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    base = settings().self_play.model_copy(update={"checkpoint_every": 4})
    scheduled = base.model_copy(update={"checkpoint_every_seconds": 10.0})
    elapsed = [4.0, 11.0, 12.0, 13.0, 20.0, 22.0]
    step = play_loop.step

    def use_fixture_clock(settings, learner, ema, collector, counts, rng, **kwargs):
        metrics = step(settings, learner, ema, collector, counts, rng, **kwargs)
        counts.training_seconds = elapsed[counts.updates - 1]
        return metrics

    monkeypatch.setattr(play_loop, "step", use_fixture_clock)
    monkeypatch.setenv("ETUDE_OUT", str(tmp_path / "out"))
    record = dict(
        experiment="search_exit",
        run="cadence",
        seed=17,
        clocks=CLOCKS,
        directory=tmp_path / "track",
    )
    with recording(**record) as run:
        self_play(base, run, updates=1)
    with recording(**record, resume=True) as run:
        self_play(scheduled, run, updates=len(elapsed))
        assert {
            ref.at["updates"]: ref.at["training_seconds"] for ref in run.checkpoints()
        } == {
            0: 0.0,
            1: 4.0,
            2: 11.0,
            4: 13.0,
            5: 20.0,
            6: 22.0,
        }


def test_hybrid_resume_replays_rl_and_search_with_one_adam(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    # Five decisions span two four-row minibatches.
    base = settings(warmup_transitions=5)
    ex = base.model_copy(
        update={
            "hybrid_rl_steps": 1,
            "target_learning": SearchTargetLearning(epochs=1, min_q_gain=None),
        }
    )
    rate = 5e-5
    exit_step = exit_loop.search_exit_step
    seen = []

    def check_warmup(settings, learner, ema, counts, rng, **kwargs):
        first = counts.updates == 0
        if not first:
            assert learner.optimizer.param_groups[0]["lr"] == rate
        step = learner.step
        rates = []

        def record_rate(*args, learning_rate, **kwargs):
            rates.append(learning_rate)
            return step(*args, learning_rate=learning_rate, **kwargs)

        weights = (
            [p.detach().clone() for p in learner.agent.parameters()] if first else []
        )
        with monkeypatch.context() as patch:
            patch.setattr(learner, "step", record_rate)
            row, errors = exit_step(settings, learner, ema, counts, rng, **kwargs)
        assert row["exit/value_mse"] > 0
        assert learner.agent.value[-1].weight.grad is not None
        assert rates[-1] == row["exit/learning_rate"] == rate
        if first:
            ramp = min(2, len(rates))
            assert rates == pytest.approx(
                [rate * min(1, index / ramp) for index in range(1, len(rates) + 1)]
            )
            assert any(
                not torch.equal(param, previous)
                for param, previous in zip(
                    learner.agent.parameters(), weights, strict=True
                )
            )
        else:
            assert all(lr == rate for lr in rates)
        seen.append(counts.updates)
        return row, errors

    monkeypatch.setattr(exit_loop, "search_exit_step", check_warmup)

    def attempt(name: str, updates: int, *, resume: bool = False, settings=ex):
        monkeypatch.setenv("ETUDE_OUT", str(tmp_path / name))
        with recording(
            experiment="search_exit",
            run=name,
            seed=17,
            clocks=CLOCKS,
            directory=tmp_path / "track",
            resume=resume,
            strict=True,
        ) as run:
            path = exit_loop.search_exit(settings, run, updates=updates)
        save = read_state(path.parents[1] / "state")
        assert save is not None
        return save

    uninterrupted = attempt("uninterrupted", 3)
    first = attempt("resumed", 1)
    assert ex.batch_roots is not None
    assert first.record.at["learner_transitions"] > ex.batch_roots
    with pytest.raises(ValueError, match="resumed ExIt settings differ"):
        attempt(
            "resumed",
            3,
            resume=True,
            settings=ex.model_copy(update={"hybrid_rl_steps": 2}),
        )
    resumed = attempt(
        "resumed", 3, resume=True, settings=ex.model_copy(update={"forward_rows": 2048})
    )
    assert resumed.record.at["updates"] == 3
    assert resumed.record.at["learner_transitions"] > 2 * ex.batch_roots
    assert seen == [1, 3, 1, 3]
    assert (
        resumed.record.at["training_seconds"] > first.record.at["training_seconds"] > 0
    )
    expected, _ = read_safetensors(uninterrupted.path / "learner.safetensors")
    actual, _ = read_safetensors(resumed.path / "learner.safetensors")
    assert actual.keys() == expected.keys()
    for name in actual:
        np.testing.assert_array_equal(actual[name], expected[name], err_msg=name)
    assert len(list((tmp_path / "resumed" / "game-attempts").glob("*.jsonl"))) == 2


def test_stop_during_search_keeps_previous_completed_save(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    ex = settings()
    monkeypatch.setenv("ETUDE_OUT", str(tmp_path / "out"))
    stop = tmp_path / "stop"
    monkeypatch.setenv("ETUDE_STOP_FILE", str(stop))
    collect = exit_loop.collect_search_targets
    calls = 0

    def interrupt(*args, check, **kwargs):
        nonlocal calls
        calls += 1
        if calls == 2:
            stop.touch()
        return collect(*args, check=check, **kwargs)

    monkeypatch.setattr(exit_loop, "collect_search_targets", interrupt)
    with (
        pytest.raises(Stopped),
        recording(
            experiment="search_exit",
            run="pure-exit",
            seed=17,
            clocks=CLOCKS,
            directory=tmp_path / "track",
            strict=True,
        ) as run,
    ):
        exit_loop.search_exit(ex, run, updates=3)
    assert calls == 2
    assert not (tmp_path / "out/policies/00000002-raw.safetensors").exists()
    saved = read_state(tmp_path / "out/state")
    assert saved is not None and saved.record.at["updates"] == 1
    roots = ex.batch_roots
    assert roots is not None
    assert saved.record.at["learner_transitions"] >= roots
    stop.unlink()
    with recording(
        experiment="search_exit",
        run="pure-exit",
        seed=17,
        clocks=CLOCKS,
        directory=tmp_path / "track",
        resume=True,
        strict=True,
    ) as run:
        path = exit_loop.search_exit(ex, run, updates=2)
        assert run.at("updates") == 2
        assert (
            run.at("learner_transitions")
            >= saved.record.at["learner_transitions"] + roots
        )
        assert run.at("training_seconds") > saved.record.at["training_seconds"]
    load_policy(path)


def test_distillation_defaults_to_pure_mirror_descent_without_entropy_drift() -> None:
    defaults = SearchTargetLearning()
    assert defaults.target_alpha == 0.0
    assert defaults.outcome_blend == 1.0

    prior = np.array([0.97, 0.01, 0.01, 0.01])
    actions = [0, 1, 2, 3]
    flat = distillation_policy(prior, actions, np.zeros(4), beta=0.1)
    np.testing.assert_allclose(flat, prior, atol=1e-12)

    q = np.array([0.01, 0.0, 0.0, 0.0])
    pure = prior.copy()
    softened = prior.copy()
    for _ in range(100):
        pure = distillation_policy(pure, actions, q, beta=0.1)
        softened = distillation_policy(softened, actions, q, alpha=0.02, beta=0.1)
    assert pure[0] > 0.99
    assert softened[0] < 0.40


def _override(target: SearchTarget) -> SearchTarget:
    scores = np.zeros_like(target.values)
    prior_top = target.prior[target.actions].argmax()
    scores[:, (prior_top + 1) % len(target.actions)] = 0.5
    return replace(target, values=scores)


def test_auxiliary_generations_refill_without_stepping_and_resume_cold(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    fixture = settings(warmup_transitions=8)
    base = fixture.self_play
    aux = exit_loop.AuxDistillation(capacity=3)
    with pytest.raises(ValueError, match="hybrid_rl_steps"):
        exit_loop.SearchExit(
            self_play=base, teacher=fixture.teacher, aux_distillation=aux
        )
    ex = exit_loop.SearchExit(
        self_play=base.model_copy(
            update={
                "batch_closure": "exact-quota",
                "transitions": 2,
                "learning": base.learning.model_copy(
                    update={
                        "ema": 0.99,
                        "advantage_quantile": 0,
                        "min_advantage": 0,
                    }
                ),
            }
        ),
        teacher=fixture.teacher,
        search_streams=2,
        batch_roots=6,
        hybrid_rl_steps=2,
        aux_distillation=aux,
    )
    collect = exit_loop.collect_search_targets

    def scored(*args, **kwargs):
        collection = collect(*args, **kwargs)
        assert not collection.anchors
        roots = collection.targets
        return replace(
            collection,
            targets=[
                _override(roots[0]),
                _override(roots[1]),
                replace(roots[2], values=np.zeros_like(roots[2].values)),
            ],
        )

    monkeypatch.setattr(exit_loop, "collect_search_targets", scored)
    monkeypatch.setenv("ETUDE_OUT", str(tmp_path / "out"))
    rows = []

    def train(config, updates, *, resume=False):
        with (
            recording(
                experiment="search_exit",
                run="aux",
                seed=17,
                clocks=CLOCKS,
                directory=tmp_path / "track",
                resume=resume,
                strict=True,
            ) as run,
            patch.object(run, "log", wraps=run.log) as log,
        ):
            path = exit_loop.search_exit(config, run, updates=updates)
            rows.extend(
                call.args[0]
                for call in log.call_args_list
                if call.args and "aux_buffer/size" in call.args[0]
            )
        assert path.is_file()

    with patch.object(exit_loop, "update_ema") as search_ema:
        train(ex, 2)
        with pytest.raises(ValueError, match="resumed ExIt settings differ"):
            train(
                ex.model_copy(
                    update={"aux_distillation": exit_loop.AuxDistillation(weight=0.2)}
                ),
                5,
                resume=True,
            )
        train(ex, 5, resume=True)
        search_ema.assert_not_called()

    assert [r["coordinates/updates"] for r in rows if "exit/roots" in r] == [1, 4]
    assert [r["coordinates/optimizer_updates"] for r in rows] == [0, 1, 2, 2, 3]
    assert [r["aux_buffer/size"] for r in rows] == [2, 2, 0, 2, 2]
    assert [r["aux_buffer/exposures"] for r in rows] == [0, 2, 0, 0, 2]
    assert rows[0]["exit/disagreement_gated"] == 1
    assert rows[1]["aux_buffer/weight"] == 0.05
    assert [rows[i]["learning_rate"] for i in (1, 2, 4)] == pytest.approx(
        [0, 2.5e-5, 5e-5]
    )


def test_distillation_preserves_fitted_critic_and_freeze_is_actor_only() -> None:
    ex = settings()
    assert ex.target_learning.value_coef == 0.5
    with device_settings(ex.self_play):
        learner, _ = create(ex.self_play, seed=17)
        agent = learner.agent
        collection = exit_loop.collect_search_targets(
            ex, learner, np.random.default_rng(79101), seed=4, check=lambda: None
        )
        # Separate late-game decisions for both outcomes, with planted search
        # improvements to put pressure on the shared features.
        rows = [
            t
            for outcome in (-1, 1)
            for t in [t for t in collection.targets if t.outcome == outcome][-16:]
        ]
        train = [_override(t) for t in rows[::2]]
        held_out = rows[1::2]

        def batch(targets):
            inputs = PolicyRows(
                tuple(t.observation for t in targets),
                agent.observation_space.settings.max_actions,
            )
            return on_device(agent.prepare(inputs), learner.device), torch.tensor(
                [t.outcome for t in targets]
            )

        fit, outcomes = batch(train)
        test, truth = batch(held_out)

        @torch.no_grad()
        def mse():
            return (
                (agent.forward_distribution(test)[1][:, 0] - truth)
                .square()
                .mean()
                .item()
            )

        initial = mse()
        for _ in range(8):
            values = agent.forward_distribution(fit)[1][:, 0]
            learner.step((values - outcomes).square().mean(), 1.0, learning_rate=0.002)
        fitted = mse()
        assert fitted < initial

        def distill(learning):
            return update_search_target_iteration(
                learner,
                train,
                learning,
                np.random.default_rng(7),
                learning_rate=0.001,
                max_grad_norm=1.0,
                minibatch_rows=len(train),
            )

        learner.optimizer.state.clear()
        metrics = distill(SearchTargetLearning(epochs=4))
        assert metrics["value_mse"] > 0
        assert mse() <= fitted

        # Keep Adam momentum from joint training to catch accidental zero grads.
        before = deepcopy(agent.state_dict())
        actions = torch.tensor([t.actions[t.values.mean(0).argmax()] for t in train])

        @torch.no_grad()
        def evaluate():
            logits, values = agent.forward_distribution(fit)
            ce = torch.nn.functional.cross_entropy(
                logits.masked_fill(~fit.legal, -torch.inf), actions
            )
            return ce.item(), values

        start_ce, start_value = evaluate()
        distill(
            SearchTargetLearning(
                freeze_trunk=True, value_coef=0, target_shaping="argmax", epochs=4
            )
        )
        end_ce, end_value = evaluate()
        assert end_ce < start_ce
        assert torch.equal(start_value, end_value)
        for name, param in agent.named_parameters():
            assert param.requires_grad
            if not name.startswith("score."):
                assert param.grad is None
                assert torch.equal(param, before[name]), name


def test_outcome_blend_one_trains_critic_purely_on_terminal_outcomes() -> None:
    ex = settings()
    base = ex.self_play
    with device_settings(base):
        learner, _ = create(base, seed=17)
        collection = exit_loop.collect_search_targets(
            ex, learner, np.random.default_rng(79101), seed=4, check=lambda: None
        )
        targets = collection.targets
        assert targets
        shifted = [
            exit_loop.replace(target, values=target.values + 0.5) for target in targets
        ]
        initial = deepcopy(learner.agent.state_dict())

        def run_once(rows, blend: float):
            learner.agent.load_state_dict(initial)
            learner.optimizer.state.clear()
            metrics = update_search_target_iteration(
                learner,
                rows,
                SearchTargetLearning(epochs=1, outcome_blend=blend),
                np.random.default_rng(5),
                learning_rate=5e-5,
                max_grad_norm=0.267,
                minibatch_rows=4,
            )
            critic_grads = {
                name: param.grad.clone()
                for name, param in learner.agent.named_parameters()
                if param.grad is not None and name.startswith("value")
            }
            return metrics, critic_grads

        m_orig, g_orig = run_once(targets, 1.0)
        m_shift, g_shift = run_once(shifted, 1.0)
        assert m_orig["value_mse"] == pytest.approx(m_shift["value_mse"], rel=1e-6)
        assert m_orig["loss"] == pytest.approx(m_shift["loss"], rel=1e-6)
        torch.testing.assert_close(g_orig, g_shift, rtol=1e-6, atol=1e-7)

        m_blend_orig, _ = run_once(targets, 0.5)
        m_blend_shift, _ = run_once(shifted, 0.5)
        assert abs(m_blend_orig["value_mse"] - m_blend_shift["value_mse"]) > 1e-3


def test_unsearched_anchors_capture_high_confidence_and_gate_skipped_without_tau_drift() -> (
    None
):
    prior = np.array([0.995, 0.005], dtype=np.float32)
    logits = torch.tensor(np.log(prior)[None, :], requires_grad=True)
    valid = torch.ones((1, 2), dtype=torch.bool)
    policy_target = torch.from_numpy(prior[None, :])
    reference = torch.full((1, 2), 0.5, dtype=torch.float32)
    learning = SearchTargetLearning(logit_z_loss=0.0, tau=0.5)

    # Anchor row (`tau_mask=False`) has zero policy gradient at logits == log(prior).
    loss, _, _ = search_target_loss(
        logits,
        torch.zeros(1),
        valid,
        policy_target,
        None,
        reference,
        learning,
        tau_mask=torch.tensor([False]),
    )
    loss.backward()
    assert logits.grad is not None
    torch.testing.assert_close(
        logits.grad, torch.zeros_like(logits.grad), atol=1e-6, rtol=0
    )

    # Searched row (`tau_mask=True`) still receives the tau pull toward uniform.
    logits.grad.zero_()
    loss_searched, _, _ = search_target_loss(
        logits,
        torch.zeros(1),
        valid,
        policy_target,
        None,
        reference,
        learning,
        tau_mask=torch.tensor([True]),
    )
    loss_searched.backward()
    assert logits.grad[0, 0] > 0.01 and logits.grad[0, 1] < -0.01

    # Selection captures uncontested (>=0.98) and gate-skipped multi-action states,
    # excludes 1-action forced states, and respects unsearched_anchor_ratio=0.
    teacher = exit_loop.SearchTeacher(
        worlds=2, depth=2, turn_horizon=1, gate="no_mana_payment"
    )
    ex = settings().model_copy(update={"teacher": teacher})
    base = ex.self_play
    deck = {"Mountain": 16, "Forest": 16, "Gray Ogre": 16}
    setup = managym.GameSetup(
        [managym.PlayerConfig(name, deck) for name in ("a", "b")], decklists="closed"
    )
    engine = managym.Env(seed=42)
    engine.reset(setup)
    opening = engine.snapshot()
    engine.step(0)
    engine.step(0)
    viewer = engine.current_agent_index()
    assert viewer is not None
    engine.scenario_clear_hand(viewer)
    engine.scenario_force_card_in_hand(viewer, "Gray Ogre")
    for land in ("Mountain", "Mountain", "Forest", "Forest"):
        engine.scenario_force_battlefield(viewer, land)
    ready = engine.scenario_refresh()
    cast = next(
        i
        for i, action in enumerate(ready.action_space.actions)
        if action.action_type == managym.ActionEnum.PRIORITY_CAST_SPELL
    )
    engine.step(cast)
    payment = engine.snapshot()

    space = PolicySpace(base.decisions)
    vector = managym.VectorEnv(2, threads=1)
    vector.set_step_outcomes(step_buffers(2))
    vector.reset_all_into_buffers(setup)
    vector.load_slots_into_buffers(
        [
            managym.SlotLoad.snapshot(0, payment),
            managym.SlotLoad.snapshot(1, opening),
        ]
    )

    def sharp_slot1(batch: PolicyRows) -> tuple[np.ndarray, np.ndarray]:
        out = np.zeros((len(batch), batch.action_capacity))
        # Slot 1 gets >=0.99 prior on action 0; slot 0 stays uniform (gate-skipped mana).
        out[1, 0] = 6.0
        return out, np.zeros(len(batch))

    selected = exit_loop.select_search_roots(
        ex,
        vector,
        [True, True],
        space,
        sharp_slot1,
        np.random.default_rng(7),
        Profiler(),
    )
    assert selected.roots == []
    assert {anchor.slot for anchor in selected.anchors} == {0, 1}
    assert selected.gate_skipped == 1

    disabled = exit_loop.select_search_roots(
        ex.model_copy(update={"unsearched_anchor_ratio": 0.0}),
        vector,
        [True, True],
        space,
        sharp_slot1,
        np.random.default_rng(7),
        Profiler(),
    )
    assert disabled.anchors == []


def test_anchors_match_chunk_accumulation_and_subsample_in_step(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    ex = settings().model_copy(
        update={
            "teacher": exit_loop.SearchTeacher(
                rollouts=4, depth=2, alpha=0.02, beta=0.05
            ),
            "target_learning": SearchTargetLearning(
                epochs=1, target_alpha=0.0, outcome_blend=1.0, tau=0.02
            ),
            "unsearched_anchor_ratio": 0.5,
        }
    )
    base = ex.self_play
    with device_settings(base):
        learner, _ = create(base, seed=17)
        assert isinstance(learner.agent, Policy)
        collection = exit_loop.collect_search_targets(
            ex, learner, np.random.default_rng(79101), seed=4, check=lambda: None
        )
        targets = collection.targets[:8]
        assert len(targets) == 8
        # Build explicit AnchorTargets so chunk accumulation tests mixed batches.
        anchors = [
            AnchorTarget(
                prior=target.prior,
                observation=target.observation,
                viewer=target.viewer,
                played_action=target.played_action,
                decision_index=target.decision_index,
                outcome=target.outcome,
            )
            for target in targets[:3]
        ]
        initial = deepcopy(learner.agent.state_dict())

        def run_mixed(exec_nodes: int):
            learner.agent.load_state_dict(initial)
            learner.optimizer.state.clear()
            learner.execution_nodes = exec_nodes
            metrics = update_search_target_iteration(
                learner,
                targets,
                ex.target_learning,
                np.random.default_rng(9),
                anchors=anchors,
                learning_rate=5e-5,
                max_grad_norm=0.267,
                minibatch_rows=4,
            )
            grads = {
                name: param.grad.clone()
                for name, param in learner.agent.named_parameters()
                if param.grad is not None
            }
            return metrics, grads

        whole, whole_grads = run_mixed(32_768)
        split, split_grads = run_mixed(1)
        assert whole["optimizer_exposures"] == len(targets) + len(anchors)
        for name in ("loss", "policy_ce", "value_mse"):
            assert split[name] == pytest.approx(whole[name], rel=1e-5)
        torch.testing.assert_close(split_grads, whole_grads, rtol=1e-3, atol=1e-5)

        # Verify search_exit_step passes target_alpha=0.0 (not teacher.alpha=0.02)
        # and caps anchors at round(unsearched_anchor_ratio * len(targets)).
        seen_alpha: list[float] = []
        orig_quality = exit_loop.search_target_quality

        def spy_quality(*args, **kwargs):
            seen_alpha.append(kwargs["alpha"])
            return orig_quality(*args, **kwargs)

        agreed = [replace(t, values=np.zeros_like(t.values)) for t in targets]
        mixed = [_override(targets[0]), *agreed[1:]]
        collect = Mock(
            return_value=replace(collection, targets=mixed, anchors=anchors * 4)
        )
        monkeypatch.setattr(exit_loop, "search_target_quality", spy_quality)
        monkeypatch.setattr(exit_loop, "collect_search_targets", collect)
        learner.agent.load_state_dict(initial)
        learner.optimizer.state.clear()
        learner.execution_nodes = 32_768
        counts = Counts()
        row, _ = exit_loop.search_exit_step(
            ex,
            learner,
            None,
            counts,
            np.random.default_rng(11),
            seed=4,
            check=lambda: None,
            game_errors=GameErrorState(),
        )
        assert seen_alpha == [0.0]
        assert row["exit/anchors"] == round(0.5 * row["exit/roots"])
        assert row["exit/anchor_candidates"] == 12
        assert row["exit/disagreement_retained"] == 1
        assert row["exit/disagreement_gated"] == 7
        assert row["exit/disagreement_rate"] == 1 / 8
        assert row["labels/reproducible_overrides"] == 1
        assert counts.learner_transitions == counts.optimizer_exposures == 12

        collect.return_value = replace(collection, targets=agreed, anchors=anchors)
        steps = counts.optimizer_updates
        ema = Mock()
        with patch.object(exit_loop, "update_ema") as update_ema:
            row, _ = exit_loop.search_exit_step(
                ex,
                learner,
                ema,
                counts,
                np.random.default_rng(12),
                seed=4,
                check=lambda: None,
                game_errors=GameErrorState(),
            )
        update_ema.assert_not_called()
        assert counts.optimizer_updates == steps
        assert counts.optimizer_exposures == 12
        assert counts.updates == 2
        assert row["exit/disagreement_retained"] == row["exit/disagreement_rate"] == 0
        assert row["exit/disagreement_gated"] == 8
        assert row["labels/held_out_top_q_gain"] == 0
        assert row["throughput/retained_roots_per_second"] == 0
        assert "exit/loss" not in row
