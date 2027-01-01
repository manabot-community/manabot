"""Player control crosses native, policy, text and Academy boundaries."""

import json

import pytest

from manabot.semantic.text_observation import capture_text_decision, submit_response
from manabot.verify.text_observation import priority_root
import managym
from managym._managym import _policy_input
from managym.decision import SemanticContractError
from managym.experience import LegacyHeroObservation
from managym.experience_projection import decision_surface_view
from tests.fixtures.input_nodes import offer_edges, relation, word


def _choose(env: managym.Env, kind: managym.ActionEnum) -> None:
    raw = env.observation_for_player(env.current_agent_index())
    index = next(
        i
        for i, action in enumerate(raw.action_space.actions)
        if action.action_type == kind
    )
    env.step(index)


def _controlled_root(
    paid: bool, *, caster: int = 0, controlled_hand: str = "Accumulate Wisdom"
) -> managym.Env:
    env = priority_root(
        ("Secret of Bloodbending", controlled_hand),
        ("Island",) * 14,
        opponent=("Gray Ogre",),
    )
    if caster == 1:
        for _ in range(80):
            raw = env.observation_for_player(env.current_agent_index())
            if (
                raw.agent.player_index == caster
                and raw.turn.active_player_id == raw.agent.id
                and int(raw.turn.phase) == 1
            ):
                break
            env.step(
                next(
                    (
                        i
                        for i, action in enumerate(raw.action_space.actions)
                        if action.action_type
                        == managym.ActionEnum.PRIORITY_PASS_PRIORITY
                    ),
                    0,
                )
            )
        else:
            raise AssertionError("reversed caster's main phase was not reached")
        env.scenario_clear_hand(caster)
        env.scenario_force_card_in_hand(caster, "Secret of Bloodbending")
        for _ in range(14):
            env.scenario_force_battlefield(caster, "Island", ready=True)
    victim = 1 - caster
    env.scenario_clear_hand(victim)
    env.scenario_force_card_in_hand(victim, controlled_hand)
    for _ in range(2):
        env.scenario_force_battlefield(victim, "Island", ready=True)
    env.scenario_refresh()
    raw = env.observation_for_player(caster)
    source = next(
        c.id
        for c in raw.agent_cards
        if c.characteristics.name == "Secret of Bloodbending" and int(c.zone) == 1
    )
    index = next(
        i
        for i, a in enumerate(raw.action_space.actions)
        if a.action_type == managym.ActionEnum.PRIORITY_CAST_SPELL and source in a.focus
    )
    env.step(index)
    _choose(
        env, managym.ActionEnum.PAY_COST if paid else managym.ActionEnum.DECLINE_CHOICE
    )
    _choose(env, managym.ActionEnum.CHOOSE_TARGET)
    if paid:
        _choose(env, managym.ActionEnum.PAY_COST)
    for _ in range(160):
        raw = env.observation_for_player(env.current_agent_index())
        if any(frame.kind == 14 for frame in raw.continuation):
            return env
        quiet = next(
            (
                i
                for i, a in enumerate(raw.action_space.actions)
                if a.action_type
                in (
                    managym.ActionEnum.PRIORITY_PASS_PRIORITY,
                    managym.ActionEnum.DECLINE_CHOICE,
                )
            ),
            0,
        )
        env.step(quiet)
    raise AssertionError("delegated decision was not reached")


@pytest.mark.parametrize("paid", [False, True])
def test_bloodbending_text_policy_and_academy_share_authority(paid: bool) -> None:
    env = _controlled_root(paid)
    assert env.current_agent_index() == 0
    raw = env.observation_for_player(0)
    decision = capture_text_decision(env)
    assert "delegated decision" in decision.text
    assert "chooses for" in decision.text
    duration = "turn" if paid else "combat phase"
    assert f"during this {duration}" in decision.text
    assert "Accumulate Wisdom" in decision.text
    assert len(offer_edges(_policy_input(env))) == len(raw.action_space.actions) > 0
    projection = LegacyHeroObservation.model_validate(decision_surface_view(env, 0))
    assert projection.decision_context is not None
    assert projection.decision_context.actor == 0
    assert "chooses for Seat 2" in projection.decision_context.instruction
    assert projection.player_controls is not None
    assert projection.player_controls[0].whole_turn == paid
    assert projection.player_controls[0].effective
    assert any(c.name == "Accumulate Wisdom" for c in projection.agent.inspected or [])
    assert projection.opponent.hand == []
    other = json.loads(env.semantic_observation_json(1))
    assert other["decision"] is None
    assert not other["viewer_state"]["action_space"]["actions"]
    assert not any(c["zone"] == 1 for c in other["viewer_state"]["opponent_cards"])
    selected = next(a for a in decision.actions if "Pass priority" in a.description)
    submit_response(env, decision, selected.reference)
    digest = env.state_digest()
    with pytest.raises(SemanticContractError):
        submit_response(env, decision, selected.reference)
    assert env.state_digest() == digest


