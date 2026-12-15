"""End-to-end tests for Ask-a-Bot: 17Lands URL parsing, GRE -> Env, and API."""

from __future__ import annotations

import json
from pathlib import Path
from typing import Any

from fastapi.testclient import TestClient
import pytest

from managym.academy import ask, server, trace as trace_store
from managym.academy.seventeenlands import (
    FetchedGame,
    GameRef,
    parse_17lands_url,
)
from managym.arena_card_table import ArenaCard, ArenaCardCatalog


def _synthetic_arena_log() -> tuple[str, ArenaCardCatalog, tuple[str, ...]]:
    """A minimal two-state Arena log using supported FDN/Alpha cards."""
    cards = ArenaCardCatalog(
        {
            90001: ArenaCard(name="Forest", type_line="Basic Land — Forest"),
            90002: ArenaCard(
                name="Llanowar Elves",
                cost="{G}",
                colors=["G"],
                type_line="Creature — Elf Druid",
                power=1,
                toughness=1,
            ),
            90003: ArenaCard(
                name="Giant Growth",
                cost="{G}",
                colors=["G"],
                type_line="Instant",
            ),
            90004: ArenaCard(name="Plains", type_line="Basic Land — Plains"),
        }
    )
    deck = ("Forest",) * 17 + ("Llanowar Elves",) * 12 + ("Giant Growth",) * 11

    def gre(timestamp: str, state: dict[str, Any]) -> str:
        msg = {"gameStateMessage": state, "systemSeatIds": [1]}
        ev = {"greToClientEvent": {"greToClientMessages": [msg]}}
        return f"[UnityCrossThreadLogger]{timestamp} {json.dumps(ev)}\n"

    # Opening hand state (turn 0, 7 cards in viewer hand, 33 in library)
    opening_hand = [
        {
            "instanceId": 100 + i,
            "grpId": 90001 if i < 3 else (90002 if i < 5 else 90003),
            "type": "GameObjectType_Card",
            "zoneId": 31,
            "visibility": "Visibility_Private",
            "ownerSeatId": 1,
            "controllerSeatId": 1,
            "cardTypes": ["CardType_Land"] if i < 3 else ["CardType_Creature"],
        }
        for i in range(7)
    ]
    state1 = {
        "type": "GameStateType_Full",
        "gameStateId": 1,
        "players": [
            {"systemSeatNumber": 1, "lifeTotal": 20},
            {"systemSeatNumber": 2, "lifeTotal": 20},
        ],
        "turnInfo": {"activePlayer": 1},
        "zones": [
            {"zoneId": 27, "type": "ZoneType_Stack"},
            {"zoneId": 28, "type": "ZoneType_Battlefield"},
            {
                "zoneId": 31,
                "type": "ZoneType_Hand",
                "ownerSeatId": 1,
                "objectInstanceIds": [100 + i for i in range(7)],
            },
            {
                "zoneId": 32,
                "type": "ZoneType_Library",
                "ownerSeatId": 1,
                "objectCount": 33,
            },
            {
                "zoneId": 35,
                "type": "ZoneType_Hand",
                "ownerSeatId": 2,
                "objectCount": 7,
            },
            {
                "zoneId": 36,
                "type": "ZoneType_Library",
                "ownerSeatId": 2,
                "objectCount": 33,
            },
        ],
        "gameObjects": opening_hand,
    }
    # Turn 1 Main 1: Forest already on battlefield (untapped), Llanowar Elves & Forest in hand
    bf_forest = {
        "instanceId": 201,
        "grpId": 90001,
        "type": "GameObjectType_Card",
        "zoneId": 28,
        "visibility": "Visibility_Public",
        "ownerSeatId": 1,
        "controllerSeatId": 1,
        "cardTypes": ["CardType_Land"],
        "subtypes": ["SubType_Forest"],
        "isTapped": False,
    }
    main1_hand = [
        {
            "instanceId": 101,
            "grpId": 90001,
            "type": "GameObjectType_Card",
            "zoneId": 31,
            "visibility": "Visibility_Private",
            "ownerSeatId": 1,
            "controllerSeatId": 1,
            "cardTypes": ["CardType_Land"],
        },
        {
            "instanceId": 103,
            "grpId": 90002,
            "type": "GameObjectType_Card",
            "zoneId": 31,
            "visibility": "Visibility_Private",
            "ownerSeatId": 1,
            "controllerSeatId": 1,
            "cardTypes": ["CardType_Creature"],
        },
        {
            "instanceId": 105,
            "grpId": 90003,
            "type": "GameObjectType_Card",
            "zoneId": 31,
            "visibility": "Visibility_Private",
            "ownerSeatId": 1,
            "controllerSeatId": 1,
            "cardTypes": ["CardType_Instant"],
        },
    ]
    state2 = {
        "type": "GameStateType_Full",
        "gameStateId": 2,
        "players": [
            {"systemSeatNumber": 1, "lifeTotal": 20},
            {"systemSeatNumber": 2, "lifeTotal": 20},
        ],
        "turnInfo": {"turnNumber": 1, "phase": "Phase_Main1", "activePlayer": 1},
        "zones": [
            {"zoneId": 27, "type": "ZoneType_Stack"},
            {"zoneId": 28, "type": "ZoneType_Battlefield", "objectInstanceIds": [201]},
            {
                "zoneId": 31,
                "type": "ZoneType_Hand",
                "ownerSeatId": 1,
                "objectInstanceIds": [101, 103, 105],
            },
            {
                "zoneId": 32,
                "type": "ZoneType_Library",
                "ownerSeatId": 1,
                "objectCount": 36,
            },
            {
                "zoneId": 35,
                "type": "ZoneType_Hand",
                "ownerSeatId": 2,
                "objectCount": 7,
            },
            {
                "zoneId": 36,
                "type": "ZoneType_Library",
                "ownerSeatId": 2,
                "objectCount": 33,
            },
        ],
        "gameObjects": [bf_forest, *main1_hand],
    }
    log = gre("2026-12-14T10:00:00Z", state1) + gre("2026-12-14T10:00:05Z", state2)
    return log, cards, deck


