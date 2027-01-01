"""Tests for universal decklist normalization, inspection, URL import, and color-filtered pools."""

from __future__ import annotations

import json
import random

from fastapi.testclient import TestClient
import pytest

import managym
from managym.academy import deck_sources
from managym.academy.deck_pools import (
    DeckPool,
    NamedDeck,
    canonical_colors,
    parse_pool_key,
    set_deck_pools,
)
from managym.academy.server import app, resolve_pool_decks


def test_normalize_moxfield_arena_archidekt_and_mtggoldfish() -> None:
    raw = """About
Name Izzet Tempo

Deck
4x Opt (DOM) 60 *F*
4 Lightning Bolt (STA) 42 [Removal] ^Have,#37d67a^
20 Island (FDN) 274
12 Mountain (FDN) 279

Sideboard
2 Negate (MOM) 68 *E*

Maybeboard
1 Black Lotus (LEA) 232
"""
    normalized = deck_sources.normalize_decklist_source(raw)
    assert normalized.name == "Izzet Tempo"
    assert "4 Opt" in normalized.source
    assert "4 Lightning Bolt" in normalized.source
    assert "Sideboard" in normalized.source
    assert "2 Negate" in normalized.source
    assert "Black Lotus" not in normalized.source
    assert any("Maybeboard" in note for note in normalized.notes)


def test_inspect_decklist_curve_colors_and_partial_coverage() -> None:
    supported_list = "20 Plains\n20 Island\n4 Opt\n4 Swords to Plowshares\n"
    ok = deck_sources.inspect_decklist_source(supported_list, name="Azorius Control")
    assert ok["admitted"] is True
    assert ok["main_count"] == 48
    assert ok["sideboard_count"] == 0
    assert ok["supported_copies"] == 48
    assert ok["total_copies"] == 48
    assert ok["unsupported_cards"] == []
    assert ok["colors"] == ["W", "U"]
    curve = {row["cmc"]: row["count"] for row in ok["mana_curve"]}
    assert curve["1"] == 8
    assert {c["name"]: c["count"] for c in ok["groups"]["lands"]} == {
        "Plains": 20,
        "Island": 20,
    }
    assert {c["name"]: c["count"] for c in ok["groups"]["spells"]} == {
        "Opt": 4,
        "Swords to Plowshares": 4,
    }

    partial_list = "20 Mountain\n4 Lightning Bolt\n2 Totally Invented Card Name\n"
    partial = deck_sources.inspect_decklist_source(partial_list)
    assert partial["admitted"] is False
    assert partial["supported_copies"] == 24
    assert partial["total_copies"] == 26
    assert partial["unsupported_cards"] == ["Totally Invented Card Name"]
    assert partial["colors"] == ["R"]


def test_import_url_moxfield_and_allowlist() -> None:
    mox = deck_sources.import_deck_from_url("https://www.moxfield.com/decks/abc123XYZ")
    assert mox["status"] == "manual_paste_required"
    assert mox["provider"] == "moxfield"

    with pytest.raises(ValueError, match="Supported URLs"):
        deck_sources.import_deck_from_url("https://example.com/deck/1")


