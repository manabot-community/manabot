"""Native enum mirrors, viewer wire history and live decision boundaries."""

import json

import pytest

from manabot.env.decision_settings import DecisionSettings
from manabot.policy.rows import PolicySpace
from manabot.verify.text_observation import priority_root
import managym
from managym.enums import (
    EventEntityKindEnum,
    EventTypeEnum,
    PhaseEnum,
    StepEnum,
    ZoneEnum,
)


@pytest.fixture(scope="session")
def player_configs():
    """Create consistent player configurations with minimal decks."""
    player_a = managym.PlayerConfig("Alice", {"Mountain": 10, "Gray Ogre": 20})
    player_b = managym.PlayerConfig("Bob", {"Forest": 10, "Llanowar Elves": 20})
    return [player_a, player_b]


@pytest.fixture
def env():
    """Create a fresh environment for each test."""
    return managym.Env()


@pytest.fixture
def observation(env, player_configs) -> managym.Observation:
    """Get a fresh observation from a newly reset environment."""
    obs, _ = env.reset(player_configs)
    return obs


class TestEnumParity:
    """Verify that our Python enums match the managym ones exactly."""

    @pytest.mark.parametrize(
        "py_enum, cpp_enum",
        [
            (ZoneEnum.LIBRARY, managym.ZoneEnum.LIBRARY),
            (ZoneEnum.HAND, managym.ZoneEnum.HAND),
            (ZoneEnum.BATTLEFIELD, managym.ZoneEnum.BATTLEFIELD),
            (ZoneEnum.GRAVEYARD, managym.ZoneEnum.GRAVEYARD),
            (ZoneEnum.STACK, managym.ZoneEnum.STACK),
            (ZoneEnum.EXILE, managym.ZoneEnum.EXILE),
            (ZoneEnum.COMMAND, managym.ZoneEnum.COMMAND),
        ],
    )
    def test_zone_enum(self, py_enum, cpp_enum):
        assert int(cpp_enum) == py_enum

    @pytest.mark.parametrize(
        "py_enum, cpp_enum",
        [
            (PhaseEnum.BEGINNING, managym.PhaseEnum.BEGINNING),
            (PhaseEnum.PRECOMBAT_MAIN, managym.PhaseEnum.PRECOMBAT_MAIN),
            (PhaseEnum.COMBAT, managym.PhaseEnum.COMBAT),
            (PhaseEnum.POSTCOMBAT_MAIN, managym.PhaseEnum.POSTCOMBAT_MAIN),
            (PhaseEnum.ENDING, managym.PhaseEnum.ENDING),
        ],
    )
    def test_phase_enum(self, py_enum, cpp_enum):
        assert int(cpp_enum) == py_enum

    @pytest.mark.parametrize(
        "py_enum, cpp_enum",
        [
            (StepEnum.BEGINNING_UNTAP, managym.StepEnum.BEGINNING_UNTAP),
            (StepEnum.BEGINNING_UPKEEP, managym.StepEnum.BEGINNING_UPKEEP),
            (StepEnum.BEGINNING_DRAW, managym.StepEnum.BEGINNING_DRAW),
            (StepEnum.PRECOMBAT_MAIN_STEP, managym.StepEnum.PRECOMBAT_MAIN_STEP),
            (StepEnum.COMBAT_BEGIN, managym.StepEnum.COMBAT_BEGIN),
            (
                StepEnum.COMBAT_DECLARE_ATTACKERS,
                managym.StepEnum.COMBAT_DECLARE_ATTACKERS,
            ),
            (
                StepEnum.COMBAT_DECLARE_BLOCKERS,
                managym.StepEnum.COMBAT_DECLARE_BLOCKERS,
            ),
            (
                StepEnum.COMBAT_FIRST_STRIKE_DAMAGE,
                managym.StepEnum.COMBAT_FIRST_STRIKE_DAMAGE,
            ),
            (StepEnum.COMBAT_DAMAGE, managym.StepEnum.COMBAT_DAMAGE),
            (StepEnum.COMBAT_END, managym.StepEnum.COMBAT_END),
            (StepEnum.POSTCOMBAT_MAIN_STEP, managym.StepEnum.POSTCOMBAT_MAIN_STEP),
            (StepEnum.ENDING_END, managym.StepEnum.ENDING_END),
            (StepEnum.ENDING_CLEANUP, managym.StepEnum.ENDING_CLEANUP),
        ],
    )
    def test_step_enum(self, py_enum, cpp_enum):
        assert int(cpp_enum) == py_enum

    @pytest.mark.parametrize(
        "py_enum, cpp_enum",
        [
            (EventTypeEnum.CARD_MOVED, managym.EventTypeEnum.CARD_MOVED),
            (EventTypeEnum.DAMAGE_DEALT, managym.EventTypeEnum.DAMAGE_DEALT),
            (EventTypeEnum.LIFE_CHANGED, managym.EventTypeEnum.LIFE_CHANGED),
            (EventTypeEnum.SPELL_CAST, managym.EventTypeEnum.SPELL_CAST),
            (EventTypeEnum.SPELL_RESOLVED, managym.EventTypeEnum.SPELL_RESOLVED),
            (EventTypeEnum.SPELL_COUNTERED, managym.EventTypeEnum.SPELL_COUNTERED),
            (
                EventTypeEnum.ABILITY_TRIGGERED,
                managym.EventTypeEnum.ABILITY_TRIGGERED,
            ),
            (
                EventTypeEnum.COMBAT_ATTACKERS_DECLARED,
                managym.EventTypeEnum.COMBAT_ATTACKERS_DECLARED,
            ),
            (
                EventTypeEnum.BLOCKERS_DECLARED,
                managym.EventTypeEnum.BLOCKERS_DECLARED,
            ),
            (
                EventTypeEnum.COMBAT_DAMAGE_DEALT,
                managym.EventTypeEnum.COMBAT_DAMAGE_DEALT,
            ),
            (
                EventTypeEnum.PERMANENTS_DIED,
                managym.EventTypeEnum.PERMANENTS_DIED,
            ),
            (EventTypeEnum.TURN_STARTED, managym.EventTypeEnum.TURN_STARTED),
        ],
    )
    def test_event_type_enum(self, py_enum, cpp_enum):
        assert int(cpp_enum) == py_enum

    @pytest.mark.parametrize(
        "py_enum, cpp_enum",
        [
            (EventEntityKindEnum.NONE, managym.EventEntityKindEnum.NONE),
            (EventEntityKindEnum.CARD, managym.EventEntityKindEnum.CARD),
            (EventEntityKindEnum.PERMANENT, managym.EventEntityKindEnum.PERMANENT),
            (EventEntityKindEnum.PLAYER, managym.EventEntityKindEnum.PLAYER),
            (EventEntityKindEnum.OBJECT, managym.EventEntityKindEnum.OBJECT),
        ],
    )
    def test_event_entity_kind_enum(self, py_enum, cpp_enum):
        assert int(cpp_enum) == py_enum


