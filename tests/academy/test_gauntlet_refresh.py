"""Exercise the refresh through the real URL cache, importer and native admission."""

from io import BytesIO
import json
from pathlib import Path
import time
from types import SimpleNamespace

import pytest

from managym.academy import deck_sources
from managym.academy.gauntlet_refresh import (
    FORMATS,
    GOLDFISH,
    Deck,
    refresh,
    select_roster,
)


def test_refresh_rejects_unsupported_sideboard_and_reuses_downloads(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    pages = {}
    lists = {
        "Fish &amp; Chips": "60 Island\n\n14 Forest\n1 Lorien Revealed\n",
        "Burn": "60 Mountain\n\n15 Plains\n",
        "Unplayable": "60 Island\n\n13 Forest\n1 Missing Fish\n1 Missing Chips\n",
        "Incomplete": "60 Forest\n\n14 Plains\n",
    }
    for i, fmt in enumerate(FORMATS):
        links = []
        for j, (name, source) in enumerate(lists.items()):
            slug = f"{fmt.lower()}-{j}"
            deck_id = i * 10 + j
            links.extend(
                [
                    f'<a href="/archetype/{slug}"><span>Card image</span></a>',
                    f'<a href="/archetype/{slug}#online">{name}</a>',
                    f'<a href="/archetype/{slug}#paper">{name}</a>',
                ]
            )
            pages[f"/archetype/{slug}"] = (
                f"Format: {fmt}<br>Deck Date: Dec 9, 2026</p>"
                f'<a href="/deck/download/{deck_id}">Text File</a>'
            )
            pages[f"/deck/download/{deck_id}"] = source
        pages[f"/metagame/{fmt.lower()}/full"] = "\n".join(links)

    delays = []

    def respond(request, timeout):
        assert request.get_header("User-agent") == "DecklistImporter/1.0"
        assert request.full_url.startswith(GOLDFISH + "/")
        return BytesIO(pages.pop(request.selector).encode())

    monkeypatch.setenv("MANABOT_CACHE_DIR", str(tmp_path))
    monkeypatch.setattr(
        deck_sources, "build_opener", lambda *args: SimpleNamespace(open=respond)
    )
    monkeypatch.setattr(
        deck_sources, "time", SimpleNamespace(time=time.time, sleep=delays.append)
    )
    path = tmp_path / "pack.json"
    path.write_text("[]\n")
    requests = len(pages)
    refresh(path)
    first = path.read_bytes()
    decks = json.loads(first)
    assert not pages
    assert len(decks) == 6
    assert decks[0] == {
        "format": "Standard",
        "archetype": "Fish & Chips",
        "source_url": f"{GOLDFISH}/deck/0",
        "date": "2026-12-09",
        "lines": ["60 Island", "Sideboard", "14 Forest", "1 Lórien Revealed"],
    }
    assert {d["archetype"] for d in decks} == {"Fish & Chips", "Burn"}
    output = capsys.readouterr().out
    assert "+++ b/pack.json" in output
    for i, fmt in enumerate(FORMATS):
        assert (
            f"Reject {fmt} Incomplete {GOLDFISH}/deck/{i * 10 + 3} — 60 main, 14 sideboard"
            in output
        )
        assert (
            f"Reject {fmt} Unplayable {GOLDFISH}/deck/{i * 10 + 2} — unsupported Missing Fish | Missing Chips"
            in output
        )

    refresh(path)
    assert "pack.json unchanged" in capsys.readouterr().out
    assert path.read_bytes() == first
    assert delays == [1] * requests


def test_balance_keeps_current_lists_in_order_and_drops_stale_urls() -> None:
    def decks(fmt: str) -> list[Deck]:
        return [
            Deck(
                format=fmt,
                archetype=f"Deck {i}",
                source_url=f"{fmt}/{i}",
                date="2026-12-09",
                lines=[],
            )
            for i in range(8)
        ]

    standard, pioneer, pauper = map(decks, FORMATS)
    current = [standard[6], standard[2], standard[7]]
    duplicate = {**standard[1], "archetype": "DECK 6"}
    ranked = [duplicate, *standard[:7], *pioneer, *pauper]
    expected = [
        standard[6],
        standard[2],
        standard[0],
        standard[1],
        *pioneer[:3],
        *pauper[:3],
    ]
    assert select_roster(current, ranked) == expected
    assert select_roster(expected, ranked) == expected
    assert select_roster([], [*standard, pioneer[0], pauper[0]]) == [
        *standard[:6],
        pioneer[0],
        pauper[0],
    ]


def test_incomplete_refresh_preserves_pack(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    path = tmp_path / "pack.json"
    path.write_text("[]\n")
    monkeypatch.setattr(
        deck_sources, "_fetch_allowed_url", lambda *args, **kwargs: "<html></html>"
    )
    with pytest.raises(ValueError, match="No archetypes"):
        refresh(path)
    assert path.read_text() == "[]\n"
