"""Land plays, discards, mills and reveals reach the person's presentation track
as the public objects they became, so the table can tell and point at every move."""

from collections import Counter
from pathlib import Path
from typing import Any

import pytest
from test_presentation import _command
from test_recording_narration import play_passing

from managym.academy import server
from managym.academy.server import CURATED_PACK
from managym.enums import StepEnum

CONFIG: dict[str, Any] = {
    # The person never plays a land, so their hand passes seven and they
    # discard at cleanup; the opponent plays Mountains.
    "hero_deck": {"Island": 20},
    "villain_deck": {"Mountain": 10, "Lightning Bolt": 10},
    "villain_type": "random",
    "seed": 5,
    "auto_pass": False,
}


def test_land_plays_and_discards_name_the_objects_on_the_table(
    tmp_path: Path,
) -> None:
    game = server.GameSession(tmp_path)
    game.new_game(CONFIG)
    play_passing(game, 60)
    kinds = [event["kind"] for event in game.presentation_events]
    projection = game.current_message()["recovery"]["frame"]["projection"]
    human = projection["agent"]["player_index"]

    lands = [kind for kind in kinds if kind["kind"] == "land_played"]
    battlefield = {p["id"]: p["name"] for p in projection["opponent"]["battlefield"]}
    assert lands and all(kind["player"] == 1 - human for kind in lands)
    assert {battlefield.get(kind["object"]["entity"]) for kind in lands} == {"Mountain"}

    discards = [kind for kind in kinds if kind["kind"] == "discarded"]
    graveyard = {card["id"]: card["name"] for card in projection["agent"]["graveyard"]}
    assert discards and all(kind["player"] == human for kind in discards)
    assert {
        graveyard.get(obj["entity"]) for kind in discards for obj in kind["objects"]
    } == {"Island"}


def test_the_opponents_milled_cards_are_named_on_one_graveyard_line(
    tmp_path: Path,
) -> None:
    game = server.GameSession(tmp_path)
    game.new_game(
        {
            "hero_deck": {"Island": 20},
            "villain_deck": {"Swamp": 12, "Undead Butler": 8},
            "villain_type": "random",
            "seed": 5,
            "auto_pass": False,
        }
    )
    play_passing(
        game,
        60,
        stop_when=lambda: any(
            event["kind"]["kind"] == "milled" for event in game.presentation_events
        ),
    )

    events = {event["seq"]: event for event in game.presentation_events}
    (mill,) = [event for event in events.values() if event["kind"]["kind"] == "milled"]
    resolution = events[mill["cause"]]
    assert resolution["kind"]["kind"] == "ability_resolved"
    assert resolution["labels"]["stacks"][str(resolution["kind"]["stack"])] == (
        "Undead Butler"
    )
    opponent = game.current_message()["recovery"]["frame"]["projection"]["opponent"]
    assert mill["kind"]["player"] == opponent["player_index"]
    graveyard = {card["id"]: card["name"] for card in opponent["graveyard"]}
    objects = mill["kind"]["objects"]
    assert len(objects) == len({obj["entity"] for obj in objects}) == 3
    printing_keys = {"Swamp": "lea.swamp", "Undead Butler": "vow.undead_butler"}
    labels = mill["labels"]
    for obj in objects:
        key = f"{obj['entity']}:{obj['incarnation']}"
        name = graveyard[obj["entity"]]
        assert labels["objects"][key] == name
        assert labels["object_keys"][key] == printing_keys[name]


def test_the_opponent_s_reveals_are_told_and_named_in_the_log(
    tmp_path: Path,
) -> None:
    """GW Allies reveals the creatures it puts into its hand; the person sees
    them as presentation events by name."""
    game = server.GameSession(tmp_path)
    game.new_game(
        {
            "hero_deck_name": CURATED_PACK.villain_deck_id,
            "villain_deck_name": CURATED_PACK.hero_deck_id,
            "villain_type": "random",
            "seed": 1,
            "auto_pass": False,
        }
    )
    play_passing(
        game,
        120,
        stop_when=lambda: any(
            e["kind"]["kind"] == "revealed" for e in game.presentation_events
        ),
    )
    human = game.current_message()["recovery"]["frame"]["projection"]["agent"][
        "player_index"
    ]

    reveals = [
        event["kind"]
        for event in game.presentation_events
        if event["kind"]["kind"] == "revealed"
    ]
    assert reveals and all(kind["player"] == 1 - human for kind in reveals)
    named = {card for kind in reveals for card in kind["cards"]}
    assert named


def _main_phase(
    tmp_path: Path, battlefield: list[str], hand: list[str]
) -> server.GameSession:
    game = server.GameSession(tmp_path)
    game.new_game(
        {
            **CONFIG,
            "hero_deck": dict(Counter(["Gray Ogre"] * 20 + battlefield + hand)),
            "villain_deck": {"Island": 20},
            "villain_type": "passive",
            "mana_payment": "auto",
            "seed": 7,
        }
    )
    assert _command(game, "Keep hand", "keep")["status"] == "accepted"
    assert game.env is not None
    seat = game.human_seat
    game.env.scenario_clear_hand(seat)
    for name in battlefield:
        game.env.scenario_force_battlefield(seat, name, ready=True)
    for name in hand:
        game.env.scenario_force_card_in_hand(seat, name)
    game.obs = game.env.scenario_refresh()
    game.published_prompt = None
    for index in range(8):
        if int(game.obs.turn.step) == StepEnum.PRECOMBAT_MAIN_STEP:
            break
        assert (
            _command(game, "Pass priority", f"main-pass-{index}")["status"]
            == "accepted"
        )
    return game


