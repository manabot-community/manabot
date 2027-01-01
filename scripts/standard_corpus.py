"""Import a frozen MTGTop8 census or capture an event for offline review."""

import argparse
from collections import Counter
from hashlib import sha256
from html import unescape
import json
from pathlib import Path
import re
import sys
import time
from urllib.request import urlopen

if not __package__:
    sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from manabot.infra.files import atomic_json, atomic_output  # noqa: E402
from manabot.recipes.standard_corpus import StandardCorpus, TournamentList  # noqa: E402
import managym  # noqa: E402


def import_sample(source: Path) -> StandardCorpus:
    data = source.read_bytes()
    # Ignore the census's historical miss/smiss lists. Admission is world-specific.
    entries = [
        TournamentList(
            deck_id=row["d"],
            event_id=row["e"],
            weight=row["w"],
            event_label=row["label"],
            source_label=row["name"],
            main=row["main"],
            sideboard=row["side"],
        )
        for row in json.loads(data)
    ]
    return StandardCorpus.from_lists(entries, sha256(data).hexdigest())


def capture_event(event: int, label: str, weight: int, out: Path) -> None:
    """Cache up to 16 finishers and retain a digest for each source response."""
    receipts = {}

    def read(url: str, filename: str) -> str:
        path = out / filename
        if not path.exists():
            time.sleep(5)
            with (
                urlopen(url, timeout=40) as response,
                atomic_output(path, overwrite=False) as f,
            ):
                f.write(response.read())
        data = path.read_bytes()
        receipts[filename] = {"url": url, "sha256": sha256(data).hexdigest()}
        return data.decode("latin-1")

    base = "https://www.mtgtop8.com"
    page = read(f"{base}/event?e={event}&f=ST", f"event_{event}.html")
    names: dict[str, str] = {}
    for deck_id, name in re.findall(
        rf"\?e={event}&d=(\d+)&f=ST[^>]*>([^<]+)</a>", page
    ):
        names.setdefault(deck_id, unescape(name))
    if not names:
        raise ValueError(f"no Standard lists found for event {event}")

    rows = []
    for deck_id, name in list(names.items())[:16]:
        text = read(f"{base}/mtgo?d={deck_id}", f"deck_{deck_id}.txt")
        deck = managym.Decklist(text)
        if deck.issues:
            raise ValueError(f"{deck_id}: {deck.issues[0].message}")
        main: Counter[str] = Counter()
        side: Counter[str] = Counter()
        for entry in deck.entries:
            board = main if entry.section == "main" else side
            board[entry.name] += entry.count
        rows.append(
            dict(
                d=deck_id,
                e=str(event),
                name=name,
                label=label,
                w=weight,
                main=main,
                side=side,
            )
        )
    atomic_json(out / "receipts.json", receipts, overwrite=False)
    atomic_json(out / "sample_census.json", rows, overwrite=False)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    freeze = commands.add_parser("import-sample", help="freeze sample_census.json")
    freeze.add_argument("--source", required=True, type=Path)
    freeze.add_argument("--out", required=True, type=Path)
    capture = commands.add_parser("capture-mtgtop8", help="download one Standard event")
    capture.add_argument("--event", required=True, type=int)
    capture.add_argument("--label", required=True)
    capture.add_argument("--weight", required=True, type=int)
    capture.add_argument("--out", required=True, type=Path)
    args = parser.parse_args()
    if args.command == "capture-mtgtop8":
        capture_event(args.event, args.label, args.weight, args.out)
    else:
        corpus = import_sample(args.source)
        atomic_json(args.out, corpus.model_dump(), overwrite=False)
        print(
            f"{args.out}: {len(corpus.decks)} appearances, "
            f"{len({d.cluster_id for d in corpus.decks})} clusters"
        )


if __name__ == "__main__":
    main()