@pytest.mark.parametrize("paid", [False, True])
@pytest.mark.parametrize("caster", [0, 1])
def test_delegated_search_keeps_viewer_and_resource_ownership(
    paid: bool, caster: int
) -> None:
    env = _controlled_root(paid, caster=caster, controlled_hand="Giant Koi")
    victim = 1 - caster
    # Islandcycling is legal in both a combat-only and a whole-turn interval.
    before = LegacyHeroObservation.model_validate(decision_surface_view(env, caster))
    assert before.decision_context is not None
    assert f"chooses for Seat {victim + 1}" in before.decision_context.instruction
    _choose(env, managym.ActionEnum.PRIORITY_ACTIVATE_ABILITY)
    own_response = False
    for _ in range(20):
        projection = LegacyHeroObservation.model_validate(
            decision_surface_view(env, caster)
        )
        context = projection.decision_context
        assert context is not None
        assert projection.agent.player_index == caster
        assert projection.opponent.player_index == victim
        if context.stage == "private_search":
            break
        if context.stage == "payment":
            _choose(env, managym.ActionEnum.PAY_COST)
            continue
        own_response |= "chooses for" not in context.instruction
        _choose(env, managym.ActionEnum.PRIORITY_PASS_PRIORITY)
    else:
        raise AssertionError("delegated Islandcycling search was not reached")
    assert own_response, "the chooser still makes their own priority decisions"
    assert context.actor == caster
    assert f"chooses for Seat {victim + 1}" in context.instruction
    assert "eligible card from the library" in context.instruction
    assert projection.opponent.hand == []
    library = [c for c in projection.agent.inspected or [] if c.zone == "LIBRARY"]
    assert library and all(c.owner_id == projection.opponent.id for c in library)
    assert any(c.name == "Island" for c in library)
    # The same native identity recovers the exact search; no UI ownership changes.
    fork = env.clone_env()
    assert decision_surface_view(fork, caster) == decision_surface_view(env, caster)
    _choose(env, managym.ActionEnum.SELECT_CARD)
    after = LegacyHeroObservation.model_validate(decision_surface_view(env, caster))
    assert not any(c.zone == "LIBRARY" for c in after.agent.inspected or [])
    assert after.agent.player_index == caster
    assert after.opponent.known_hand


@pytest.mark.parametrize("caster", [0, 1])
def test_native_heuristic_uses_published_chooser_under_control(caster: int) -> None:
    env = _controlled_root(False, caster=caster)
    raw = env.observation_for_player(caster)
    assert raw.agent.player_index == caster == env.current_agent_index()
    assert raw.turn.active_player_id != raw.agent.id
    before = env.state_digest()
    choice = managym.Heuristic().select_action(raw)
    assert env.state_digest() == before
    assert 0 <= choice < len(raw.action_space.actions)
    env.step(choice)
    assert env.state_digest() != before