def test_import_url_mtggoldfish_and_archidekt(monkeypatch: pytest.MonkeyPatch) -> None:
    def fake_fetch(url: str, *, accept: str = "") -> str:
        if url == "https://www.mtggoldfish.com/deck/12345":
            return "<html><head><title>Mono Red Burn Deck</title></head></html>"
        if url == "https://www.mtggoldfish.com/deck/download/12345":
            return "20 Mountain\n4 Lightning Bolt\n\n2 Lorien Revealed\n"
        if url == "https://archidekt.com/api/decks/999/":
            return json.dumps(
                {
                    "name": "Blue Control",
                    "cards": [
                        {
                            "quantity": 20,
                            "categories": ["Land"],
                            "card": {"oracleCard": {"name": "Island"}},
                        },
                        {
                            "quantity": 4,
                            "categories": ["Instant"],
                            "card": {"oracleCard": {"name": "Opt"}},
                        },
                        {
                            "quantity": 2,
                            "categories": ["Sideboard"],
                            "card": {"oracleCard": {"name": "Negate"}},
                        },
                        {
                            "quantity": 1,
                            "categories": ["Maybeboard"],
                            "card": {"oracleCard": {"name": "Fake Card"}},
                        },
                    ],
                }
            )
        raise AssertionError(f"Unexpected URL: {url}")

    monkeypatch.setattr(deck_sources, "_fetch_allowed_url", fake_fetch)

    gf = deck_sources.import_deck_from_url("https://www.mtggoldfish.com/deck/12345#paper")
    assert gf["status"] == "ok"
    assert gf["provider"] == "mtggoldfish"
    assert gf["name"] == "Mono Red Burn"
    assert gf["inspection"]["admitted"] is True
    assert gf["inspection"]["main_count"] == 24
    assert gf["inspection"]["sideboard_count"] == 2
    assert "Sideboard\n2 Lórien Revealed" in gf["source"]

    arch = deck_sources.import_deck_from_url("https://archidekt.com/decks/999/blue_control")
    assert arch["status"] == "ok"
    assert arch["provider"] == "archidekt"
    assert arch["name"] == "Blue Control"
    assert arch["inspection"]["admitted"] is True
    assert arch["inspection"]["main_count"] == 24
    assert arch["inspection"]["sideboard_count"] == 2


def test_color_filtered_pool_and_mirror_resolution() -> None:
    assert canonical_colors("ru") == "UR"
    assert parse_pool_key("pool:tdm?colors=ru") == ("tdm", "UR")

    ur = NamedDeck(
        name="TDM Trophy · UR · a1",
        deck=managym.Deck({"Island": 10, "Mountain": 10, "Opt": 4, "Lightning Bolt": 4}, {}),
    )
    wg = NamedDeck(
        name="TDM Trophy · WG · b2",
        deck=managym.Deck({"Plains": 10, "Forest": 10, "Llanowar Elves": 4}, {}),
    )
    pool = DeckPool(
        id="tdm",
        label="Tarkir: Dragonstorm (TDM)",
        decks=(ur, wg),
        set_code="TDM",
        set_name="Tarkir: Dragonstorm",
    )
    set_deck_pools([pool])
    try:
        sampled = pool.sample(random.Random(1), colors="UR")
        assert sampled.name == ur.name
        assert pool.color_counts() == {"UR": 1, "WG": 1}

        resolved = resolve_pool_decks(
            {"hero_deck": "pool:tdm?colors=UR", "villain_deck": "mirror"},
            seed=42,
        )
        assert resolved["deck_import"]["hero"]["name"] == ur.name
        assert resolved["deck_import"]["villain"]["name"] == ur.name
        assert resolved["hero_deck_pool"] == "pool:tdm?colors=UR"
    finally:
        set_deck_pools([])


