"""Tournament ingestion, share and admission, with no network access."""

from datetime import UTC, datetime
import json
from pathlib import Path

import httpx
import pytest

from managym.academy import tournament_decks
from managym.academy.gauntlet_refresh import CORPUS, PACK, refresh
from managym.academy.tournament_decks import FORMATS, MTGO, TOPDECK, Corpus, collect


def test_frozen_results_rebuild_pack_offline(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    def fail(*args, **kwargs):
        pytest.fail("offline rebuild contacted a source")

    monkeypatch.setattr(httpx.Client, "send", fail)
    pack = tmp_path / PACK.name
    refresh(CORPUS, pack, offline=True)
    assert pack.read_bytes() == PACK.read_bytes()
    corpus = Corpus.model_validate_json(CORPUS.read_bytes())
    for deck in corpus.decks:
        assert deck.archetype == tournament_decks.archetype(deck.format, deck.main)


def test_gauntlet_keeps_both_formats_of_izzet_spellementals() -> None:
    decks = {
        deck["format"]: deck
        for deck in json.loads(PACK.read_bytes())
        if deck["archetype"] == "Izzet Spellementals"
    }
    assert set(decks) == {"Standard", "Pioneer"}
    lines = decks["Pioneer"]["lines"]
    main = lines[: lines.index("Sideboard")]
    assert "1 Shivan Reef" in main
    assert "4 Stubborn Denial" in main


def test_gauntlet_selects_the_best_complete_pauper_burn_and_goblins_lists() -> None:
    pauper = {
        deck["archetype"]: deck
        for deck in json.loads(PACK.read_bytes())
        if deck["format"] == "Pauper"
    }
    for archetype, place, main, side in [
        ("Burn", 1, "4 Sneaky Snacker", "2 Electrickery"),
        ("Goblins", 2, "4 Great Furnace", "1 Flaring Pain"),
    ]:
        deck = pauper[archetype]
        assert deck["placement"] == place
        lines = deck["lines"]
        split = lines.index("Sideboard")
        assert main in lines[:split]
        assert side in lines[split + 1 :]


def _event(fmt: str, slug: str, day: str) -> str:
    def card(name: str, qty: int) -> dict:
        return {"qty": str(qty), "card_attributes": {"card_name": name}}

    decks = []
    for rank in reversed(range(1, 9)):
        side = [card("Forest", 15)]
        if rank == 1:
            side = [
                card("Forest", 13),
                card("Missing Fish", 1),
                card("Missing Chips", 1),
            ]
        if rank == 2:
            side = [card("Forest", 14)]
        decks.append(
            {
                "loginid": str(rank),
                "player": f"Pilot {rank}",
                "main_deck": [card("Island", 20), card("Island", 40)],
                "sideboard_deck": side,
            }
        )
    return (
        "window.MTGO.decklists.data = "
        + json.dumps(
            {
                "format": "C" + fmt.upper(),
                "description": f"{fmt} Challenge 32",
                "starttime": day + " 20:00:00.0",
                "site_name": slug,
                "decklists": decks,
                "final_rank": [
                    {"loginid": str(i), "rank": str(i)} for i in range(1, 9)
                ],
            }
        )
        + ";"
    )


def test_ingest_public_results_with_cache_and_pacing(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    today = datetime.now(UTC).date()
    pages = {}
    index = ['<a href="/decklist/pioneer-league-2026-01-011" class="decklists-link">']
    for fmt in FORMATS:
        slug = f"{fmt.lower()}-challenge-32-{today}1000"
        index.append(f'<a href="/decklist/{slug}" class="decklists-link">')
        pages[f"{MTGO}/decklist/{slug}"] = _event(fmt, slug, str(today))
    calls = []
    delays = []

    def respond(self, request, **kwargs):
        url = str(request.url)
        calls.append(url)
        assert request.headers["User-Agent"] == "DecklistImporter/1.0"
        if url.startswith(MTGO):
            assert "authorization" not in request.headers
            text = "".join(index * 2) if "/decklists/" in url else pages.pop(url)
            return httpx.Response(200, text=text, request=request)
        assert request.headers["Authorization"] == "fixture"
        if request.method == "POST":
            assert url == TOPDECK + "/api/v2/tournaments"
            query = json.loads(request.content)
            assert query["participantMin"] == 64
            events = []
            if query["format"] == "Pauper":
                events.append(
                    {
                        "TID": "regional",
                        "tournamentName": "Regional",
                        "format": "Pauper",
                        "startDate": query["start"],
                    }
                )
            return httpx.Response(200, json=events, request=request)
        assert url == TOPDECK + "/api/v2/tournaments/regional/standings"
        return httpx.Response(
            200,
            request=request,
            json=[
                {"standing": 9, "decklist": "not a Top 8 list"},
                {"standing": 2, "decklist": "https://example.org/other"},
                {
                    "standing": 1,
                    "name": "Private",
                    "discord": "Private",
                    "decklist": "~~Mainboard~~\n56 Island\n4 Tolarian Terror\n~~Sideboard~~\n15 Forest",
                },
            ],
        )

    monkeypatch.setattr(httpx.Client, "send", respond)
    monkeypatch.setattr(tournament_decks.time, "sleep", delays.append)
    corpus = collect(today, tmp_path, "fixture")
    assert not pages
    count = len(calls)
    assert collect(today, tmp_path, "fixture") == corpus
    assert len(calls) == len(delays) == count
    assert delays.count(13) == 3 and min(delays) >= 3
    assert len(corpus.decks) == 25
    first, last = corpus.decks[0], corpus.decks[-1]
    assert first.pilot == "Pilot 1" and first.placement == 1
    assert first.source_url.endswith("#deck_Pilot_1")
    assert first.main == {"Island": 60}
    assert first.sideboard["Missing Fish"] == 1
    assert last.source == "TopDeck.gg" and last.archetype == "Blue Terror"
    assert last.placement == 1 and last.sideboard == {"Forest": 15}
    assert last.pilot is None
    assert "Private" not in (tmp_path / "topdeck-Pauper.json").read_text()
    assert "Data provided by TopDeck.gg (https://topdeck.gg)" in capsys.readouterr().out


def test_share_includes_rejections_and_uses_best_complete_list(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    today = datetime.now(UTC).date()
    rows = []
    for fmt in FORMATS:
        slug = f"{fmt.lower()}-challenge-32-{today}1000"
        decks = tournament_decks.mtgo_results(
            _event(fmt, slug, str(today)), slug, fmt, today
        )
        for deck, label in zip(
            decks, ["B"] * 4 + ["A"] * 3 + ["Unclassified"], strict=True
        ):
            rows.append(deck.model_copy(update={"archetype": label}))
    snapshot = tmp_path / "results.json"
    corpus = Corpus(version=1, start=today, end=today, decks=rows[::-1])
    snapshot.write_text(corpus.model_dump_json())
    pack = tmp_path / "pack.json"
    refresh(snapshot, pack, offline=True)
    assert [
        (d["format"], d["archetype"], d["placement"])
        for d in json.loads(pack.read_text())
    ] == [(fmt, label, rank) for fmt in FORMATS for label, rank in [("B", 3), ("A", 5)]]
    output = capsys.readouterr().out
    assert "B — 4/8 (50.0%)" in output
    assert "Reject Pioneer B #1" in output
    assert "Missing Chips | Missing Fish" in output
    assert "60 main, 14 sideboard" in output
    assert "3  Missing Fish" in output


def test_incomplete_refresh_preserves_both_files(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    today = str(datetime.now(UTC).date())
    slug = f"standard-challenge-32-{today}1000"

    def missing_rank(self, request, **kwargs):
        if "/decklists/" in request.url.path:
            text = f'<a href="/decklist/{slug}" class="decklists-link">'
        else:
            text = _event("Standard", slug, today).replace('"rank": "8"', '"rank": "9"')
        return httpx.Response(200, request=request, text=text)

    monkeypatch.setattr(httpx.Client, "send", missing_rank)
    monkeypatch.setattr(tournament_decks.time, "sleep", lambda seconds: None)
    monkeypatch.setenv("MANABOT_CACHE_DIR", str(tmp_path))
    monkeypatch.delenv("TOPDECK_API_KEY", raising=False)
    corpus, pack = tmp_path / "results.json", tmp_path / "pack.json"
    for path in (corpus, pack):
        path.write_text("untouched")
    with pytest.raises(ValueError, match="Incomplete MTGO results"):
        refresh(corpus, pack, offline=False)
    assert corpus.read_text() == pack.read_text() == "untouched"
