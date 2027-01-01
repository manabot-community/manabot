"""The native decision surface survives Commands, recovery, SQLite and Replay."""

from copy import deepcopy
from dataclasses import asdict
import json
from pathlib import Path

import pytest

from manabot.semantic.text_observation import capture_text_decision
from manabot.sim.frames import VIEWER_FRAME_VERSION, recorded_viewer_frame
from manabot.verify.text_observation import priority_root, reset_to_first_main
import managym
from managym.academy.presentation import PresentationProjector
from managym.academy.recording import Recording
from managym.academy.server import GameSession, viewer_view
from managym.academy.trace import GameConfig, Trace, TraceEvent
from managym.bots import BeliefSummary, BotDecision, PolicyFactor
from managym.decision import DecisionFrame
from managym.experience import (
    Command,
    ExperienceFrame,
    InteractionOffer,
)
from managym.experience_projection import (
    decision_surface_view,
    label_offers_in_context,
    seat_hand_view,
    serialize_observation,
)
from tests.academy.recordings import choices


def _frame(session: GameSession) -> ExperienceFrame:
    return ExperienceFrame.model_validate(
        session.current_recovery("reconnect")["frame"]
    )


def _command(frame: ExperienceFrame, offer: InteractionOffer, identity: str) -> Command:
    assert frame.prompt is not None
    return Command(
        command_id=identity,
        match_id=frame.match_id,
        expected_revision=frame.revision,
        prompt_id=frame.prompt.id,
        offer_id=offer.id,
    )


def _choose(
    session: GameSession, frame: ExperienceFrame, offer: InteractionOffer
) -> ExperienceFrame:
    command = _command(frame, offer, f"surface.{frame.revision}")
    result = session.hero_command(command.model_dump(mode="json"))
    assert result["status"] == "accepted"
    following = ExperienceFrame.model_validate(result["update"]["frame"])
    digest = session.env.state_digest()
    assert _frame(session) == following
    assert [entry.id for entry in following.projection.stack_objects] == [
        int(entry.stack_object_id)
        for entry in session.env.observation_for_player(0).stack_objects
    ]
    assert session.env.state_digest() == digest
    duplicate = session.hero_command(command.model_dump(mode="json"))
    assert duplicate["status"] == "duplicate"
    assert session.env.state_digest() == digest
    stale = command.model_copy(update={"command_id": f"stale.{frame.revision}"})
    rejected = session.hero_command(stale.model_dump(mode="json"))
    assert rejected["status"] == "rejected"
    assert rejected["rejection"]["code"] == "stale_revision"
    assert _frame(session) == following
    assert session.env.state_digest() == digest
    return following


def _label(frame: ExperienceFrame, label: str) -> InteractionOffer:
    return next(offer for offer in frame.offers if offer.label == label)


def _read_every_boundary(session: GameSession, revisions: list[int]) -> None:
    live_digest = session.env.state_digest()
    session._persist_attempt()
    saved = session.attempt_store.load(session.match_id)
    recording = Recording(session.match_id, saved)
    for revision in revisions:
        position = next(
            p
            for p in recording.positions
            if p.kind == "choice" and recording.metadata(p)["revision"] == revision
        )
        restored = recording.read(position.key)
        event = saved["events"][position.event_index]
        assert restored["decision"]["frame"]["projection"] == event["observation"]
        assert (
            restored["decision"]["offer_id"] == event["decision"]["command"]["offer_id"]
        )
        assert restored["observation"]["opponent"]["hand"] == []
    assert session.env.state_digest() == live_digest


