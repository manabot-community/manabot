"""Collect published Top 8 finishes for the Constructed metagame sample."""

from collections import Counter
from datetime import UTC, date as Date, datetime, time as Time, timedelta
import json
from pathlib import Path
import re
import time
from typing import Any, Literal
from urllib.parse import quote

import httpx
from pydantic import BaseModel, Field, PositiveInt, TypeAdapter, model_validator

from managym.academy.deck_sources import normalize_decklist_source
from managym.academy.seventeenlands import _atomic_write

Format = Literal["Standard", "Pioneer", "Pauper"]
FORMATS: tuple[Format, ...] = ("Standard", "Pioneer", "Pauper")
EVENT_LIMIT = 6
MTGO = "https://www.mtgo.com"
TOPDECK = "https://topdeck.gg"
_CHALLENGE = re.compile(
    r'href="/decklist/((standard|pioneer|pauper)-challenge-\d+-(\d{4}-\d{2}-\d{2})\d+)"'
)

# First matching maindeck signature wins. Put narrow build-arounds before shared spells.
_SIGNATURES = {
    "Standard": {
        "Orzhov Lifegain": "Case of the Uneaten Feast",
        "Abzan Convocation": "Lunar Convocation",
        "Azorius Momo": "Momo, Friendly Flier",
        "Four-Color Control": "Jeskai Revelation",
        "Selesnya Warg": "Bejeweled Warg",
        "Izzet Spellementals": "Eddymurk Crab",
        "Izzet Control": "Molten-Core Maestro",
        "Dimir Oculus": "Abhorrent Oculus",
        "Dimir Reanimator": "Superior Spider-Man",
        "Dimir Midrange": "Kavaero, Mind-Bitten",
        "Dimir Tempo": "Enduring Curiosity",
        "Mono-Red Aggro": "Hired Claw",
        "Azorius Control": "Fatehold Charm",
        "Boros Equipment": "Dragonfire Blade",
        "Jund Sacrifice": "Biotech Specialist",
        "Rakdos Discard": "Marauding Mako",
        "Sephiroth Sacrifice": "Sephiroth, Fabled SOLDIER",
        "Bant Familiar": "Bramble Familiar",
    },
    "Pioneer": {
        "Creativity": "Indomitable Creativity",
        "Jund Sacrifice": "Mayhem Devil",
        "Azorius Soldiers": "Fortified Beachhead",
        "Azorius Control": "No More Lies",
        "Rakdos Midrange": "Bloodtithe Harvester",
        "Golgari Midrange": "Graveyard Trespasser",
        "Izzet Spellementals": "Eddymurk Crab",
        "Izzet Phoenix": "Arclight Phoenix",
        "Izzet Looting": "Proft's Eidetic Memory",
        "Burn": "Wizard's Lightning",
        "Dimir Ninjas": "Moon-Circuit Hacker",
        "Orzhov Lifegain": "Haliya, Guided by Light",
        "Mission": "Anthropological Mission",
        "Dimir Bounce": "Hopeless Nightmare",
    },
    "Pauper": {
        "Walls": "Overgrown Battlement",
        "Spy": "Balustrade Spy",
        "Tron": "Urza's Tower",
        "Affinity": "Refurbished Familiar",
        "Boros Glint Hawk": "Glint Hawk",
        "Bogles": "Ancestral Mask",
        "Goblins": "Goblin Bushwhacker",
        "Storm": "Goblin Anarchomancer",
        "Gardens": "Khalni Garden",
        "Dimir Control": "Contaminated Aquifer",
        "Blue Terror": "Tolarian Terror",
        "Burn": "Fireblast",
    },
}


def archetype(fmt: Format, main: dict[str, int]) -> str:
    for label, card in _SIGNATURES[fmt].items():
        if card in main:
            return label
    return "Unclassified"


class Finish(BaseModel, frozen=True, extra="forbid"):
    source: Literal["MTGO", "TopDeck.gg"]
    event: str = Field(min_length=1)
    format: Format
    date: Date
    placement: int = Field(ge=1, le=8)
    pilot: str | None = None
    archetype: str
    main: dict[str, PositiveInt] = Field(min_length=1)
    sideboard: dict[str, PositiveInt]
    source_url: str
    retrieved: Date

    @model_validator(mode="after")
    def check_source(self) -> "Finish":
        prefix = MTGO + "/decklist/" if self.source == "MTGO" else TOPDECK + "/event/"
        if not self.source_url.startswith(prefix) or self.date > self.retrieved:
            raise ValueError("Invalid event URL or retrieval date")
        return self


