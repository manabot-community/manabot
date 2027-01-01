"""Freeze supported MTGGoldfish metagame lists for the hosted Constructed gauntlet."""

from collections.abc import Iterator
from datetime import datetime
from difflib import unified_diff
from functools import partial
from html import unescape
from itertools import islice, zip_longest
import json
from pathlib import Path
import re
import sys
from tempfile import TemporaryDirectory
from typing import TypedDict

from managym.academy import deck_sources

PACK = Path(__file__).parent / "packs" / "constructed-gauntlet.json"
FORMATS = ("Standard", "Pioneer", "Pauper")
GOLDFISH = "https://www.mtggoldfish.com"
_ARCHETYPE = re.compile(
    r"""<a\b[^>]*\bhref=["']/archetype/([\w-]+)(?:#\w+)?["'][^>]*>([^<]+)</a>""",
    re.IGNORECASE,
)
_DECK_DATE = re.compile(r"Deck Date:\s*([A-Za-z]{3} \d{1,2}, \d{4})")


class Deck(TypedDict):
    archetype: str
    format: str
    date: str
    source_url: str
    lines: list[str]


def candidates(fmt: str) -> Iterator[Deck]:
    fetch = partial(
        deck_sources._fetch_allowed_url,
        user_agent="DecklistImporter/1.0",
        delay_seconds=1,
    )
    url = f"{GOLDFISH}/metagame/{fmt.lower()}/full"
    page = fetch(url, accept="text/html")
    # Online and paper links point to the same representative deck.
    links = {
        slug: unescape(name).strip()
        for slug, name in _ARCHETYPE.findall(page)
        if name.strip()
    }
    if not links:
        raise ValueError(f"No archetypes found on {url}")

    for slug, name in islice(links.items(), 60):
        deck_id, page = deck_sources._mtggoldfish_archetype(slug, fetch)
        source_url = f"{GOLDFISH}/deck/{deck_id}"
        match = _DECK_DATE.search(page)
        if not match or f"Format: {fmt}" not in page:
            raise ValueError(
                f"Missing deck date or wrong format for {fmt} {name} {source_url}"
            )
        date = datetime.strptime(match[1], "%b %d, %Y").date().isoformat()
        report = deck_sources._download_mtggoldfish(deck_id, name, fetch)
        reasons = []
        if report["unsupported_cards"]:
            reasons.append("unsupported " + " | ".join(report["unsupported_cards"]))
        if not report["admitted"] and not reasons:
            reasons.extend(issue["message"] for issue in report["issues"])
            if not reasons:
                reasons.append("admission failed")
        if (report["main_count"], report["sideboard_count"]) != (60, 15):
            reasons.append(
                f"{report['main_count']} main, {report['sideboard_count']} sideboard"
            )
        if reasons:
            print(
                f"Reject {fmt} {name} {source_url} — {' / '.join(reasons)}", flush=True
            )
            continue
        yield Deck(
            archetype=name,
            format=fmt,
            date=date,
            source_url=source_url,
            lines=report["normalized_source"].splitlines(),
        )


def select_roster(current: list[Deck], admitted: list[Deck]) -> list[Deck]:
    """Keep returning decks in order, then fill from metagame rank within each format."""
    rank = {(d["format"], d["source_url"]): i for i, d in enumerate(current)}
    pools: dict[str, list[Deck]] = {fmt: [] for fmt in FORMATS}
    urls: set[str] = set()
    archetypes: set[tuple[str, str]] = set()
    for deck in sorted(
        admitted, key=lambda d: rank.get((d["format"], d["source_url"]), len(current))
    ):
        key = (deck["format"], deck["archetype"].casefold())
        if key in archetypes or deck["source_url"] in urls:
            continue
        archetypes.add(key)
        urls.add(deck["source_url"])
        pools[deck["format"]].append(deck)

    # Take one per format per round, then group them for the opponent picker.
    rounds = zip_longest(*(pool[:6] for pool in pools.values()))
    roster = [deck for row in rounds for deck in row if deck][:10]
    return sorted(roster, key=lambda deck: FORMATS.index(deck["format"]))


def refresh(path: Path) -> None:
    before = path.read_text(encoding="utf-8")
    admitted = [deck for fmt in FORMATS for deck in candidates(fmt)]
    roster = select_roster(json.loads(before), admitted)
    for deck in admitted:
        if deck not in roster:
            print(
                f"Skip {deck['format']} {deck['archetype']} {deck['source_url']} — roster limits"
            )
    counts = {fmt: sum(d["format"] == fmt for d in roster) for fmt in FORMATS}
    print(", ".join(f"{n} {fmt}" for fmt, n in counts.items()))
    if len(roster) < 6 or not all(counts.values()):
        raise ValueError("Need six supported decks covering all three formats")

    after = json.dumps(roster, ensure_ascii=False, indent=2) + "\n"
    if before == after:
        print(f"{path.name} unchanged")
        return
    sys.stdout.writelines(
        unified_diff(
            before.splitlines(keepends=True),
            after.splitlines(keepends=True),
            fromfile=f"a/{path.name}",
            tofile=f"b/{path.name}",
        )
    )
    with TemporaryDirectory(dir=path.parent) as directory:
        staged = Path(directory) / path.name
        staged.write_text(after, encoding="utf-8")
        staged.replace(path)


if __name__ == "__main__":
    try:
        refresh(PACK)
    except (OSError, ValueError) as error:
        raise SystemExit(f"Gauntlet unchanged — {error}") from error