def test_precision_forced_treasure_payment(tmp_path: Path) -> None:
    session = GameSession(tmp_path)
    try:
        initial = session.new_game({"demo": "precision"})
        frame = ExperienceFrame.model_validate(initial["recovery"]["frame"])
        permanents = {
            permanent.name: permanent
            for permanent in frame.projection.agent.battlefield
        }
        assert permanents["Callous Inspector"].types.is_creature
        assert permanents["Swamp"].types.is_land
        assert permanents["Treasure Token"].types.is_artifact
        assert permanents["Treasure Token"].is_token
        assert (
            session.attempt_store.metadata(session.trace_id)["origin"]
            == "automated_validation"
        )
        revisions: list[int] = []
        frame = _choose(session, frame, _label(frame, "Cast Deadly Precision"))
        assert frame.projection.decision_context.stage == "targets"
        targets = [
            offer
            for offer in frame.offers
            if offer.action_type == "CHOOSE_TARGET"
            and offer.subjects[0].object.label == "Callous Inspector"
        ]
        assert len(targets) >= 2
        assert len({offer.subjects[0].object.entity_id for offer in targets}) == len(
            targets
        )
        victim = targets[0].subjects[0].object.entity_id
        frame = _choose(session, frame, targets[0])
        context = frame.projection.decision_context
        assert context.stage == "additional_cost"
        assert context.targets[0].object.entity_id == victim
        sacrifice = next(
            offer
            for offer in frame.offers
            if offer.action_type == "SELECT_CARD"
            and offer.subjects[0].object.entity_id == victim
        )
        assert (
            sacrifice.subjects[0].object.display_id
            == context.targets[0].object.display_id
        )
        revisions.append(frame.revision)
        frame = _choose(session, frame, sacrifice)
        # Treasure is the only mana source left, so its activation, {B} and the
        # final payment are forced; native skipping commits them in order.
        context = frame.projection.decision_context
        assert context.stage not in {"payment", "mana_color"}
        assert not any(
            card.name == "Treasure Token" for card in frame.projection.agent.battlefield
        )
        facts = context.recent_facts
        treasure = next(
            i for i, fact in enumerate(facts) if "sacrificed Treasure" in fact
        )
        assert any(
            "Deadly Precision was cast" in fact for fact in facts[treasure + 1 :]
        )
        assert all(len(row.decision["frame"]["offers"]) > 1 for row in choices(session))
        # The other viewer receives public pools, no pending private context,
        # private hand, or inspection candidates from the acting player.
        other = viewer_view(
            session.env.observation_for_player(1), 1, winner=None, include_details=True
        )
        assert other["opponent"]["hand"] == []
        assert not other["opponent"].get("inspected")
        public_context = json.loads(session.env.decision_context_json(1))
        assert public_context["actor"] == 0
        assert public_context["source"] is None
        assert public_context["targets"] == []
        assert public_context["reserved_sacrifice"] is None
        _read_every_boundary(session, revisions)
    finally:
        session.close("test")


def test_precision_four_mana_branch(tmp_path: Path) -> None:
    """Paying {4} instead of sacrificing is announced as a mode before
    targets (CR 601.2b); the spell then costs five Swamps and sacrifices
    nothing for its cost."""
    session = GameSession(tmp_path)
    try:
        frame = ExperienceFrame.model_validate(
            session.new_game({"demo": "precision-mana"})["recovery"]["frame"]
        )
        revisions = [frame.revision]
        frame = _choose(session, frame, _label(frame, "Cast Deadly Precision"))
        assert frame.projection.decision_context.stage == "additional_cost"
        assert {offer.label for offer in frame.offers} == {
            "Pay {4}",
            "Sacrifice (artifact or creature) a permanent",
        }
        revisions.append(frame.revision)
        frame = _choose(session, frame, _label(frame, "Pay {4}"))
        if frame.action_space == "CHOOSE_TARGET":
            revisions.append(frame.revision)
            frame = _choose(
                session,
                frame,
                next(o for o in frame.offers if o.action_type == "CHOOSE_TARGET"),
            )
        agent = frame.projection.agent
        swamps = [card for card in agent.battlefield if card.name == "Swamp"]
        assert len(swamps) == 5 and all(card.tapped for card in swamps)
        assert "Deadly Precision" in [card.name for card in agent.graveyard]
        # Of the two Inspectors, only the destroyed target died (and
        # investigated); paying {4} sacrificed nothing.
        assert [card.name for card in agent.battlefield].count("Callous Inspector") == 1
        assert [card.name for card in agent.graveyard].count("Callous Inspector") == 1
        assert "Clue Token" in [card.name for card in agent.battlefield]
        _read_every_boundary(session, revisions)
    finally:
        session.close("test")


