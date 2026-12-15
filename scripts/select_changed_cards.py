"""Print the added or edited front-card keys between two commits for coverage --cards."""

import argparse
from itertools import batched
import json
from pathlib import Path
import re
import subprocess

if __package__:
    from . import card_tests
else:
    import card_tests

DATA = card_tests.CARD_ROOT / "data"
# The CSV travels as both one environment entry and one argument on Linux.
MAX_CSV_BYTES = 120_000


def definitions(source: str, contents: bytes) -> dict[str, str]:
    try:
        rows = json.loads(contents.decode("utf-8"))
    except ValueError as error:
        raise ValueError(f"{source}: invalid JSON: {error}") from error
    if not isinstance(rows, list):
        raise ValueError(f"{source}: expected an array of cards")

    cards = {}
    for index, row in enumerate(rows):
        if not isinstance(row, dict):
            raise ValueError(f"{source}[{index}]: expected a card object")
        key = row.get("key")
        # Keys share a single GitHub output line and cannot contain CSV separators.
        if not isinstance(key, str) or not re.fullmatch(r"[a-z0-9]+\.[a-z0-9_]+", key):
            raise ValueError(f"{source}[{index}]: invalid card key {key!r}")
        # Python equality conflates false with 0 and true with 1.
        cards[key] = json.dumps(
            row,
            sort_keys=True,
            separators=(",", ":"),
            ensure_ascii=False,
            allow_nan=False,
        )
    return cards


def select_changed_cards(repo: Path, base: str, head: str) -> list[str]:
    def git(*args: str) -> bytes:
        return subprocess.check_output(["git", *args], cwd=repo)

    def commit(ref: str) -> str:
        return (
            git("rev-parse", "--verify", "--end-of-options", f"{ref}^{{commit}}")
            .decode()
            .strip()
        )

    def read(source: str) -> dict[str, str]:
        return definitions(source, git("show", source))

    base, head = commit(base), commit(head)
    diff = git(
        "diff", "--no-renames", "--name-status", "-z", base, head, "--", str(DATA)
    )
    before: dict[str, str] = {}
    after: dict[str, str] = {}
    for status, filename in batched(diff.decode().split("\0")[:-1], 2):
        path = Path(filename)
        if path.parent != DATA or not card_tests.is_card_set_file(path.name):
            continue
        if status != "A":
            before.update(read(f"{base}:{filename}"))
        if status != "D":
            after.update(read(f"{head}:{filename}"))

    return sorted(key for key, row in after.items() if before.get(key) != row)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("base")
    parser.add_argument("head")
    args = parser.parse_args()
    try:
        cards = select_changed_cards(Path.cwd(), args.base, args.head)
    except (ValueError, subprocess.CalledProcessError) as error:
        parser.error(str(error))

    csv = ",".join(cards)
    if len(csv.encode()) > MAX_CSV_BYTES:
        parser.error(
            f"{len(cards)} changed cards exceed the {MAX_CSV_BYTES:,}-byte limit. "
            "Run the full sweep with gh workflow run ability-coverage-nightly.yml --ref <branch>"
        )
    if cards:
        print(csv)


if __name__ == "__main__":
    main()
