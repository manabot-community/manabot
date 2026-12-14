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
        "Of the mana above: G 1; spend effect: a +1/+1 counter on a non-Human creature spell it casts; expires at step end."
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
        ("Gray Ogre", "Cavern of Souls"), ("Mountain",) * 3, mana_floats="all"
    )

    def submit_matching(*phrases: str) -> None:
        decision = capture_text_decision(env)
        choice = next(
            action
            for action in decision.actions
            if all(phrase in action.description for phrase in phrases)
        )
        submit_response(env, decision, choice.reference)

    submit_matching("Play land", "Cavern of Souls")
    while True:
        decision = capture_text_decision(env)
        labels = [
            action.description.split("Native description: ")[-1]
            for action in decision.actions
        ]
        if "Choose Ogre" in labels:
            submit_response(
                env, decision, decision.actions[labels.index("Choose Ogre")].reference
            )
            break
        for label, action in zip(labels, decision.actions, strict=True):
            if label.startswith("Types "):
                first, last = label.removeprefix("Types ").split(" through ")
                if first <= "Ogre" <= last:
                    submit_response(env, decision, action.reference)
                    break
        else:
            raise AssertionError("Cavern did not offer Ogre")

    rider = "the spell can't be countered"
    submit_matching("Tap for mana", "Cavern of Souls", rider)
    submit_matching("{R}")
    for _ in range(3):
        submit_matching("Tap for mana", "Mountain")
    expiry_branch = env.clone_env()
    expiry_owner = expiry_branch.current_agent_index()
    assert expiry_owner is not None
    assert expiry_branch.observation_for_player(expiry_owner).agent.pooled_mana_classes
    for _ in range(2):
        decision = capture_text_decision(expiry_branch)
        passed = next(
            action
            for action in decision.actions
            if "Pass priority" in action.description
        )
        submit_response(expiry_branch, decision, passed.reference)
    assert not expiry_branch.observation_for_player(
        expiry_owner
    ).agent.pooled_mana_classes

    submit_matching("Cast", "Gray Ogre")
    owner = env.current_agent_index()
    assert owner is not None
    obs = env.observation_for_player(owner)
    _assert_offers(env, obs)
    assert obs.continuation[-1].decision == 31
    text = capture_text_decision(env)
    assert len(text.actions) == 2
    assert all(
        "Spend" in action.description and "expires at step end" in action.description
        for action in text.actions
    )
    assert sum(rider in action.description for action in text.actions) == 1
    view = serialize_observation(obs, include_details=True)
    LegacyPlayerView.model_validate(view["agent"])
    [pooled] = view["agent"]["pooled_mana_classes"]
    assert pooled["effect"] == rider
    assert "Ogre" in pooled["restriction"]
    assert pooled["combat"] is False
    # Every selectable unit, not just the aggregate colors, reaches the
    # policy's closed runtime vocabulary through the execution program.
    vocabulary = {(kind, value) for kind, _, value in managym.runtime_tokens()}
    catalog = managym.catalog_tokens()
    vocabulary.update(zip(catalog["token_kind"], catalog["token_value"], strict=True))
    for frame in obs.continuation:
        for kind, value in frame.effect_execution:
            assert kind in (4, 5, 8) or (kind, value) in vocabulary

    submit_matching("Spend", rider)
    assert env.observation_for_player(owner).stack_objects
    actor = env.current_agent_index()
    assert actor is not None
    _assert_offers(env, env.observation_for_player(actor))
    assert f"mana spent: {{R}}{{R}}{{R}}; {rider}" in capture_text_decision(env).text