def test_imported_replay_rejects_private_inspection(tmp_path: Path) -> None:
    session = GameSession(tmp_path)
    try:
        frame = ExperienceFrame.model_validate(
            session.new_game({"demo": "precision"})["recovery"]["frame"]
        )
        _choose(session, frame, _label(frame, "Cast Deadly Precision"))
        payload = deepcopy(session.attempt_store.load(session.match_id))
        event = payload["events"][-1]
        # A retained choice must never supply the other seat's inspection.
        event["observation"]["opponent"]["inspected"] = [
            event["observation"]["agent"]["hand"][0]
        ]
        with pytest.raises(ValueError, match="opponent-private"):
            Recording(session.match_id, payload)
    finally:
        session.close("test")


def test_trace_record_preserves_nested_policy_evidence() -> None:
    trace = Trace(
        config=GameConfig({"Island": 40}, {"Plains": 40}, "random", seed=0),
        events=[
            TraceEvent(
                actor="hero",
                observation={"agent": {"hand": []}},
                actions=[],
                action=0,
                action_description="Pass",
                reward=0.0,
                bot_decision=BotDecision(
                    0,
                    factors=[PolicyFactor(0, [1.0], 0.5)],
                    belief=BeliefSummary("model", "digest", 1.0, 1),
                ),
            )
        ],
        final_observation={},
        winner=None,
        end_reason="active",
        timestamp="fixed",
    )
    expected = asdict(trace)
    expected.pop("frame_identity")
    expected.pop("recording_import")
    expected.pop("played_from")
    expected.pop("hosted_fallbacks")
    expected.pop("seat_swaps")
    for omitted in ("boards", "opponent_hand", "revision", "decision", "digest"):
        expected["events"][0].pop(omitted)
    expected.pop("final_opponent_hand")
    expected.pop("final_digest")
    expected.pop("pitfight_result")
    expected["events"][0].pop("analysis_shown")
    expected["events"][0].pop("open_hands")
    expected["config"].pop("hosted_mode")
    expected["config"].pop("open_hands")
    expected["config"].pop("pitfight")
    expected["config"].pop("mana_payment")
    expected["config"].pop("mana_floats")
    expected["config"].pop("hero_deck_pool")
    expected["config"].pop("villain_deck_pool")
    expected["mana_payment"] = ["manual", "manual"]
    expected["mana_floats"] = ["off", "off"]
    assert trace.to_record() == expected
    assert json.loads(json.dumps(trace.to_record())) == json.loads(json.dumps(expected))


def test_permanent_details_in_recovery_after_a_lesson_resolves(tmp_path: Path) -> None:
    env = priority_root(
        ("Firebending Lesson",),
        ("Platypus-Bear", "Mountain", "Fire Nation Cadets"),
        opponent=("Mai, Jaded Edge",),
    )
    session = GameSession(tmp_path)
    try:
        session.env = env
        session.obs = env.observation_for_player(0)
        initial = _frame(session).projection
        bear, _, cadets = initial.agent.battlefield
        assert bear.keyword_grants == {}  # Its Defender comes from its own face.
        assert not bear.attacks_despite_defender
        assert not cadets.keyword_abilities
        assert initial.opponent.battlefield[0].keyword_abilities[0].label == "Prowess"

        cast = next(
            i
            for i, action in enumerate(session.obs.action_space.actions)
            if action.action_type == managym.ActionEnum.PRIORITY_CAST_SPELL
        )
        targets = env.step(cast)[0].action_space.actions
        target = next(
            i for i, action in enumerate(targets) if action.focus == [bear.id]
        )
        session.obs = env.step(target)[0]
        for _ in range(2):
            (action,) = session.obs.action_space.actions
            assert action.action_type == managym.ActionEnum.PRIORITY_PASS_PRIORITY
            session.obs = env.step(0)[0]

        # Same public permanent ids and abilities from the other seat on reconnect.
        session.human_seat = 1
        board = _frame(session).projection.opponent.battlefield
        assert board[0].id == bear.id and board[0].attacks_despite_defender
        assert board[2].id == cadets.id
        assert [a.model_dump() for a in board[2].keyword_abilities] == [
            {"label": "Firebending 2"}
        ]

        # Academy adds effective abilities to its view of the native board.
        plain = serialize_observation(env.observation_for_player(0))["agent"][
            "battlefield"
        ]
        assert [permanent["id"] for permanent in plain] == [card.id for card in board]
        assert "attacks_despite_defender" not in plain[0]
        assert "keyword_abilities" not in plain[2]

        details = env.permanent_details_json(0)
        hidden = env.observation_for_player(1).toJSON()
        env.determinize(seed=71, perspective=0)
        assert env.observation_for_player(1).toJSON() != hidden
        assert env.permanent_details_json(0) == details
    finally:
        session.close("session_closed")


