"""Public effects, their durations and their exact sources on both viewer paths."""

from collections import Counter
import json
from pathlib import Path

import pytest

from manabot.policy.rows import PolicySpace, step_buffers
from manabot.semantic.text_observation import capture_text_decision
from manabot.verify.text_observation import reset_to_first_main
import managym
from managym._managym import _policy_input
from managym.experience_projection import definition_names, serialize_observation
from managym.recording import GameInputs
from tests.current_capacity import capacity_position
from tests.fixtures.representation import (
    _resolve_stack,
    _submit_offer,
    advance_to_next_turn,
    aged_grant_root,
    source_effect_root,
)
from tests.fixtures.scene_nodes import (
    columns,
    object_in,
    offer_edges,
    printing,
    relation,
    word,
)


@pytest.mark.parametrize("fragments", (140, 270))
@pytest.mark.parametrize("closed", (False, True))
def test_controlled_drill_prefix_admits_shared_effects(
    fragments: int, closed: bool
) -> None:
    game = capacity_position("drill140" if fragments == 140 else "drill270")
    payloads = 7 if fragments == 140 else 9
    memberships = fragments // 2
    players = game.setup(closed=closed)
    scalar = managym.Env(seed=game.seed, skip_trivial=True)
    scalar_obs, _ = scalar.reset(players)
    assert scalar_obs.decklists_closed is closed
    space = PolicySpace()
    vector = managym.VectorEnv(
        num_envs=1,
        seed=game.seed,
        skip_trivial=True,
    )
    vector.set_step_outcomes(step_buffers(1))
    vector.reset_each_into_buffers([players], seeds=[game.seed])
    assert scalar.observation_for_player(0).decklists_closed is closed
    assert vector.current_player_configs()[0].decklists == (
        "closed" if closed else "open"
    )
    for action in game.actions[:-1]:
        scalar.step(action)
        vector.step_into_buffers([action])
    assert (
        vector.semantic_decision_frames_json()[0]
        == scalar.semantic_decision_frame_json()
    )
    acting_observation, *_ = scalar.step(game.actions[-1])
    vector.step_into_buffers([game.actions[-1]])
    assert space.read(vector, [True], "error").tables() == space.encode(scalar).tables()
    actor = scalar.current_agent_index()
    assert actor is not None
    for viewer in (0, 1):
        obs = (
            acting_observation
            if viewer == actor
            else scalar.observation_for_player(viewer)
        )
        assert obs.decklists_closed is closed
        assert obs.shared_effects is not None
        assert len(obs.shared_effects) == payloads
        assert sum(len(record.members) for record in obs.shared_effects) == memberships
        assert all(len(record.effect.keywords) == 2 for record in obs.shared_effects)
        graph = _policy_input(scalar, viewer=viewer)
        assert sum(relation(e, "Affects") for e in graph.edges) == memberships
        if closed:
            assert not obs.opponent.main_counts
            assert not any(
                object_in(n, "pool") and not columns(graph, i)["viewer_owns"]
                for i, n in enumerate(graph.nodes)
            )


def test_source_dependent_shared_transport_has_exact_public_join() -> None:
    env = source_effect_root()
    names = definition_names(env)
    for viewer in (0, 1):
        obs = env.observation_for_player(viewer)
        assert obs.shared_effects is not None
        record = next(
            record
            for record in obs.shared_effects
            if record.effect.duration == "WhileYouControlSource"
        )
        assert record.source is not None and record.source.incarnation is not None
        graph = _policy_input(env, viewer=viewer)
        [affected] = [e for e in graph.edges if relation(e, "Affects")]
        [source] = [
            e.target
            for e in graph.edges
            if e.source == affected.source and relation(e, "Source")
        ]
        assert printing(names, graph, source) == "Ty Lee, Chi Blocker"
        assert printing(names, graph, affected.target) == "Gray Ogre"
        assert (
            word("variant", "EffectDuration::WhileYouControlSource")
            in graph.nodes[affected.source].programs[0]
        )