def test_parse_17lands_url_variants() -> None:
    draft = "5fb59aff1fde453aa956a9727ed0a674"
    g = parse_17lands_url(f"https://www.17lands.com/history/{draft}/2/1#turn=6")
    assert g.game_ref == GameRef(draft, 2, 1)
    assert g.turn_hint == 6

    e = parse_17lands_url(f"https://www.17lands.com/details/{draft}")
    assert e.draft_id == draft and e.game_ref is None

    d = parse_17lands_url(f"https://www.17lands.com/deck/{draft}/0?view=deck")
    assert d.draft_id == draft and d.game_ref is None

    bare = parse_17lands_url(f"{draft}/0/0")
    assert bare.game_ref == GameRef(draft, 0, 0)

    with pytest.raises(ValueError):
        parse_17lands_url("https://example.com/history/abc/0/0")
    with pytest.raises(ValueError):
        parse_17lands_url("not-a-draft-id")


def test_ask_seventeenlands_end_to_end_and_line(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(trace_store, "TRACES_DIR", tmp_path)
    ask.clear_ask_cache()

    log_text, cards, deck = _synthetic_arena_log()
    draft = "5fb59aff1fde453aa956a9727ed0a674"
    ref = GameRef(draft, 0, 0)

    def fake_fetch(requested: GameRef, **_: Any) -> FetchedGame:
        assert requested == ref
        return FetchedGame(
            ref=ref,
            source_url=ref.url,
            arena_log=log_text,
            cards=cards,
            viewer_deck=deck,
            event_name="PremierDraft_FDN",
            expansion="FDN",
            format="PremierDraft",
            player_name="Player",
            won=True,
            on_play=True,
            total_turns=5,
        )

    monkeypatch.setattr("managym.academy.seventeenlands.fetch_17lands_game", fake_fetch)

    client = TestClient(server.app)

    examples = client.get("/api/ask/examples")
    assert examples.status_code == 200
    assert examples.json()["examples"]

    policies = client.get("/api/ask/policies")
    assert policies.status_code == 200
    policy_data = policies.json()
    assert policy_data["policies"]
    # Pick heuristic if present (fast and offline-safe in CI), else default.
    heuristic = next(
        (p["id"] for p in policy_data["policies"] if "heuristic" in p["name"].lower()),
        policy_data["default"],
    )

    imported = client.post("/api/ask/17lands", json={"url": ref.url})
    assert imported.status_code == 200, imported.text
    body = imported.json()
    assert body["kind"] == "game"
    assert body["unsupported_deck_cards"] == []
    trace_id = body["id"]

    rec = client.get(f"/api/traces/{trace_id}/recording")
    assert rec.status_code == 200
    rec_data = rec.json()
    assert rec_data["arena_ask"]["source"]["kind"] == "17lands"
    assert "after:0" in rec_data["arena_ask"]["decision_keys"]

    # Ask at Turn 1 Main 1 (`after:0`): should offer Cast Llanowar Elves and Pass priority!
    asked = client.post(
        f"/api/traces/{trace_id}/ask",
        json={"position": "after:0", "policy": heuristic},
    )
    assert asked.status_code == 200, asked.text
    reading = asked.json()
    assert reading["status"] == "ok", reading
    assert reading["method"] == "chooseSpellAbilityToPlay"
    assert reading["trivial"] is False
    labels = [opt["label"] for opt in reading["options"]]
    assert any("Llanowar Elves" in label for label in labels), labels
    assert reading["frame"]["offers"]

    # Play out its line from that 17Lands position.
    line = client.post(
        f"/api/traces/{trace_id}/ask/line",
        json={"position": "after:0", "policy": heuristic},
    )
    assert line.status_code == 200, line.text
    assert line.json()["steps"]

    # Budget > 10s is rejected by schema validation.
    over = client.post(
        f"/api/traces/{trace_id}/ask",
        json={
            "position": "after:0",
            "policy": heuristic,
            "search": True,
            "budget_seconds": 30.0,
        },
    )
    assert over.status_code == 422


def test_ask_deployment_mode_disables_live_play(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    from starlette.websockets import WebSocketDisconnect

    monkeypatch.setenv("ACADEMY_MODE", "ask")
    client = TestClient(server.app)

    mode = client.get("/api/mode")
    assert mode.status_code == 200
    assert mode.json() == {"mode": "ask", "max_compute_seconds": 10.0}

    assert client.post("/api/watch/setups/abc", json={}).status_code == 403
    assert client.post("/api/watch/fake/step", json={"revision": 0}).status_code == 403

    with pytest.raises(WebSocketDisconnect) as exc_info:
        with client.websocket_connect("/ws/play"):
            pass
    assert exc_info.value.code == 4403