def test_decision_surface_keys_same_named_tokens_by_definition() -> None:
    env = priority_root(("Deadly Precision",), ("Swamp",))
    seat = env.current_agent_index()
    assert seat is not None
    keys = ("token.monk_1_1_w_prowess", "token.monk")
    env.edit_game_state([managym.GameStateEdit.create_token(key, seat) for key in keys])

    for viewer, side in ((seat, "agent"), (1 - seat, "opponent")):
        board = decision_surface_view(env, viewer)
        assert {
            permanent["definition_key"]
            for permanent in board[side]["battlefield"]
            if permanent["name"] == "Monk Token"
        } == set(keys)
        plain = serialize_observation(env.observation_for_player(viewer))
        assert all("definition_key" not in p for p in plain[side]["battlefield"])
        assert all("definition_key" not in card for card in plain["agent"]["hand"])
        assert board["opponent"]["hand"] == []

    (spell,) = decision_surface_view(env, seat)["agent"]["hand"]
    assert spell["name"] == "Deadly Precision"
    assert spell["definition_key"] == "tla.deadly_precision"


def _miracle_draw() -> managym.Env:
    # Seed 23 draws two Bolts with Divination. Only the first gets a reveal.
    env = managym.Env(seed=23, skip_trivial=False)
    deck = {
        "Lightning Bolt": 50,
        "Mountain": 4,
        "Lorehold, the Historian": 4,
        "Divination": 4,
        "Island": 4,
    }
    setup = managym.GameSetup([managym.PlayerConfig(name, deck) for name in ("a", "b")])
    assert reset_to_first_main(env, setup) == 0
    env.scenario_clear_hand(0)
    for name in ("Lorehold, the Historian", *("Island",) * 3, *("Mountain",) * 3):
        env.scenario_force_battlefield(0, name, ready=True)
    env.scenario_force_card_in_hand(0, "Divination")
    env.scenario_refresh()
    env.enable_presentation()
    _take_action(env, action_type=managym.ActionEnum.PRIORITY_CAST_SPELL)
    _take_action(env, action_type=managym.ActionEnum.PAY_COST)
    _resolve_top(env)
    return env


def test_miracle_reveal_prompt_and_decline_keep_the_draw_private() -> None:
    env = _miracle_draw()
    assert decision_surface_view(env, 0)["decision_context"]["stage"] == "miracle"
    for decline in (False, True):
        if decline:
            _take_action(env, description="Don't reveal")
        board = decision_surface_view(env, 1)
        # Divination itself remains on the stack while its first draw pauses.
        assert [entry["label"] for entry in board["stack_objects"]] == (
            [] if decline else ["Divination"]
        )
        assert not board["opponent"]["hand"]
        assert not board["opponent"].get("known_hand")
        assert not board["agent"].get("inspected")
        assert "Lightning Bolt" not in env.presentation_facts_json(1)


