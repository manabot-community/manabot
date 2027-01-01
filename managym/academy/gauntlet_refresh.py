"""Freeze recent tournament results, or rebuild the gauntlet offline from a snapshot."""

import argparse
from collections import Counter, defaultdict
from datetime import UTC, datetime
from difflib import unified_diff
from itertools import zip_longest
import json
import os
from pathlib import Path

import httpx

from managym.academy.deck_sources import inspect_decklist_source
from managym.academy.seventeenlands import _atomic_write
from managym.academy.tournament_decks import FORMATS, TOPDECK, Corpus, Finish, collect

PACK = Path(__file__).parent / "packs" / "constructed-gauntlet.json"
CORPUS = PACK.with_name("constructed-results.json")


def representative(group: list[Finish], missing: Counter[str]) -> dict | None:
    """Choose the best finish but inspect every list for the coverage worklist."""
    winner = None
    for deck in sorted(
        group, key=lambda d: (d.placement, -d.date.toordinal(), d.source_url)
    ):
        lines = [
            *(f"{count} {name}" for name, count in deck.main.items()),
            "Sideboard",
            *(f"{count} {name}" for name, count in deck.sideboard.items()),
        ]
        report = inspect_decklist_source("\n".join(lines))
        ref = f"#{deck.placement} {deck.source_url}"
        reasons = []
        if cards := report["unsupported_cards"]:
            missing.update(cards)
            reasons.append("missing " + " | ".join(cards))
        elif not report["admitted"]:
            reasons.extend(issue["message"] for issue in report["issues"])
            if not reasons:
                reasons.append("native admission failed")
        if (report["main_count"], report["sideboard_count"]) != (60, 15):
            reasons.append(
                f"{report['main_count']} main, {report['sideboard_count']} sideboard"
            )
        if reasons:
            print(
                f"    Reject {deck.format} {deck.archetype} {ref} — {' / '.join(reasons)}"
            )
        elif winner is None:
            print(f"    Admitted {ref}")
            winner = deck.model_dump(
                mode="json", exclude={"main", "sideboard", "retrieved"}
            )
            winner["lines"] = report["normalized_source"].splitlines()
    return winner


def select_roster(corpus: Corpus) -> list[dict]:
    print(f"Top 8 metagame share, {corpus.start} through {corpus.end}")
    if any(deck.source == "TopDeck.gg" for deck in corpus.decks):
        print(f"Data provided by TopDeck.gg ({TOPDECK})")
    pools = []
    missing: Counter[str] = Counter()
    for fmt in FORMATS:
        groups: dict[str, list[Finish]] = defaultdict(list)
        for deck in corpus.decks:
            if deck.format == fmt:
                groups[deck.archetype].append(deck)
        total = sum(map(len, groups.values()))
        print(f"\n{fmt} ({total} lists)")
        pool = []
        for label, group in sorted(groups.items(), key=lambda g: (-len(g[1]), g[0])):
            print(f"  {label} — {len(group)}/{total} ({len(group) / total:.1%})")
            winner = representative(group, missing)
            if winner and label != "Unclassified":
                pool.append(winner)
        pools.append(pool[:6])

    if missing:
        print("\nMost frequent missing cards by number of lists")
        for name, count in missing.most_common(10):
            print(f"  {count:3}  {name}")

    rounds = zip_longest(*pools)
    roster = [deck for row in rounds for deck in row if deck][:10]
    counts = Counter(deck["format"] for deck in roster)
    print("\nSelected " + ", ".join(f"{counts[fmt]} {fmt}" for fmt in FORMATS))
    if len(roster) < 6 or not all(counts[fmt] for fmt in FORMATS):
        raise ValueError("Need six supported decks covering all three formats")
    return sorted(roster, key=lambda d: FORMATS.index(d["format"]))


def refresh(corpus_path: Path, pack_path: Path, *, offline: bool) -> None:
    if offline:
        corpus = Corpus.model_validate_json(corpus_path.read_bytes())
    else:
        cache = Path(
            os.environ.get("MANABOT_CACHE_DIR", "~/.cache/manabot")
        ).expanduser()
        corpus = collect(
            datetime.now(UTC).date(),
            cache / "tournaments",
            os.getenv("TOPDECK_API_KEY"),
        )
    roster = select_roster(corpus)
    if not offline:
        _atomic_write(corpus_path, (corpus.model_dump_json(indent=2) + "\n").encode())
    before = pack_path.read_text(encoding="utf-8") if pack_path.exists() else ""
    after = json.dumps(roster, ensure_ascii=False, indent=2) + "\n"
    if before == after:
        print(f"{pack_path.name} unchanged")
        return
    print(
        "\n".join(
            unified_diff(
                before.splitlines(),
                after.splitlines(),
                fromfile="a/" + pack_path.name,
                tofile="b/" + pack_path.name,
                lineterm="",
            )
        )
    )
    _atomic_write(pack_path, after.encode())


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "action", nargs="?", default="refresh", choices=("refresh", "rebuild")
    )
    try:
        refresh(CORPUS, PACK, offline=parser.parse_args().action == "rebuild")
    except (OSError, ValueError, KeyError, TypeError, httpx.HTTPError) as error:
        raise SystemExit(f"Gauntlet unchanged — {error}") from error