class Corpus(BaseModel, frozen=True, extra="forbid"):
    version: Literal[1]
    start: Date
    end: Date
    decks: list[Finish]

    @model_validator(mode="after")
    def check_window(self) -> "Corpus":
        seen = set()
        for deck in self.decks:
            key = (deck.source_url.partition("#")[0], deck.placement)
            if key in seen or not self.start <= deck.date <= self.end:
                raise ValueError(f"Duplicate or out-of-window result {key}")
            seen.add(key)
        return self


def _mtgo_cards(rows: list[dict[str, Any]]) -> dict[str, int]:
    counts: Counter[str] = Counter()
    for row in rows:
        counts[row["card_attributes"]["card_name"]] += int(row["qty"])
    return dict(sorted(counts.items()))


def mtgo_results(page: str, slug: str, fmt: Format, today: Date) -> list[Finish]:
    data = page.partition("window.MTGO.decklists.data =")[2].lstrip()
    event, _ = json.JSONDecoder().raw_decode(data)
    if (
        event["site_name"] != slug
        or event["format"] != "C" + fmt.upper()
        or event["starttime"][:10] not in slug
    ):
        raise ValueError(f"Unexpected tournament at {slug}")
    if not event.get("decklists") and event.get("brackets"):
        print(f"Skip {MTGO}/decklist/{slug} — no published decks")
        return []
    # Deck order and Swiss standings both differ from playoff placement.
    by_id = {deck["loginid"]: deck for deck in event["decklists"]}
    ranks = {int(row["rank"]): row["loginid"] for row in event["final_rank"]}
    if len({ranks[i] for i in range(1, 9)}) != 8:
        raise ValueError("Duplicate Top 8 player")
    results = []
    for rank in range(1, 9):
        deck = by_id[ranks[rank]]
        pilot = deck["player"]
        main = _mtgo_cards(deck["main_deck"])
        results.append(
            Finish(
                source="MTGO",
                event=event["description"],
                format=fmt,
                date=Date.fromisoformat(event["starttime"][:10]),
                placement=rank,
                pilot=pilot,
                archetype=archetype(fmt, main),
                main=main,
                sideboard=_mtgo_cards(deck["sideboard_deck"]),
                source_url=f"{MTGO}/decklist/{slug}#deck_{quote(pilot.replace(' ', '_'), safe='')}",
                retrieved=today,
            )
        )
    return results


def _topdeck_cards(raw: str) -> tuple[dict[str, int], dict[str, int]]:
    text = normalize_decklist_source(
        raw.replace("~~", ""), blank_line_splits_sideboard=True
    )
    main: Counter[str] = Counter()
    side: Counter[str] = Counter()
    section = main
    for line in text.source.splitlines():
        if line == "Sideboard":
            section = side
        elif line == "Main":
            section = main
        else:
            count, name = line.split(" ", 1)
            section[name] += int(count)
    return dict(sorted(main.items())), dict(sorted(side.items()))


def _request(
    client: httpx.Client, url: str, *, key: str | None = None, query: dict | None = None
) -> str:
    # Stay below five bulk searches per minute, even when several formats are empty.
    time.sleep(13 if query else 3)
    headers = {"Authorization": key} if key else {}
    with client.stream(
        "POST" if query else "GET", url, headers=headers, json=query
    ) as response:
        if (
            url.startswith(MTGO + "/decklist/")
            and response.status_code == 302
            and response.headers.get("location") == "/decklists"
        ):
            return ""
        response.raise_for_status()
        body = bytearray()
        for chunk in response.iter_bytes():
            body.extend(chunk)
            if len(body) > 16 * 1024 * 1024:
                raise ValueError(f"Oversized tournament response from {url}")
        if not body:
            raise ValueError(f"Empty tournament response from {url}")
        return body.decode()