def test_miracle_stack_loses_its_face_when_the_revealed_copy_leaves() -> None:
    env = _miracle_draw()
    (card,) = seat_hand_view(env, 0)
    _take_action(env, description="Reveal for miracle")
    _take_action(
        env, action_type=managym.ActionEnum.PRIORITY_CAST_SPELL, target=card["id"]
    )
    env.step(0)
    for viewer in (0, 1):
        entries = decision_surface_view(env, viewer)["stack_objects"]
        (trigger,) = [row for row in entries if row["kind"] == "triggered_ability"]
        assert "source_object" not in trigger
    assert not decision_surface_view(env, 1)["agent"].get("inspected")
    _take_action(env, action_type=managym.ActionEnum.PRIORITY_PASS_PRIORITY)
    assert "owner Opponent; zone hand" not in capture_text_decision(env).text


def test_miracle_stack_and_history_share_only_the_revealed_copy() -> None:
    env = _miracle_draw()
    (card,) = seat_hand_view(env, 0)
    _take_action(env, description="Reveal for miracle")
    (own,) = decision_surface_view(env, 0)["stack_objects"]
    assert own["source_object"] == card["id"]

    def check_reveal(position: managym.Env) -> None:
        board = decision_surface_view(position, 1)
        assert own in board["stack_objects"]
        assert board["opponent"]["hand"] == []
        (seen,) = board["agent"]["inspected"]
        assert seen["id"] == card["id"]
        assert seen["definition_key"] == card["definition_key"]

    check_reveal(env)
    space = json.loads(env.possible_world_space_json(1))
    check_reveal(env.materialize_possible_world(1, space["identity"], 0, 42))
    branch = env.clone_env()
    branch.determinize(42, perspective=1)
    check_reveal(branch)
    _resolve_top(branch)
    _take_action(branch, description="Cast Lightning Bolt", target=card["id"])

    # Cast the other copy in response. The revealed appearance stays in hand.
    (second,) = [row for row in seat_hand_view(env, 0) if row["id"] != card["id"]]
    _take_action(
        env, action_type=managym.ActionEnum.PRIORITY_CAST_SPELL, target=second["id"]
    )
    env.step(0)  # Target the first player.
    check_reveal(env)
    _take_action(env, action_type=managym.ActionEnum.PRIORITY_PASS_PRIORITY)
    assert "owner Opponent; zone hand" in capture_text_decision(env).text
    _take_action(env, action_type=managym.ActionEnum.PRIORITY_PASS_PRIORITY)
    _resolve_top(env)
    _take_action(env, action_type=managym.ActionEnum.DECLINE_CHOICE)
    assert not decision_surface_view(env, 1)["agent"].get("inspected")
    for viewer in (0, 1):
        events = PresentationProjector().project(
            env.presentation_facts_json(viewer),
            from_revision=0,
            to_revision=1,
            caused_by=None,
        )
        lines = [event for event in events if event["kind"].get("stack") == own["id"]]
        assert [line["kind"]["kind"] for line in lines] == [
            "triggered",
            "ability_resolved",
        ]
        for line in lines:
            labels = line["labels"]
            assert labels["stack_keys"][str(own["id"])] == card["definition_key"]
            assert line["kind"]["source"]["entity"] == card["id"]


def test_a_miracle_reveal_is_not_offered_as_a_payment() -> None:
    offers = [{"action_type": "PAY_COST", "verb": "pay"}]
    label_offers_in_context(offers, {"stage": "resolution_payment"})
    assert offers[0]["verb"] == "pay"
    # A client submits a "pay" offer by default; revealing must be asked for.
    label_offers_in_context(offers, {"stage": "miracle"})
    assert offers[0]["verb"] == "choose"


