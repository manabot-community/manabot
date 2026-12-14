"""Pooled mana classes retain qualifiers and shared learning-token programs."""

import json

from manabot.semantic.text_observation import capture_text_decision, submit_response
from manabot.verify.text_observation import priority_root
import managym
from managym._managym import _policy_input
from managym.enums import ActionEnum
from managym.experience import LegacyPlayerView
from managym.experience_projection import serialize_observation

# Integer tokens: a program of literals needs no vocabulary.
_PROGRAM = [[4, 0], [4, 1], [4, 2]]


def test_combat_mana_without_qualifiers_round_trips_and_projects_absence() -> None:
    env = managym.Env(seed=163, skip_trivial=False)
    env.reset(
        [
            managym.authored_deck_setup("elemental-temur-v1", key)
            for key in ("temur_left", "temur_right")
        ]
    )
    payload = json.loads(env.observation_for_player(0).toJSON())
    payload["agent"]["pooled_mana_classes"] = [
        {
            "combat": True,
            "mana": [0, 0, 0, 0, 1, 0],
            "program": _PROGRAM,
        }
    ]
    obs = managym.Observation.from_json(json.dumps(payload))
    native_class = obs.agent.pooled_mana_classes[0]
    assert isinstance(native_class, managym.PooledManaClass)
    assert native_class.effect is None
    assert native_class.restriction is None
    serialized = json.loads(obs.toJSON())["agent"]["pooled_mana_classes"][0]
    assert "effect" not in serialized and "restriction" not in serialized
    view = serialize_observation(obs, include_details=True)["agent"]
    expected = {"mana": [0, 0, 0, 0, 1, 0], "combat": True}
    assert view["pooled_mana_classes"] == [expected]
    parsed = LegacyPlayerView.model_validate(view)
    assert parsed.model_dump(mode="json")["pooled_mana_classes"] == [expected]


def _assert_offers(env: managym.Env, obs: managym.Observation) -> None:
    graph = _policy_input(env, viewer=obs.agent.player_index)
    offers = [edge.offered for edge in graph.edges if edge.offered is not None]
    assert offers == list(range(len(obs.action_space.actions)))


def test_animal_attendant_mana_and_cast_receipt_reach_input_and_text() -> None:
    env = priority_root(
        ("Uncle's Musings",),
        ("Animal Attendant", "Forest", "Forest", "Island", "Plains"),
        mana_floats="all",
    )
    owner = env.current_agent_index()
    assert owner is not None
    decision = capture_text_decision(env)
    activation = next(
        action
        for action in decision.actions
        if "Tap for mana" in action.description
        and "Animal Attendant" in action.description
    )
    submit_response(env, decision, activation.reference)
    modes = capture_text_decision(env)
    green = next(action for action in modes.actions if "{G}" in action.description)
    submit_response(env, modes, green.reference)

    # The Attendant's green counts as ordinary mana and names its rider.
    obs = env.observation_for_player(owner)
    assert list(obs.agent.mana) == [0, 0, 0, 0, 1, 0]
    assert [list(pooled.mana) for pooled in obs.agent.pooled_mana_classes] == [
        [0, 0, 0, 0, 1, 0]
    ]
    (pooled,) = obs.agent.pooled_mana_classes
    for viewer in (owner, 1 - owner):
        graph = _policy_input(env, viewer=viewer)
        assert pooled.program in graph.nodes[viewer ^ owner].programs
        assert pooled.program not in graph.nodes[1 - (viewer ^ owner)].programs
    _assert_offers(env, obs)
    assert (
        "Of the mana above: G 1; puts a +1/+1 counter on a non-Human creature spell it casts; expires at step end."
        in capture_text_decision(env).text
    )

    # Converge reads the mana spent: the receipt is on the stack frame.
    cast = next(
        index
        for index, action in enumerate(obs.action_space.actions)
        if int(action.action_type) == ActionEnum.PRIORITY_CAST_SPELL
    )
    env.step(cast)
    for _ in range(8):
        # The spell is on the stack from its announcement (CR 601.2a); it is
        # cast once nothing is left to pay.
        obs = env.observation_for_player(owner)
        pay = next(
            (
                index
                for index, action in enumerate(obs.action_space.actions)
                if int(action.action_type)
                in (ActionEnum.PAY_COST, ActionEnum.CHOOSE_MODE)
            ),
            None,
        )
        if pay is None:
            break
        _assert_offers(env, obs)
        env.step(pay)
    else:
        raise AssertionError("Uncle's Musings was not paid for")
    assert obs.stack_objects
    actor = env.current_agent_index()
    assert actor is not None
    for viewer in (owner, 1 - owner):
        obs = env.observation_for_player(viewer)
        assert obs.continuation[0].kind == 1
        assert obs.continuation[0].effect_execution
        _assert_offers(env, obs)
    assert "mana spent" in capture_text_decision(env).text


def test_spending_choices_share_policy_text_and_academy_observations() -> None:
    env = priority_root(
        ("Uncle's Musings",), ("Animal Attendant",) * 5, mana_floats="all"
    )
    for symbol in ("W", "U", "G", "G", "G"):
        decision = capture_text_decision(env)
        activate = next(
            a
            for a in decision.actions
            if "Tap for mana" in a.description and "Animal Attendant" in a.description
        )
        submit_response(env, decision, activate.reference)
        decision = capture_text_decision(env)
        output = next(a for a in decision.actions if f"{{{symbol}}}" in a.description)
        submit_response(env, decision, output.reference)
    decision = capture_text_decision(env)
    cast = next(
        a
        for a in decision.actions
        if "Cast" in a.description and "Uncle's Musings" in a.description
    )
    submit_response(env, decision, cast.reference)
    owner = env.current_agent_index()
    assert owner is not None
    obs = env.observation_for_player(owner)
    _assert_offers(env, obs)
    assert obs.continuation[-1].decision == 31
    text = capture_text_decision(env)
    assert len(text.actions) == 3
    assert all(
        "Spend" in a.description
        and "puts" in a.description
        and "expires" in a.description
        for a in text.actions
    )
    view = serialize_observation(obs, include_details=True)
    LegacyPlayerView.model_validate(view["agent"])
    pools = view["agent"]["pooled_mana_classes"]
    assert pools[0]["effect"]
    assert "restriction" not in pools[0]
    assert pools[0]["combat"] is False
    # Every selectable unit, not just the aggregate colors, reaches the
    # policy's closed runtime vocabulary through the execution program.
    vocabulary = {(kind, value) for kind, _, value in managym.runtime_tokens()}
    catalog = managym.catalog_tokens()
    vocabulary.update(zip(catalog["token_kind"], catalog["token_value"], strict=True))
    for frame in obs.continuation:
        for kind, value in frame.effect_execution:
            assert kind in (4, 5, 8) or (kind, value) in vocabulary

    for symbol in ("W", "U"):
        decision = capture_text_decision(env)
        choice = next(a for a in decision.actions if f"{{{symbol}}}" in a.description)
        submit_response(env, decision, choice.reference)
        actor = env.current_agent_index()
        assert actor is not None
        _assert_offers(env, env.observation_for_player(actor))
    assert env.observation_for_player(owner).stack_objects