def topdeck_results(
    client: httpx.Client, key: str, fmt: Format, start: Date, today: Date
) -> list[Finish]:
    url = TOPDECK + "/api/v2/tournaments"
    query = {
        "game": "Magic: The Gathering",
        "format": fmt,
        "participantMin": 64,
        "start": int(datetime.combine(start, Time.min, UTC).timestamp()),
        "end": int(datetime.combine(today, Time.max, UTC).timestamp()),
        "columns": ["wins"],
    }
    events = json.loads(_request(client, url, key=key, query=query))
    results = []
    for event in sorted(events, key=lambda e: (-e["startDate"], e["TID"]))[
        :EVENT_LIMIT
    ]:
        tid = event["TID"]
        if event["format"] != fmt or not re.fullmatch(r"[\w-]+", tid):
            raise ValueError("Unexpected TopDeck event")
        if event.get("isTeamEvent") or event.get("isLeague"):
            continue
        # The bulk endpoint doesn't document individual placements. Only retain
        # public counted lists, never identity fields, staff data or external links.
        standings = json.loads(_request(client, f"{url}/{tid}/standings", key=key))
        for row in standings:
            rank = row["standing"]
            if not rank or rank > 8:
                continue
            raw = (row.get("decklist") or "").strip()
            if not raw or raw.startswith(("http:", "https:")):
                print(f"Skip {TOPDECK}/event/{tid} #{rank} — no public deck text")
                continue
            main, sideboard = _topdeck_cards(raw)
            results.append(
                Finish(
                    source="TopDeck.gg",
                    event=event["tournamentName"],
                    format=fmt,
                    date=datetime.fromtimestamp(event["startDate"], UTC).date(),
                    placement=rank,
                    archetype=archetype(fmt, main),
                    main=main,
                    sideboard=sideboard,
                    source_url=f"{TOPDECK}/event/{tid}",
                    retrieved=today,
                )
            )
    return results


def collect(today: Date, cache: Path, topdeck_key: str | None) -> Corpus:
    start = today - timedelta(days=13)
    decks = []
    if topdeck_key:
        print(f"Data provided by TopDeck.gg ({TOPDECK})")
    else:
        print("MTGO only — no TOPDECK_API_KEY")
    with httpx.Client(
        headers={"User-Agent": "DecklistImporter/1.0"}, timeout=30
    ) as client:

        def page(path: str) -> str:
            file = cache / (path.replace("/", "-") + ".html")
            if file.exists() and time.time() - file.stat().st_mtime < 6 * 3600:
                if datetime.fromtimestamp(file.stat().st_mtime, UTC).date() == today:
                    return file.read_text(encoding="utf-8")
            text = _request(client, f"{MTGO}/{path}")
            _atomic_write(file, text.encode())
            return text

        challenges: dict[str, dict[str, Date]] = {fmt.lower(): {} for fmt in FORMATS}
        for month in sorted({start.strftime("%Y/%m"), today.strftime("%Y/%m")}):
            index = page("decklists/" + month)
            if 'class="decklists-link"' not in index:
                raise ValueError(f"Missing MTGO index for {month}")
            for slug, name, stamp in _CHALLENGE.findall(index):
                when = Date.fromisoformat(stamp)
                if start <= when <= today:
                    challenges[name][slug] = when

        for fmt in FORMATS:
            events = challenges[fmt.lower()]
            if not events:
                raise ValueError(f"No recent MTGO Challenges for {fmt}")
            for slug in sorted(events, key=lambda s: (events[s], s), reverse=True)[
                :EVENT_LIMIT
            ]:
                try:
                    html = page("decklist/" + slug)
                    if not html:
                        print(f"Skip {MTGO}/decklist/{slug} — redirected to index")
                        continue
                    decks.extend(mtgo_results(html, slug, fmt, today))
                except (KeyError, ValueError, TypeError) as exc:
                    raise ValueError(
                        f"Incomplete MTGO results at {slug} ({exc})"
                    ) from exc
            if topdeck_key:
                # Cache only the minimized public records, replacing the previous window.
                file = cache / f"topdeck-{fmt}.json"
                records = TypeAdapter(list[Finish])
                if (
                    file.exists()
                    and datetime.fromtimestamp(file.stat().st_mtime, UTC).date()
                    == today
                ):
                    rows = records.validate_json(file.read_bytes())
                else:
                    rows = topdeck_results(client, topdeck_key, fmt, start, today)
                    _atomic_write(file, records.dump_json(rows))
                decks.extend(rows)
    return Corpus(version=1, start=start, end=today, decks=decks)