def test_board_definition_key_parity_through_morph_foretell_and_resolution() -> None:
    env = priority_root(
        ("Grim Haruspex", "Sozin's Comet", "Lightning Bolt"),
        ("Mountain",) * 6 + ("Gray Ogre",),
    )
    seat = env.current_agent_index()
    assert seat is not None
    env.edit_game_state(
        [managym.GameStateEdit.move_card(seat, "Mountain", "exile", "library")]
    )
    manifest = {
        definition["card_def_id"]: definition["key"]
        for definition in env.content_pack_manifest()["definitions"]
    }

    def check_boards(*, morph_on_stack: int | None = None) -> None:
        for viewer in (seat, 1 - seat):
            board = decision_surface_view(env, viewer)
            observation = env.observation_for_player(viewer)
            permanent_definitions = {
                permanent.id: permanent.registry_key
                for permanent in observation.agent_permanents
                + observation.opponent_permanents
            }
            keys = env._board_definition_keys(viewer)
            assert seat_hand_view(env, viewer) == [
                {**row, "definition_key": manifest[row["registry_key"]]}
                for row in serialize_observation(observation)["agent"]["hand"]
            ]
            assert board["opponent"]["hand"] == []
            for side in ("agent", "opponent"):
                for zone in ("battlefield", "hand", "graveyard", "exile", "stack"):
                    for row in board[side][zone]:
                        if row.get("face_down") or row["id"] == morph_on_stack:
                            assert "definition_key" not in row
                            assert row["id"] not in keys
                        else:
                            definition = (
                                permanent_definitions[row["id"]]
                                if zone == "battlefield"
                                else row["registry_key"]
                            )
                            assert row["definition_key"] == manifest[definition]

    check_boards()
    _take_action(env, description="Foretell Sozin's Comet")
    decision = DecisionFrame.from_json(env.semantic_decision_frame_json())
    morph_offer = next(
        offer
        for offer in decision.offers
        if offer["label"] == "Cast Grim Haruspex face down for {3}"
    )
    assert morph_offer.get("public_commitment") is None
    _take_action(env, description="Cast Grim Haruspex face down for {3}")
    (morph,) = env.observation_for_player(seat).stack_objects
    for viewer, side in ((seat, "agent"), (1 - seat, "opponent")):
        board = decision_surface_view(env, viewer)
        (row,) = board[side]["stack"]
        assert row["id"] == morph.stack_object_id
        assert row["registry_key"] == 0xFFFF_FFFF
        observation = env.observation_for_player(viewer)
        live = viewer_view(observation, viewer, winner=None)
        assert live[side]["stack"][0]["registry_key"] == 0xFFFF_FFFF
        assert "definition_key" not in row
    actor = env.current_agent_index()
    assert actor is not None
    raw = env.observation_for_player(actor)
    frame = recorded_viewer_frame(
        {"match_id": "morph", "viewer_frame_version": VIEWER_FRAME_VERSION}, raw, env, 1
    )
    side = "agent" if raw.agent.player_index == seat else "opponent"
    assert frame["projection"][side]["stack"][0]["registry_key"] == 0xFFFF_FFFF
    check_boards(morph_on_stack=morph.stack_object_id)
    _resolve_top(env)

    board = decision_surface_view(env, seat)
    (foretold,) = [row for row in board["agent"]["exile"] if row.get("face_down")]
    assert foretold["name"] == "Sozin's Comet"
    assert any(row.get("face_down") for row in board["agent"]["battlefield"])
    assert all(
        row["id"] != foretold["id"]
        for row in decision_surface_view(env, 1 - seat)["opponent"]["exile"]
    )

    _take_action(env, action_type=managym.ActionEnum.PRIORITY_CAST_SPELL)
    (ogre,) = [
        row for row in board["agent"]["battlefield"] if row["name"] == "Gray Ogre"
    ]
    _take_action(env, action_type=managym.ActionEnum.CHOOSE_TARGET, target=ogre["id"])
    (bolt,) = decision_surface_view(env, seat)["agent"]["stack"]
    assert bolt["name"] == "Lightning Bolt"
    check_boards()
    _resolve_top(env)
    assert {
        row["name"] for row in decision_surface_view(env, seat)["agent"]["graveyard"]
    } == {"Gray Ogre", "Lightning Bolt"}
    check_boards()

    keys = env._board_definition_keys(seat)
    other_hand = seat_hand_view(env, 1 - seat)
    env.determinize(seed=71, perspective=seat)
    assert seat_hand_view(env, 1 - seat) != other_hand
    assert env._board_definition_keys(seat) == keys


