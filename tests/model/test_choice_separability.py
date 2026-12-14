"""Native choices retain legal slots and distinct execution outcomes."""

from dataclasses import dataclass
from typing import Literal

import pytest

from manabot.policy.rows import PolicySpace
import managym
from tests.fixtures.action_cases import initial, reach
from tests.fixtures.trigger_order import ordering_root

ChoiceName = Literal[
    "land_pass",
    "cast_pass",
    "block_decline",
    "block_target",
    "scry",
    "pay_decline",
    "player_target",
    "look_select",
    "learn_discard",
    "waterbend",
    "convoke_or_mana",
    "trigger_order",
]
CHOICES: tuple[ChoiceName, ...] = (
    "land_pass",
    "cast_pass",
    "block_decline",
    "block_target",
    "scry",
    "pay_decline",
    "player_target",
    "look_select",
    "learn_discard",
    "waterbend",
    "convoke_or_mana",
    "trigger_order",
)


@dataclass
class NativeChoice:
    name: ChoiceName
    env: managym.Env
    raw: managym.Observation
    groups: tuple[tuple[int, ...], tuple[int, ...]]

    @property
    def candidates(self) -> tuple[int, int]:
        return self.groups[0][0], self.groups[1][0]


def _indices(raw: managym.Observation, kind: managym.ActionEnum) -> list[int]:
    return [
        i
        for i, action in enumerate(raw.action_space.actions)
        if action.action_type == kind
    ]


def _name(raw: managym.Observation, object_id: int) -> str:
    """The agent's visible card or permanent of `object_id`, or ""."""
    for row in (*raw.agent_permanents, *raw.agent_cards):
        if row.id == object_id:
            return row.characteristics.name
    return ""


def _appeal_payment() -> tuple[managym.Env, managym.Observation]:
    """Appeal to Eirdu targeting Gray Ogre alone, at its convoke payment."""
    creatures = ("Savannah Lions", "Gray Ogre", "Hill Giant", "Llanowar Elves")
    env = initial(
        authored=False, deck={"Appeal to Eirdu": 4, **dict.fromkeys(creatures, 9)}
    )
    for creature in creatures:
        env.scenario_force_battlefield(0, creature, ready=True)
    env.scenario_force_card_in_hand(0, "Appeal to Eirdu")
    raw = env.scenario_refresh()
    for _ in range(100):
        cast = [
            i
            for i in _indices(raw, managym.ActionEnum.PRIORITY_CAST_SPELL)
            if _name(raw, raw.action_space.actions[i].focus[0]) == "Appeal to Eirdu"
        ]
        if cast:
            break
        raw, _, done, _, _ = env.step(
            _indices(raw, managym.ActionEnum.PRIORITY_PASS_PRIORITY)[0]
        )
        assert not done
    else:
        raise AssertionError("did not reach a main-phase cast")
    raw, *_ = env.step(cast[0])
    while raw.action_space.action_space_type == managym.ActionSpaceEnum.CHOOSE_TARGET:
        actions = raw.action_space.actions
        ogre = next(
            (
                i
                for i, a in enumerate(actions)
                if a.action_type == managym.ActionEnum.CHOOSE_TARGET
                and _name(raw, a.focus[0]) == "Gray Ogre"
            ),
            None,
        )
        # One target is enough: decline the second.
        if ogre is None:
            ogre = _indices(raw, managym.ActionEnum.DECLINE_CHOICE)[0]
        raw, *_ = env.step(ogre)
    return env, raw