@pytest.mark.parametrize("run", ["joint-4set@40901", "joint-4set@40902"])
def test_exile_cast_replays_keep_the_mana_grant_during_payment(run: str) -> None:
    fixture = Path(__file__).parents[1] / "fixtures" / "emrakul-exile-cast-replays.json"
    game = GameInputs.model_validate(json.loads(fixture.read_text())[run])
    vector = managym.VectorEnv(
        num_envs=1,
        seed=game.seed,
        skip_trivial=True,
        decision_memory=game.decision_memory,
        threads=1,
    )
    vector.set_step_outcomes(step_buffers(1))
    vector.reset_each_into_buffers([game.setup()], seeds=[game.seed])
    assert game.committed == len(game.actions) - 1
    for action in game.actions:
        assert isinstance(action, int)
        vector.step_isolated_into_buffers([action], [True])

    (obs,) = vector.decision_observations([True])
    assert obs is not None
    (grant,) = [
        effect
        for effect in obs.shared_effects
        if effect.effect.duration == "UntilSourceCastFromExile"
    ]
    (spell,) = obs.stack_objects
    assert spell.characteristics.name == "Emrakul, the Exigent Doom"
    assert grant.source is not None and grant.source.object_id == spell.object_id
    (member,) = grant.members
    (tap_land,) = [
        index
        for index, action in enumerate(obs.action_space.actions)
        if action.focus == [member.target.object_id]
        and action.description is not None
        and "{C}{C}" in action.description
    ]

    [snapshot] = vector.snapshot_slots([True])
    assert snapshot is not None
    env = snapshot.restore()
    space = PolicySpace()
    assert space.read(vector, [True], "error").tables() == space.encode(env).tables()
    for viewer in (0, 1):
        graph = _policy_input(env, viewer=viewer)
        [grant_edge] = [
            e
            for e in graph.edges
            if relation(e, "Affects")
            and word("variant", "EffectDuration::UntilSourceCastFromExile")
            in graph.nodes[e.source].programs[0]
        ]
        [source] = [
            e.target
            for e in graph.edges
            if e.source == grant_edge.source and relation(e, "Source")
        ]
        assert columns(graph, source)["stack_depth"] == 1
        assert (
            printing(definition_names(env), graph, source) == spell.characteristics.name
        )
        if viewer == env.current_agent_index():
            assert grant_edge.target == offer_edges(graph)[tap_land].target
    vector.step_isolated_into_buffers([tap_land], [True])
    assert "game_error" not in vector.get_last_info()[0]


def _history(env: managym.Env, viewer: int) -> list[dict]:
    # The games allocate different public IDs. Preserve repeated references within each window.
    history = json.loads(env.observation_for_player(viewer).toJSON())["policy_history"]
    ids: dict[int, int] = {}
    for event in history:
        for ref in (event["source"], event["target"]):
            if isinstance(ref, dict) and "Card" in ref:
                card = ref["Card"]
                if card["context_id"] is not None:
                    card["context_id"] = ids.setdefault(card["context_id"], len(ids))
    return history


def _effect_durations(env: managym.Env, viewer: int) -> set[str]:
    graph = _policy_input(env, viewer=viewer)
    durations = {
        record.effect.duration
        for record in env.observation_for_player(viewer).shared_effects
    }
    programs = [
        graph.nodes[e.source].programs[0] for e in graph.edges if relation(e, "Affects")
    ]
    assert len(programs) == len(durations)
    for duration in durations:
        assert any(
            word("variant", f"EffectDuration::{duration}") in program
            for program in programs
        )
    return durations


def test_effect_older_than_history_window_survives_only_in_current_state() -> None:
    """Only the current effect programs retain the duration after history rolls over.

    The roots differ in payload and target as well as duration, so this shows
    only that the window cannot separate them. Equal effective state with
    differing futures is the rules anchor
    `cr_514_2_an_end_of_turn_record_ends_at_cleanup`.
    """
    end_of_turn = aged_grant_root("EndOfTurn", fill=False)
    indefinite = aged_grant_root("Indefinite", fill=False)
    assert _history(end_of_turn, 0) != _history(indefinite, 0)

    end_of_turn = aged_grant_root("EndOfTurn")
    indefinite = aged_grant_root("Indefinite")
    for viewer in (0, 1):
        window = _history(end_of_turn, viewer)
        assert len(window) == 32
        assert window == _history(indefinite, viewer)
        assert _effect_durations(end_of_turn, viewer) == {"EndOfTurn"}
        assert _effect_durations(indefinite, viewer) == {"Indefinite"}

    advance_to_next_turn(end_of_turn)
    advance_to_next_turn(indefinite)
    for viewer in (0, 1):
        assert _effect_durations(end_of_turn, viewer) == set()
        assert _effect_durations(indefinite, viewer) == {"Indefinite"}


def _keyword_order_root() -> managym.Env:
    """Equip Hammer, grant flying with Rune, then resolve Charm's flying loss."""
    hand = ("Rune of Flight", "Emerald Charm", "Forest")
    battlefield = ("Wind Drake", "Colossus Hammer", "Forest", "Island", "Island") + (
        "Plains",
    ) * 8
    deck = dict(Counter(hand + battlefield + ("Gray Ogre",)), Forest=40)
    env = managym.Env(seed=23, skip_trivial=True)
    actor = reset_to_first_main(
        env,
        managym.GameSetup(
            [managym.PlayerConfig(name, deck) for name in ("a", "b")],
            mana_floats=("off", "off"),
        ),
    )
    # A land drop keeps a live choice after the spells and on the next turn.
    for seat, cards in ((actor, hand), (1 - actor, ("Forest",))):
        env.scenario_clear_hand(seat)
        for name in cards:
            env.scenario_force_card_in_hand(seat, name)
    for name in battlefield:
        env.scenario_force_battlefield(actor, name, ready=True)
    env.scenario_force_battlefield(1 - actor, "Gray Ogre", ready=True)
    env.scenario_refresh()

    def drake_flies() -> bool:
        return next(
            p.characteristics.keywords.flying
            for p in env.observation_for_player(actor).agent_permanents
            if p.characteristics.name == "Wind Drake"
        )

    assert drake_flies()
    _submit_offer(
        env, lambda verb, text: verb == "activate_ability" and "Colossus Hammer" in text
    )
    _resolve_stack(env, lambda text: "Wind Drake" in text)
    assert not drake_flies()
    _submit_offer(env, lambda verb, text: verb == "cast" and "Rune of Flight" in text)
    _resolve_stack(env, lambda text: "Colossus Hammer" in text)
    assert drake_flies()
    _submit_offer(env, lambda verb, text: verb == "cast" and "Emerald Charm" in text)
    _submit_offer(env, lambda verb, text: verb == "choose_mode" and "mode 3" in text)
    _resolve_stack(env, lambda text: "Wind Drake" in text)
    return env


