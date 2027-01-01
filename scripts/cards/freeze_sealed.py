"""Freeze held-out Sealed inventories from cached 17Lands public game dumps.

Run from the repository root with uv run --no-sync python -m scripts.cards.freeze_sealed.
Each source is fetched once, serially. Publish the result separately with manabot.data.
"""

import csv
from dataclasses import dataclass
import json
from pathlib import Path
import time
from typing import TextIO

from experiments.tla_corpus import PUBLIC_DATA_HOST, _open_csv, prefetch
from manabot import data
from manabot.infra.files import atomic_output
from manabot.pools import SPLIT_RULE, held_out_ids
from scripts.cards.limited_sheets import load_collation
from scripts.cards.seventeen_lands import SEALED_CORPUS, canonical_names

# VOW has no public Sealed game file. Arena released SPM as OM1.
SETS = "EOE TLA FDN FRA FIN DFT TMT MSH HOB SPM TDM SOS ECL".split()


@dataclass
class Inventory:
    cards: dict[str, int]
    draft_time: str
    games: int = 1


def reconstruct(stream: TextIO, expansion: str, limit: int = 100) -> dict:
    """Validate every row before selecting events, including nonadjacent rebuilds."""
    reader = csv.reader(stream)
    fields = next(reader)
    set_col, type_col, id_col, time_col = (
        fields.index(name)
        for name in ("expansion", "event_type", "draft_id", "draft_time")
    )
    zones = [
        [
            (i, field.removeprefix(prefix))
            for i, field in enumerate(fields)
            if field.startswith(prefix)
        ]
        for prefix in ("deck_", "sideboard_")
    ]
    if not all(zones) or len(set(fields)) != len(fields):
        raise ValueError("Expected unique deck and sideboard columns")
    columns = [column for zone in zones for column in zone]
    events: dict[str, Inventory] = {}
    rejected: set[str] = set()
    scanned = 0
    for scanned, row in enumerate(reader, 1):
        if (
            len(row) != len(fields)
            or row[set_col] != expansion
            or row[type_col] != "Sealed"
        ):
            raise ValueError(f"Wrong population or malformed row {scanned}")
        event = row[id_col]
        if not event or not row[time_col]:
            raise ValueError(f"Missing event identity in row {scanned}")
        if event in rejected:
            continue
        cards: dict[str, int] = {}
        for i, name in columns:
            value = row[i]
            if value in ("0", "0.0"):
                continue
            copies = float(value)
            if not copies.is_integer() or copies < 0:
                raise ValueError(f"Invalid card count in row {scanned}")
            if copies:
                cards[name] = cards.get(name, 0) + int(copies)
        previous = events.get(event)
        if (
            not cards
            or previous
            and (previous.cards != cards or previous.draft_time != row[time_col])
        ):
            rejected.add(event)
            events.pop(event, None)
        elif previous:
            previous.games += 1
        else:
            events[event] = Inventory(cards, row[time_col])

    # One game gives an inventory, but no second observation to verify it.
    verified = [key for key, event in events.items() if event.games >= 2]
    return {
        "expansion": expansion,
        "scanned_rows": scanned,
        "consistent_events": len(verified),
        "single_game_events": len(events) - len(verified),
        "rejected_events": len(rejected),
        "pools": [
            {
                "id": key,
                "draft_time": events[key].draft_time,
                "games": events[key].games,
                "cards": events[key].cards,
            }
            for key in sorted(held_out_ids(verified, limit))
        ],
    }


def translate_names(entry: dict, collation: dict) -> None:
    """Keep Arena aliases recoverable. No support or availability filter here."""
    aliases = canonical_names(collation)
    used = {name for row in entry["pools"] for name in row["cards"]}
    if len({aliases.get(name, name) for name in used}) != len(used):
        raise ValueError("Arena aliases merge distinct cards")
    entry["name_map"] = {name: aliases[name] for name in used if name in aliases}
    for row in entry["pools"]:
        row["cards"] = {
            aliases.get(name, name): count for name, count in row["cards"].items()
        }


def main() -> None:
    output = data.ROOT / SEALED_CORPUS
    if output.exists() or SEALED_CORPUS in data.load_manifest().files:
        raise SystemExit(f"Already frozen. Use manabot.data fetch {SEALED_CORPUS}")
    sets = {}
    cache = Path.home() / ".cache/manabot/17lands"
    for code in SETS:
        collation = load_collation(code.lower())
        expansion = collation.get("arena_set", code).upper()
        directory = cache / expansion / "Sealed"
        url = f"{PUBLIC_DATA_HOST}/game_data_public.{expansion}.Sealed.csv.gz"
        if not (directory / "source.json").exists():
            time.sleep(2)
        source = prefetch(directory, url)
        if source.url != url:
            raise ValueError(f"Unexpected cached source for {code}")
        with _open_csv(directory / "games.csv.gz") as stream:
            entry = reconstruct(stream, expansion)
        if not entry["pools"]:
            raise ValueError(f"No consistent Sealed events for {code}")
        translate_names(entry, collation)
        entry["source"] = source.model_dump()
        sets[code] = entry
        print(
            code,
            entry["scanned_rows"],
            "games,",
            entry["rejected_events"],
            "rejected,",
            len(entry["pools"]),
            "held out",
            flush=True,
        )
    corpus = {
        "schema_version": 1,
        "event_type": "Sealed",
        "split": "held_out",
        "split_rule": SPLIT_RULE,
        "license": "CC BY 4.0, 17Lands (https://www.17lands.com/public_datasets)",
        "modified": "reconstructed pools, filtered to supported cards at deal time only",
        "sets": sets,
    }
    with atomic_output(output, overwrite=False) as file:
        file.write(json.dumps(corpus, sort_keys=True, separators=(",", ":")).encode())


if __name__ == "__main__":
    main()