@pytest.mark.parametrize(
    ("watcher", "lands", "spell", "kind"),
    [
        ("Robot Domination", ["Swamp"] * 2, "Undead Butler", "milled"),
        ("Great Fierce Bee", ["Plains"] * 4, "Day of Judgment", "destroyed"),
        ("Great Fierce Bee", ["Mountain"] * 2, "Pyroclasm", "died"),
        ("Marauding Mako", ["Mountain"] * 2, "Thrill of Possibility", "discarded"),
        ("Ketramose, the New Dawn", ["Mountain"] * 3, "Soul-Guide Lantern", "exiled"),
        ("Fang, Fearless l'Cie", ["Mountain"] * 3, "Soul-Guide Lantern", "exiled"),
        (
            "Fang, Fearless l'Cie",
            ["Mountain"] * 2 + ["Swamp"] * 4,
            "Zombify",
            "resolved",
        ),
    ],
)
def test_batch_trigger_follows_the_visible_move_or_its_resolution(
    tmp_path: Path, watcher: str, lands: list[str], spell: str, kind: str
) -> None:
    battlefield = [watcher, *lands]
    hand = [spell]
    if kind == "discarded":
        hand.append("Gray Ogre")
    elif kind != "milled":
        battlefield.append("Gray Ogre")
    needs_graveyard = spell in {"Soul-Guide Lantern", "Zombify"}
    if needs_graveyard:
        hand.append("Pyroclasm")
    game = _main_phase(tmp_path, battlefield, hand)
    if needs_graveyard:
        assert _command(game, "Cast Pyroclasm", "setup")["status"] == "accepted"
        for index in range(4):
            if any(e["kind"]["kind"] == "died" for e in game.presentation_events):
                break
            assert (
                _command(game, "Pass priority", f"setup-{index}")["status"]
                == "accepted"
            )

    start = len(game.presentation_events)
    assert _command(game, f"Cast {spell}", "cast")["status"] == "accepted"

    def triggers() -> list[dict[str, Any]]:
        return [
            event
            for event in game.presentation_events[start:]
            if event["kind"]["kind"] == "triggered"
            and watcher in event["labels"]["stacks"].values()
        ]

    play_passing(game, 12, stop_when=lambda: bool(triggers()))
    (trigger,) = triggers()
    (parent,) = [
        e for e in game.presentation_events[start:] if e["kind"]["kind"] == kind
    ]
    assert trigger["cause"] == parent["seq"]
    if kind == "milled":
        assert parent["kind"]["player"] == game.human_seat
        assert len(parent["kind"]["objects"]) == 3


def test_reveal_and_put_names_the_reveal_on_its_ability(tmp_path: Path) -> None:
    game = server.GameSession(tmp_path)
    game.new_game(
        {
            **CONFIG,
            "hero_deck": {
                "Mountain": 20,
                "Swamp": 1,
                "Lightning Bolt": 1,
                "Dark Ritual": 1,
                "Consuming Aberration": 1,
            },
            "villain_deck": {"Island": 20, "Gray Ogre": 1},
            "villain_type": "passive",
            "mana_payment": "auto",
            "seed": 7,
        }
    )
    assert _command(game, "Keep hand", "keep")["status"] == "accepted"
    assert game.env is not None
    hero = game.human_seat
    opponent = 1 - hero
    game.env.scenario_clear_hand(hero)
    game.env.scenario_force_card_in_hand(hero, "Lightning Bolt")
    game.env.scenario_force_card_in_hand(hero, "Dark Ritual")
    game.env.scenario_force_battlefield(hero, "Mountain", ready=True)
    game.env.scenario_force_battlefield(hero, "Swamp", ready=True)
    game.env.scenario_force_battlefield(opponent, "Gray Ogre", ready=True)
    game.obs = game.env.scenario_refresh()
    game.published_prompt = None
    assert _command(game, "Cast Lightning Bolt", "cast-bolt")["status"] == "accepted"
    assert _command(game, "Target Gray Ogre", "target-ogre")["status"] == "accepted"
    play_passing(
        game,
        5,
        stop_when=lambda: any(
            event["kind"]["kind"] == "died" for event in game.presentation_events
        ),
    )

    game.env.scenario_force_battlefield(hero, "Consuming Aberration", ready=True)
    game.obs = game.env.scenario_refresh()
    game.published_prompt = None
    assert _command(game, "Cast Dark Ritual", "cast-ritual")["status"] == "accepted"
    # The earlier passing Commands may already have used play_passing's IDs.
    for index in range(8):
        if any(
            event["kind"]["kind"] == "revealed" for event in game.presentation_events
        ):
            break
        assert (
            _command(game, "Pass priority", f"ritual-pass-{index}")["status"]
            == "accepted"
        )

    events = {event["seq"]: event for event in game.presentation_events}
    assert all(event["kind"]["kind"] != "milled" for event in events.values())
    (reveal,) = [
        event for event in events.values() if event["kind"]["kind"] == "revealed"
    ]
    assert reveal["kind"] == {
        "kind": "revealed",
        "player": opponent,
        "cards": ["Island"],
    }
    resolution = events[reveal["cause"]]
    assert resolution["kind"]["kind"] == "ability_resolved"
    assert resolution["labels"]["stacks"][str(resolution["kind"]["stack"])] == (
        "Consuming Aberration"
    )
    projection = game.current_message()["recovery"]["frame"]["projection"]
    assert {card["name"] for card in projection["opponent"]["graveyard"]} == {
        "Gray Ogre",
        "Island",
    }