def test_renamed_copy_keeps_its_copied_definition_key_on_the_board() -> None:
    name = "Chameleon, Master of Disguise"
    env = priority_root((name,), ("Island",) * 4 + ("Gray Ogre",))
    seat = env.current_agent_index()
    assert seat is not None
    _take_action(env, action_type=managym.ActionEnum.PRIORITY_CAST_SPELL)
    _resolve_top(env)
    _take_action(env, action_type=managym.ActionEnum.CHOOSE_TARGET)
    for viewer, side in ((seat, "agent"), (1 - seat, "opponent")):
        field = decision_surface_view(env, viewer)[side]["battlefield"]
        (copy,) = [row for row in field if row["name"] == name]
        assert copy["copy_of"]["name"] == "Gray Ogre"
        assert copy["definition_key"] == "lea.gray_ogre"


def _take_action(
    env: managym.Env,
    *,
    action_type: managym.ActionEnum | None = None,
    description: str | None = None,
    target: int | None = None,
) -> None:
    actions = env.decision_observation().action_space.actions
    (index,) = [
        index
        for index, action in enumerate(actions)
        if (action_type is None or action.action_type == action_type)
        and (description is None or action.description == description)
        and (target is None or action.focus == [target])
    ]
    env.step(index)


def _resolve_top(env: managym.Env) -> None:
    for _ in range(2):
        _take_action(env, action_type=managym.ActionEnum.PRIORITY_PASS_PRIORITY)


def test_channel_payment_remains_a_deliberate_academy_offer(tmp_path: Path) -> None:
    env = priority_root(
        ("Channel", "Sol Ring"), ("Forest", "Forest"), mana_floats="all"
    )
    frame = DecisionFrame.from_json(env.semantic_decision_frame_json())
    channel = next(
        offer
        for offer in frame.offers
        if offer.get("public_commitment") == {"kind": "cast", "card": "Channel"}
    )
    env.step(channel["id"])
    for verb in ("pay_cost", "pass_priority", "pass_priority", "cast"):
        frame = DecisionFrame.from_json(env.semantic_decision_frame_json())
        env.step(frame.find_verb(verb)["id"])

    obs = env.decision_observation()
    session = GameSession(tmp_path)
    session.env = env
    session.human_seat = obs.agent.player_index
    context = session._build_decision_context(obs, viewer=session.human_seat)
    frame = ExperienceFrame.model_validate(context.frame)
    life = next(offer for offer in frame.offers if offer.label == "Pay 1 life: Add {C}")
    assert life.verb == "special"
    assert not any(offer.verb == "pay" for offer in frame.offers)
    assert any(
        effect.modification == "PayLifeToAddMana"
        for effect in frame.projection.agent.effects
    )


def _recorded_board(env: managym.Env) -> dict:
    board = decision_surface_view(env, 0)
    payload = {"config": {"human_seat": 0}, "events": [], "final_observation": board}
    recording = Recording("cube", json.loads(json.dumps(payload)))
    restored = recording.read("latest")["observation"]
    assert restored["opponent"]["hand"] == []
    return restored


def test_recorded_room_unlock_focus_and_door() -> None:
    room = "Spiked Corridor // Torture Pit"
    env = priority_root((), (room,) + ("Mountain",) * 4)
    before = _recorded_board(env)["agent"]["battlefield"]
    [room_id] = [p["id"] for p in before if p["name"] != "Mountain"]
    [unlock] = [
        i
        for i, action in enumerate(env.decision_observation().action_space.actions)
        if (action.description or "").startswith("Unlock Torture Pit")
        and action.focus == [room_id]
    ]
    env.step(unlock)
    _take_action(env, action_type=managym.ActionEnum.PAY_COST)
    after = _recorded_board(env)["agent"]["battlefield"]
    [opened] = [p for p in after if p["id"] == room_id]
    assert opened["designations"] == ["right_door_unlocked"]