def test_retained_turn_codes_decode_to_rules_order(
    env: managym.Env,
    observation: managym.Observation,
) -> None:
    wire = json.loads(observation.toJSON())
    semantic = json.loads(env.semantic_observation_json(env.current_agent_index()))
    # Each tuple is in rules order. Its entries are the old wire codes.
    for field, enum, codes in (
        ("phase", PhaseEnum, (0, 1, 2, 3, 4)),
        ("step", StepEnum, (0, 1, 2, 3, 4, 5, 6, 12, 7, 8, 9, 10, 11)),
    ):
        for current, legacy in enumerate(codes):
            wire["turn"][field] = legacy
            semantic["viewer_state"]["turn"][field] = legacy
            managym.validate_observation_json(json.dumps(semantic))
            restored = managym.Observation.from_json(json.dumps(wire))
            assert int(getattr(restored.turn, field)) == current
            named = restored.toJSON()
            assert json.loads(named)["turn"][field] == enum(current).name
            assert managym.Observation.from_json(named).toJSON() == named


@pytest.mark.parametrize(
    ("field", "value"),
    [
        ("phase", 5),
        ("phase", False),
        ("step", 13),
        ("step", 1.0),
        ("step", None),
        ("step", "FirstStrikeCombatDamage"),
    ],
)
def test_invalid_turn_fields_are_rejected(
    observation: managym.Observation, field: str, value: object
) -> None:
    wire = json.loads(observation.toJSON())
    wire["turn"][field] = value
    with pytest.raises(ValueError):
        managym.Observation.from_json(json.dumps(wire))


def test_world_identity_names_the_installed_cards() -> None:
    assert set(managym.world_identity()) == {"card_digest"}


def test_public_history_round_trips_for_both_viewers() -> None:
    env = priority_root(("Mountain",), ())
    env.step(0)  # Play the only land. Its arrival has a public object reference.
    for viewer in (0, 1):
        text = env.observation_for_player(viewer).toJSON()
        assert managym.Observation.from_json(text).toJSON() == text
        historical = json.loads(text)
        assert len(historical["policy_history"]) == 1
        semantic = json.loads(env.semantic_observation_json(viewer))
        assert "policy_history" not in semantic["viewer_state"]
        semantic["viewer_state"]["policy_history"] = historical["policy_history"]
        with pytest.raises(ValueError, match="noncanonical viewer observation"):
            managym.validate_observation_json(json.dumps(semantic))
        oversized = {**historical, "policy_history": historical["policy_history"] * 33}
        with pytest.raises(ValueError, match="public policy history exceeds"):
            managym.Observation.from_json(json.dumps(oversized))
        del historical["policy_history"]
        restored = managym.Observation.from_json(json.dumps(historical))
        assert not json.loads(restored.toJSON()).get("policy_history")


def test_offer_limit_preserves_the_live_decision_and_freezes_retained_rows(
    env: managym.Env, observation: managym.Observation
) -> None:
    count = len(observation.action_space.actions)
    assert count > 1
    with pytest.raises(managym.ObservationCapacity, match=rf"actions {count} > 1"):
        PolicySpace(DecisionSettings(max_actions=1)).encode(env)
    prefix = PolicySpace(DecisionSettings(max_actions=1, action_overflow="first-legal"))
    retained = prefix.encode(env)
    assert retained.action_counts.tolist() == [1]
    assert retained.action_metadata[0][0, 0] == int(
        observation.action_space.actions[0].action_type
    )
    assert env.action_count() == count
    tables = retained.tables()
    env.step(0)
    assert retained.tables() == tables
    assert prefix.encode(env).tables() != tables
