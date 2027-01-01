"""Every Academy preset must work through the same import path as pasted text."""

from datetime import date
import json
from pathlib import Path
import re

from fastapi.testclient import TestClient
import pytest

import managym
from managym.academy import server
from managym.academy.deck_presets import DECK_PRESETS, DeckPreset
from managym.academy.deck_sources import inspect_decklist_source


def test_gauntlet_admits_complete_lists() -> None:
    path = Path(server.__file__).parent / "packs" / "constructed-gauntlet.json"
    decks = json.loads(path.read_text(encoding="utf-8"))
    assert 6 <= len(decks) == len({d["source_url"] for d in decks}) <= 10
    assert len({(d["archetype"], d["format"]) for d in decks}) == len(decks)
    assert {
        d["archetype"]: (d["source_url"], d["date"]) for d in decks if d["format"] == "Pauper"
    } == {
        "Burn": ("https://www.mtggoldfish.com/deck/8086823", "2026-12-29"),
        "Blue Terror": ("https://www.mtggoldfish.com/deck/8083811", "2026-12-26"),
    }
    for deck in decks:
        assert deck["archetype"].strip()
        assert deck["format"] in {"Standard", "Pioneer", "Pauper"}
        assert re.fullmatch(r"https://www\.mtggoldfish\.com/deck/\d+", deck["source_url"])
        assert date.fromisoformat(deck["date"]).isoformat() == deck["date"]
        source = "\n".join(deck["lines"]) + "\n"
        (opponent,) = managym.admit_decklists(
            [("villain", managym.Decklist(source, deck["archetype"] + ".txt"))]
        )
        assert sum(opponent.deck.main.values()) == 60
        assert sum(opponent.deck.sideboard.values()) == 15


@pytest.mark.parametrize("preset", DECK_PRESETS, ids=lambda preset: preset.id)
def test_preset_admits_and_inspects(preset: DeckPreset) -> None:
    (imported,) = managym.admit_decklists(
        [(preset.id, managym.Decklist(preset.source, f"{preset.id}.txt"))]
    )
    assert sum(imported.deck.main.values()) == preset.main_count == 60
    assert sum(imported.deck.sideboard.values()) == preset.sideboard_count
    report = inspect_decklist_source(preset.source)
    assert report["admitted"]
    assert report["unsupported_cards"] == []
    assert report["colors"] == list(preset.colors)
    assert report["main_count"] == 60
    assert report["sideboard_count"] == preset.sideboard_count


@pytest.mark.parametrize("mode", ["full", "hosted"])
def test_deck_presets_catalog(monkeypatch: pytest.MonkeyPatch, mode: str) -> None:
    monkeypatch.setenv("ACADEMY_MODE", mode)
    with TestClient(server.app) as client:
        response = client.get("/api/deck-presets")
    assert response.status_code == 200
    presets = response.json()["presets"]
    assert 6 <= len(presets) == len({p["id"] for p in presets}) <= 8
    assert presets == [
        {
            "id": p.id,
            "name": p.name,
            "format": "constructed",
            "colors": list(p.colors),
            "description": p.description,
            "main_count": 60,
            "sideboard_count": p.sideboard_count,
            "source": p.source,
        }
        for p in DECK_PRESETS
    ]