def test_recorded_siege_distinguishes_starting_and_remaining_defense() -> None:
    name = "Invasion of Gobakhan"
    env = priority_root((name,), ("Plains",) * 2)
    assert _recorded_board(env)["agent"]["hand"][0]["printed_defense"] == 3
    _take_action(env, action_type=managym.ActionEnum.PRIORITY_CAST_SPELL)
    _resolve_top(env)
    [battle] = [
        p for p in _recorded_board(env)["agent"]["battlefield"] if p["name"] == name
    ]
    assert battle["printed_defense"] == battle["counters"]["defense"] == 3


@pytest.mark.parametrize(
    ("name", "land", "count", "field"),
    [
        ("Emberwilde Captain", "Mountain", 4, "monarch"),
        ("Samwise the Stouthearted", "Plains", 2, "ring_temptations"),
    ],
)
def test_recorded_player_designations(name, land, count, field) -> None:
    env = priority_root((name,), (land,) * count)
    _take_action(env, action_type=managym.ActionEnum.PRIORITY_CAST_SPELL)
    _resolve_top(env)
    _resolve_top(env)
    if (
        env.decision_observation().action_space.action_space_type
        == managym.ActionSpaceEnum.LOOK_AND_SELECT
    ):
        _take_action(env, action_type=managym.ActionEnum.SELECT_CARD)
    player = _recorded_board(env)["agent"]
    if field == "monarch":
        assert player["monarch"] is True
    else:
        assert player["ring_temptations"] == 1
        assert any(
            "ring_bearer" in p.get("designations", []) for p in player["battlefield"]
        )


def test_recorded_emrakul_control_promises_an_extra_turn() -> None:
    env = priority_root(("Emrakul, the Promised End",), ("Island",) * 13)
    _take_action(env, action_type=managym.ActionEnum.PRIORITY_CAST_SPELL)
    _take_action(env, action_type=managym.ActionEnum.CHOOSE_TARGET)
    _resolve_top(env)
    [control] = _recorded_board(env)["player_controls"]
    assert control["player"] == 1 and control["controller"] == 0
    assert control["extra_turn_after"] and not control["active"]


def test_recorded_buyback() -> None:
    env = priority_root(("Corpse Dance",), ("Swamp",) * 5)
    _take_action(env, action_type=managym.ActionEnum.PRIORITY_CAST_SPELL)
    _take_action(env, action_type=managym.ActionEnum.PAY_COST)
    assert _recorded_board(env)["stack_objects"][0]["buyback"]


def test_recorded_compleated_life_payment() -> None:
    env = priority_root(("Nissa, Ascended Animist",), ("Forest",) * 7)
    _take_action(env, action_type=managym.ActionEnum.PRIORITY_CAST_SPELL)
    for _ in range(2):
        _take_action(env, description="Pay 2 life for {G/P}")
    if any(
        a.action_type == managym.ActionEnum.PAY_COST
        for a in env.decision_observation().action_space.actions
    ):
        _take_action(env, action_type=managym.ActionEnum.PAY_COST)
    assert _recorded_board(env)["stack_objects"][0]["phyrexian_paid_with_life"] == 2


def test_recorded_splice() -> None:
    env = priority_root(
        ("Otherworldly Journey", "Through the Breach"),
        ("Gray Ogre", "Plains") + ("Mountain",) * 5,
    )
    journey = next(
        card
        for card in seat_hand_view(env, 0)
        if card["name"] == "Otherworldly Journey"
    )
    _take_action(
        env, action_type=managym.ActionEnum.PRIORITY_CAST_SPELL, target=journey["id"]
    )
    _take_action(env, action_type=managym.ActionEnum.SELECT_CARD)
    assert _recorded_board(env)["stack_objects"][0]["spliced_cards"] == [
        "Through the Breach"
    ]