def _choice(name: ChoiceName) -> NativeChoice:
    if name == "trigger_order":
        env, raw = ordering_root()
        candidates = (0, 1)
    elif name in {"block_decline", "block_target"}:
        env = initial(
            authored=False,
            deck={"Gray Ogre": 16, "Water Tribe Rallier": 16, "Mountain": 8},
        )
        env.scenario_force_battlefield(0, "Gray Ogre", ready=True)
        if name == "block_target":
            env.scenario_force_battlefield(0, "Water Tribe Rallier", ready=True)
        env.scenario_force_battlefield(1, "Gray Ogre", ready=True)
        raw = env.scenario_refresh()
        for _ in range(100):
            if (
                raw.action_space.action_space_type
                == managym.ActionSpaceEnum.DECLARE_BLOCKER
            ):
                break
            index = next(
                (
                    i
                    for i, a in enumerate(raw.action_space.actions)
                    if a.declared is True
                ),
                None,
            )
            if index is None:
                index = _indices(raw, managym.ActionEnum.PRIORITY_PASS_PRIORITY)[0]
            raw, _, done, _, _ = env.step(index)
            assert not done
        else:
            raise AssertionError("did not reach blocking")
        yes = [i for i, a in enumerate(raw.action_space.actions) if a.declared is True]
        no = [i for i, a in enumerate(raw.action_space.actions) if a.declared is False]
        candidates = (yes[0], no[0]) if name == "block_decline" else (yes[0], yes[1])
    elif name == "land_pass":
        env = initial(authored=False, deck={"Island": 20, "Mountain": 20})
        env.scenario_force_card_in_hand(0, "Island")
        raw = env.scenario_refresh()
        for _ in range(100):
            if raw.turn.phase == managym.PhaseEnum.POSTCOMBAT_MAIN and _indices(
                raw, managym.ActionEnum.PRIORITY_PLAY_LAND
            ):
                break
            raw, _, done, _, _ = env.step(
                _indices(raw, managym.ActionEnum.PRIORITY_PASS_PRIORITY)[0]
            )
            assert not done
        else:
            raise AssertionError("did not reach a second-main land drop")
        assert raw.turn.turn_number == 1
        candidates = (
            _indices(raw, managym.ActionEnum.PRIORITY_PLAY_LAND)[0],
            _indices(raw, managym.ActionEnum.PRIORITY_PASS_PRIORITY)[0],
        )
    elif name == "waterbend":
        env = initial(
            authored=False,
            deck={"Water Tribe Rallier": 4, "Gray Ogre": 4, "Forest": 32},
        )
        for creature in ("Water Tribe Rallier", "Gray Ogre"):
            env.scenario_force_battlefield(0, creature, ready=True)
        for _ in range(5):
            env.scenario_force_battlefield(0, "Forest", ready=True)
        raw = env.scenario_refresh()
        raw, _, _, _, _ = env.step(
            _indices(raw, managym.ActionEnum.PRIORITY_ACTIVATE_ABILITY)[0]
        )
        assert raw.action_space.action_space_type == managym.ActionSpaceEnum.WATERBEND
        taps = _indices(raw, managym.ActionEnum.TAP_FOR_COST)
        candidates = (taps[0], taps[1])
    elif name == "convoke_or_mana":
        # One permanent, two taps of one action type: Llanowar Elves taps for
        # {G} or convokes {1} of Appeal to Eirdu ({3}{W}, no lands).
        env, raw = _appeal_payment()
        elves = [
            i
            for i, action in enumerate(raw.action_space.actions)
            if action.action_type == managym.ActionEnum.TAP_FOR_COST
            and _name(raw, action.focus[0]) == "Llanowar Elves"
        ]
        assert len(elves) == 2
        mana, convoke = sorted(
            elves, key=lambda i: raw.action_space.actions[i].pays_directly
        )
        candidates = (mana, convoke)
    else:
        decks: dict[str, dict[str, int]] = {
            "cast_pass": {"Gray Ogre": 4, "Mountain": 36},
            "scry": {"Glider Kids": 4, "Plains": 18, "Island": 18},
            "pay_decline": {"Firebending Lesson": 4, "Gray Ogre": 4, "Mountain": 32},
            "player_target": {"Lightning Bolt": 4, "Mountain": 36},
            "look_select": {
                "Accumulate Wisdom": 4,
                "Island": 12,
                "Mountain": 12,
                "Forest": 12,
            },
            "learn_discard": {"Pop Quiz": 4, "Island": 18, "Mountain": 18},
        }
        spells = {
            "cast_pass": "Gray Ogre",
            "scry": "Glider Kids",
            "pay_decline": "Firebending Lesson",
            "player_target": "Lightning Bolt",
            "look_select": "Accumulate Wisdom",
            "learn_discard": "Pop Quiz",
        }
        kinds = {
            "scry": 5,
            "pay_decline": 7,
            "player_target": 4,
            "look_select": 6,
            "learn_discard": 9,
        }
        env = initial(authored=False, deck=decks[name])
        land = (
            "Plains"
            if name == "scry"
            else "Island"
            if name in {"look_select", "learn_discard"}
            else "Mountain"
        )
        for _ in range(5):
            env.scenario_force_battlefield(0, land, ready=True)
        env.scenario_force_card_in_hand(0, spells[name])
        if name == "pay_decline":
            env.scenario_force_battlefield(1, "Gray Ogre", ready=True)
        if name == "learn_discard":
            env.scenario_force_card_in_hand(0, "Island")
            env.scenario_force_card_in_hand(0, "Mountain")
        raw = env.scenario_refresh()
        if name == "cast_pass":
            for _ in range(100):
                if _indices(raw, managym.ActionEnum.PRIORITY_CAST_SPELL):
                    break
                raw, _, done, _, _ = env.step(
                    _indices(raw, managym.ActionEnum.PRIORITY_PASS_PRIORITY)[0]
                )
                assert not done
            else:
                raise AssertionError("did not reach a cast/pass decision")
            candidates = (
                _indices(raw, managym.ActionEnum.PRIORITY_CAST_SPELL)[0],
                _indices(raw, managym.ActionEnum.PRIORITY_PASS_PRIORITY)[0],
            )
        else:
            raw = reach(env, kinds[name])
            if name == "player_target":
                candidates = (
                    next(
                        i
                        for i, a in enumerate(raw.action_space.actions)
                        if a.focus == [raw.agent.id]
                    ),
                    next(
                        i
                        for i, a in enumerate(raw.action_space.actions)
                        if a.focus == [raw.opponent.id]
                    ),
                )
            elif name in {"look_select", "learn_discard"}:
                kind = (
                    managym.ActionEnum.SELECT_CARD
                    if name == "look_select"
                    else managym.ActionEnum.LEARN_DISCARD
                )
                definitions = {c.id: c.registry_key for c in raw.agent_cards}
                offers = _indices(raw, kind)
                first = offers[0]
                second = next(
                    i
                    for i in offers[1:]
                    if definitions[raw.action_space.actions[i].focus[0]]
                    != definitions[raw.action_space.actions[first].focus[0]]
                )
                candidates = (first, second)
            else:
                assert len(raw.action_space.actions) == 2
                candidates = (0, 1)
    groups = ((candidates[0],), (candidates[1],))
    if name in {"look_select", "learn_discard"}:
        # Physical copies of the same visible card are exchangeable. Fit their
        # combined probability, without teaching arbitrary instance IDs.
        definitions = {c.id: c.registry_key for c in raw.agent_cards}
        actions = raw.action_space.actions

        def copies(index: int) -> tuple[int, ...]:
            selected = actions[index]
            return tuple(
                i
                for i, action in enumerate(actions)
                if action.action_type == selected.action_type
                and definitions[action.focus[0]] == definitions[selected.focus[0]]
            )

        groups = (copies(candidates[0]), copies(candidates[1]))
    return NativeChoice(name, env, raw, groups)


@pytest.mark.parametrize("name", CHOICES)
def test_native_choice_preserves_legal_slots_and_changes_state(
    name: ChoiceName,
) -> None:
    case = _choice(name)
    rows = PolicySpace().encode(case.env)
    assert rows.action_counts.tolist() == [len(case.raw.action_space.actions)]
    root = case.env.state_digest()
    outcomes: list[str] = []
    for index in case.candidates:
        branch = case.env.clone_env()
        branch.step(index)
        outcomes.append(branch.state_digest())
    assert outcomes[0] != outcomes[1], name
    assert case.env.state_digest() == root