def test_sample_pool_filters_and_describes_both_zones(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setenv("ACADEMY_MODE", "full")
    deck = managym.Deck({"Island": 18, "Forest": 18, "Opt": 4}, {"Llanowar Elves": 2})
    pool = DeckPool(
        id="tdm-train",
        label="Tarkir",
        set_code="TDM",
        decks=(
            NamedDeck("Green", managym.Deck({"Forest": 40})),
            NamedDeck("Simic", deck),
        ),
    )
    set_deck_pools([pool])
    try:
        client = TestClient(app)
        path = "/api/deck-pools/tdm-train/sample"
        response = client.get(path, params={"colors": "gu"})
        assert response.status_code == 200
        assert response.headers["cache-control"] == "no-store"
        sample = response.json()
        assert sample["pool_key"] == pool.key
        assert sample["set_code"] == "TDM"
        assert sample["name"] == "Simic"
        assert sample["colors"] == "UG"
        assert sample["source"] == "18 Forest\n18 Island\n4 Opt\nSideboard\n2 Llanowar Elves\n"
        assert sample["main"][0] == {
            "name": "Forest",
            "count": 18,
            "mana_value": 0,
            "colors": ["G"],
            "is_land": True,
            "is_creature": False,
        }
        assert sample["main"][2] == {
            "name": "Opt",
            "count": 4,
            "mana_value": 1,
            "colors": ["U"],
            "is_land": False,
            "is_creature": False,
        }
        assert sample["sideboard"] == [
            {
                "name": "Llanowar Elves",
                "count": 2,
                "mana_value": 1,
                "colors": ["G"],
                "is_land": False,
                "is_creature": True,
            }
        ]
        assert client.get(path, params={"colors": "R"}).status_code == 400
        assert client.get("/api/deck-pools/missing/sample").status_code == 404
    finally:
        set_deck_pools(None)


def test_api_inspect_coverage_and_moxfield_url() -> None:
    client = TestClient(app)

    cov = client.get("/api/coverage")
    assert cov.status_code == 200
    body = cov.json()
    assert body["total_cards"] >= 7000
    assert len(body["sets"]) == 20
    assert {s["code"] for s in body["sets"] if s["has_trophies"]} == set(
        "TLA FRA HOB MSH SOS TMT ECL SPM EOE FIN TDM DFT FDN VOW".split()
    )

    insp = client.post(
        "/api/decklists/inspect",
        json={"source": "4x Opt (DOM) 60\n20 Island\n", "name": "Mono Blue"},
    )
    assert insp.status_code == 200
    assert insp.json()["admitted"] is True
    assert insp.json()["main_count"] == 24

    mox = client.post(
        "/api/decks/import-url",
        json={"url": "https://www.moxfield.com/decks/test123"},
    )
    assert mox.status_code == 200
    assert mox.json()["status"] == "manual_paste_required"


def test_search_supported_cards_prioritizes_prefixes_before_limiting() -> None:
    hits = deck_sources.search_supported_cards("  lIgHtNiNg  ")
    names = [hit["name"] for hit in hits]
    assert "Lightning Bolt" in names
    assert any(not name.startswith("Lightning") for name in names)
    assert names == sorted(names, key=lambda name: not name.startswith("Lightning"))
    assert deck_sources.search_supported_cards("lightning", limit=1) == hits[:1]


def test_search_supported_cards_returns_both_faces_once() -> None:
    hits = deck_sources.search_supported_cards("Bottomless Pool")
    assert [hit["name"] for hit in hits] == ["Bottomless Pool // Locker Room"]
    assert deck_sources.search_supported_cards("locker room") == hits


@pytest.mark.parametrize("query", ["", "   ", "A totally invented card name"])
def test_search_supported_cards_no_matches(query: str) -> None:
    assert deck_sources.search_supported_cards(query) == []


@pytest.mark.parametrize("mode", ["hosted", "full"])
def test_api_coverage_cards(mode: str, monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setenv("ACADEMY_MODE", mode)
    client = TestClient(app)
    response = client.get("/api/coverage/cards", params={"q": "lightning bolt"})
    assert response.status_code == 200
    assert response.json()["cards"] == [
        {
            "name": "Lightning Bolt",
            "mana_value": 1,
            "colors": ["R"],
            "is_land": False,
            "is_creature": False,
        }
    ]
    assert client.get("/api/coverage/cards").json()["cards"] == []
    for params, count in [({}, 24), ({"limit": 0}, 1), ({"limit": 100}, 50)]:
        response = client.get("/api/coverage/cards", params={"q": "a", **params})
        assert len(response.json()["cards"]) == count


@pytest.mark.parametrize("host", ["17lands.com", "www.17lands.com"])
def test_hosted_17lands_links_require_paste(
    host, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setenv("ACADEMY_MODE", "hosted")
    monkeypatch.setattr(
        deck_sources, "_import_17lands", lambda *_: pytest.fail("network import")
    )
    url = f"https://{host}/deck/abc"
    result = TestClient(app).post("/api/decks/import-url", json={"url": url}).json()
    assert result["status"] == "manual_paste_required"
    assert result["message"] == "Copy the deck text from 17Lands and paste it below."
    with pytest.raises(ValueError, match="Redirected outside"):
        deck_sources._AllowlistedRedirectHandler().redirect_request(
            None, None, 302, "", {}, url
        )