def test_controlled_flameshape_cards_keep_their_terms_for_the_controller() -> None:
    """A controller who makes their opponent cast Flameshape inspects the
    face-down cards it exiled, with the grant's terms: the opponent may play
    them while they control a Wizard."""
    gandalf = "Gandalf, Goblins' Bane"
    env = priority_root(
        ("Secret of Bloodbending",),
        ("Island",) * 14,
        opponent=(gandalf, "Mountain", "Mountain", "Mountain"),
    )
    env.scenario_clear_hand(1)
    env.scenario_force_card_in_hand(1, gandalf)
    env.scenario_refresh()

    def step(kind: managym.ActionEnum, description: str | None = None) -> None:
        raw = env.observation_for_player(env.current_agent_index())
        env.step(
            next(
                i
                for i, action in enumerate(raw.action_space.actions)
                if action.action_type == kind
                and (description is None or action.description == description)
            )
        )

    def quiet() -> None:
        raw = env.observation_for_player(env.current_agent_index())
        env.step(
            next(
                (
                    i
                    for i, a in enumerate(raw.action_space.actions)
                    if a.action_type
                    in (
                        managym.ActionEnum.PRIORITY_PASS_PRIORITY,
                        managym.ActionEnum.DECLINE_CHOICE,
                    )
                ),
                0,
            )
        )

    raw = env.observation_for_player(0)
    source = next(
        c.id
        for c in raw.agent_cards
        if c.characteristics.name == "Secret of Bloodbending" and int(c.zone) == 1
    )
    env.step(
        next(
            i
            for i, a in enumerate(raw.action_space.actions)
            if a.action_type == managym.ActionEnum.PRIORITY_CAST_SPELL
            and source in a.focus
        )
    )
    step(managym.ActionEnum.PAY_COST)
    step(managym.ActionEnum.CHOOSE_TARGET)
    step(managym.ActionEnum.PAY_COST)
    for _ in range(200):
        raw = env.observation_for_player(env.current_agent_index())
        if any(a.description == "Cast Flameshape" for a in raw.action_space.actions):
            break
        quiet()
    else:
        raise AssertionError("the controlled turn never offered Flameshape")
    assert env.current_agent_index() == 0
    step(managym.ActionEnum.PRIORITY_CAST_SPELL, "Cast Flameshape")
    for _ in range(10):
        projection = LegacyHeroObservation.model_validate(decision_surface_view(env, 0))
        exiled = [c for c in projection.agent.inspected or [] if c.face_down]
        if exiled:
            break
        quiet()
    else:
        raise AssertionError("Flameshape did not resolve")
    assert len(exiled) == 2
    for card in exiled:
        assert card.zone == "EXILE"
        assert card.owner_id == projection.opponent.id
        grant = card.cast_permission
        assert grant is not None
        assert grant.player_id == projection.opponent.id
        assert grant.face_down and grant.play_lands
        assert grant.condition == "you control a Wizard permanent"


def test_emrakul_moves_the_promised_turn_out_of_the_control_frame() -> None:
    env = priority_root(
        ("Emrakul, the Promised End",), ("Island",) * 13, opponent=("Gray Ogre",)
    )
    env.scenario_clear_hand(1)
    env.scenario_force_card_in_hand(1, "Gray Ogre")
    env.scenario_refresh()
    _choose(env, managym.ActionEnum.PRIORITY_CAST_SPELL)
    _choose(env, managym.ActionEnum.CHOOSE_TARGET)
    promise = "; after that turn, that player takes an extra turn"
    seen_pending = False
    for _ in range(100):
        raw = env.observation_for_player(env.current_agent_index())
        frame = next((f for f in raw.continuation if f.kind == 13), None)
        if frame is not None and (not seen_pending or frame.mode == 1):
            assert env.current_agent_index() == 0
            view = LegacyHeroObservation.model_validate(decision_surface_view(env, 0))
            assert view.player_controls
            control = view.player_controls[0]
            assert control.whole_turn
            text = capture_text_decision(env).text
            for frames in (False, True):
                graph = _policy_input(env, viewer=0, card_frames=frames)
                [program] = [
                    program
                    for edge in graph.edges
                    if relation(edge, "Affects")
                    for program in graph.nodes[edge.source].programs
                    if word("variant", "Effect::ControlPlayer") in program
                ]
                assert (
                    word("field", "player_control_active") in program
                ) == control.active
            if frame.mode == 0:
                assert frame.decision == 6
                assert control.extra_turn_after and not control.active
                assert "during their next turn" + promise in text
                seen_pending = True
            else:
                assert seen_pending and frame.decision == 2
                assert control.effective and not control.extra_turn_after
                assert "Will take 1 extra turn(s) after this one." in text
                assert "during this turn" in text and promise not in text
                assert any(c.name == "Gray Ogre" for c in view.agent.inspected or [])
                assert view.opponent.hand == []
                for frames in (False, True):
                    actor = _policy_input(env, viewer=0, card_frames=frames)
                    waiting = _policy_input(env, viewer=1, card_frames=frames)
                    assert len(offer_edges(actor)) == len(raw.action_space.actions) > 0
                    assert not offer_edges(waiting)
                return
        _choose(env, managym.ActionEnum.PRIORITY_PASS_PRIORITY)
    raise AssertionError("Emrakul's controlled turn was not reached")