def _assert_drake_projection(env: managym.Env, viewer: int, flying: bool) -> None:
    obs = env.observation_for_player(viewer)
    [(side, drake)] = [
        (side, p)
        for side, permanents in enumerate(
            (obs.agent_permanents, obs.opponent_permanents)
        )
        for p in permanents
        if p.characteristics.name == "Wind Drake"
    ]
    assert drake.characteristics.keywords.flying is flying
    side_name = ("agent", "opponent")[side]
    projected = next(
        p
        for p in serialize_observation(obs)[side_name]["battlefield"]
        if p["id"] == drake.id
    )
    assert ("flying" in projected.get("keywords", [])) is flying

    graph = _policy_input(env, viewer=viewer, card_frames=True)
    names = definition_names(env)
    [target] = [
        i
        for i, node in enumerate(graph.nodes)
        if object_in(node, "permanent") and names.get(node.definition) == "Wind Drake"
    ]
    assert columns(graph, target)["flying"] == int(flying)
    live = [e for e in graph.edges if relation(e, "Affects") and e.target == target]
    assert obs.shared_effects is not None
    assert len(obs.shared_effects) == len(live) == int(not flying)
    if flying:
        assert "effects" not in projected
        return

    (record,) = obs.shared_effects
    (member,) = record.members
    assert member.target.object_id == drake.id
    (effect,) = projected["effects"]
    assert record.effect.modification == effect["modification"] == "LoseKeywords"
    assert record.effect.keywords == effect["keywords"] == ["flying"]
    assert record.effect.duration == effect["duration"] == "EndOfTurn"
    assert effect["timestamp"] == record.effect.timestamp

    [edge] = live
    [program] = graph.nodes[edge.source].programs
    assert word("variant", "Modification::LoseKeywords") in program
    assert word("variant", "EffectDuration::EndOfTurn") in program
    assert word("variant", "Keyword::flying") in program


def _assert_drake_text(env: managym.Env, flying: bool) -> None:
    decision = capture_text_decision(env)
    lines = decision.text.splitlines()
    assert len(decision.actions) > 1  # The native skipper kept a live choice.
    (drake_line,) = [
        line
        for line in lines
        if line.partition(": owner ")[0].partition(" [")[0].endswith("(Wind Drake)")
        and "; unlisted effective keywords false" in line
    ]
    assert ("; effective keywords flying" in drake_line) is flying
    effect_lines = [line for line in lines if line.startswith("Effect ")]
    if not flying:
        (effect_line,) = effect_lines
        assert "until end of turn: loses flying" in effect_line
        drake_label = drake_line.partition(" [")[0]
        assert effect_line.endswith(f"; affects {drake_label} (record 1).")
    else:
        assert not effect_lines


def test_flying_loss_and_cleanup_agree_across_projections() -> None:
    env = _keyword_order_root()

    def check(*, flying: bool) -> None:
        for viewer in (0, 1):
            _assert_drake_projection(env, viewer, flying)
        _assert_drake_text(env, flying)

    check(flying=False)
    advance_to_next_turn(env)
    check(flying=True)


def test_historical_projection_cannot_invent_shared_provenance() -> None:
    env = source_effect_root()
    payload = json.loads(env.observation_for_player(0).toJSON())
    payload.pop("shared_effects")
    old = managym.Observation.from_json(json.dumps(payload))
    assert old.shared_effects is None
    assert "shared_effects" not in json.loads(old.toJSON())


def test_shared_capture_and_text_ignore_hidden_hand_permutations() -> None:
    env = source_effect_root()
    viewer = env.current_agent_index()
    assert viewer is not None
    space = PolicySpace()
    expected = space.encode(env).tables()
    original = capture_text_decision(env)
    assert "exact source" in original.text and "timestamp rank" in original.text
    assert original.text.count("Effect 1:") == 1
    changed = 0
    for seed in range(4):
        branch = env.clone_env()
        before = branch.state_digest()
        branch.determinize(seed, viewer)
        changed += branch.state_digest() != before
        decision = capture_text_decision(branch)
        assert decision.text == original.text
        assert decision.capture_json == original.capture_json
        assert space.encode(branch).tables() == expected
    assert changed > 0
