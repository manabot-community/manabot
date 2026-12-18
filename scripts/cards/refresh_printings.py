"""Refresh Oracle IDs, set membership, and uncollated boosters from Scryfall.

If the native catalog disagrees with managym/cards/data, refresh stops
and prints the extension rebuild command. Pass a local
Default Cards .jsonl.gz path, or omit it to reuse or download
.cache/scryfall/default-cards.jsonl.gz automatically. Join the authored
printing by Scryfall ID, then collect the sets and booster pools of all
printings with the same Oracle ID. Uncollated booster pools combine Scryfall's
booster flags with their indexed bonus sheets. Collated sets get their booster
membership directly from the collation files.
"""

import argparse
from collections import defaultdict
from collections.abc import Iterable
import json
from pathlib import Path
import subprocess
import sys
from tempfile import NamedTemporaryFile

REPO_ROOT = Path(__file__).resolve().parents[2]

if __package__:
    from ..card_tests import CARD_ROOT, is_card_set_file
    from . import limited_sheets
    from .printing_records import (
        ORACLE_ID,
        PRINTINGS_DIR,
        SET_CODE,
        write_printing_rows,
    )
else:
    sys.path.insert(0, str(REPO_ROOT))
    import limited_sheets
    from printing_records import ORACLE_ID, PRINTINGS_DIR, SET_CODE, write_printing_rows

    from scripts.card_tests import CARD_ROOT, is_card_set_file

DEFAULT_BULK_URL = "https://api.scryfall.com/bulk-data/default-cards"
DEFAULT_BULK_CACHE = REPO_ROOT / ".cache/scryfall/default-cards.jsonl.gz"
CARDS_DATA_DIR = REPO_ROOT / CARD_ROOT / "data"
REBUILD_EXTENSION_CMD = "uv run python scripts/build_managym_extension.py"


def fetch_default_cards(destination: Path = DEFAULT_BULK_CACHE) -> Path:
    destination.parent.mkdir(parents=True, exist_ok=True)
    bulk = json.loads(
        subprocess.check_output(
            [
                "curl",
                "-fsSL",
                "--connect-timeout",
                "15",
                "--max-time",
                "60",
                DEFAULT_BULK_URL,
            ]
        )
    )
    url = bulk["jsonl_download_uri"]
    with NamedTemporaryFile(
        dir=destination.parent, prefix="default-cards-", suffix=".tmp", delete=False
    ) as staged:
        staged_path = Path(staged.name)
    try:
        subprocess.run(
            [
                "curl",
                "-fsSL",
                "--connect-timeout",
                "15",
                "--max-time",
                "300",
                url,
                "-o",
                str(staged_path),
            ],
            check=True,
        )
        staged_path.replace(destination)
    except BaseException:
        staged_path.unlink(missing_ok=True)
        raise
    return destination


def resolve_bulk(
    bulk: Path | None,
    *,
    refresh_cache: bool = False,
    cache: Path = DEFAULT_BULK_CACHE,
) -> Path:
    if bulk is not None:
        return bulk
    if not refresh_cache and cache.is_file():
        return cache
    return fetch_default_cards(cache)


def authored_scryfall_ids() -> dict[str, str]:
    ids = {}
    for path in sorted(CARDS_DATA_DIR.glob("*.json")):
        if not is_card_set_file(path.name):
            continue
        try:
            cards = json.loads(path.read_text(encoding="utf-8"))
        except (OSError, ValueError) as error:
            raise ValueError(f"{path}: {error}") from error
        if not isinstance(cards, list):
            raise ValueError(f"{path}: expected a list of cards")
        for index, card in enumerate(cards):
            if not isinstance(card, dict) or not isinstance(card.get("key"), str):
                raise ValueError(f"{path}: invalid card key at index {index}")
            if not isinstance(card.get("scryfall_id"), str):
                raise ValueError(f"{path}: invalid scryfall_id for {card['key']}")
            ids[card["key"]] = card["scryfall_id"]
    if not ids:
        raise ValueError(f"No authored cards in {CARDS_DATA_DIR}")
    return ids


def compiled_scryfall_ids(definitions: Iterable[dict]) -> dict[str, str]:
    return {
        row["key"]: row["scryfall_id"]
        for row in definitions
        if row["kind"] == "card" and not row["fixture"] and row["key"] is not None
    }


def world_scryfall_ids() -> dict[str, str]:
    try:
        import managym
    except ImportError as error:
        raise ValueError(f"Cannot load managym. Run {REBUILD_EXTENSION_CMD}") from error

    native = compiled_scryfall_ids(managym.content_pool("world")["definitions"])
    authored = authored_scryfall_ids()
    missing = sorted(authored.keys() - native.keys())
    extra = sorted(native.keys() - authored.keys())
    changed = [
        f"{key} (authored {authored[key]}, native {native[key]})"
        for key in sorted(authored.keys() & native.keys())
        if authored[key] != native[key]
    ]
    problems = [
        f"{label} ({len(items)}): {', '.join(items[:10])}"
        for label, items in (
            ("Missing from native catalog", missing),
            ("Extra in native catalog", extra),
            ("Changed scryfall_id", changed),
        )
        if items
    ]
    if problems:
        detail = "\n".join(problems)
        raise ValueError(
            f"Stale native catalog.\n{detail}\nRun {REBUILD_EXTENSION_CMD}"
        )
    return native


def refresh(
    bulk: Path | None,
    *,
    refresh_cache: bool = False,
    collation_dir: Path = limited_sheets.COLLATION_DIR,
    out_dir: Path = PRINTINGS_DIR,
    definitions: Iterable[dict] | None = None,
) -> None:
    ids = (
        world_scryfall_ids()
        if definitions is None
        else compiled_scryfall_ids(definitions)
    )
    rows = {}
    for key, printing in ids.items():
        if printing in rows:
            raise ValueError(
                f"Duplicate scryfall_id {printing}: {rows[printing]}, {key}"
            )
        rows[printing] = key

    bulk = resolve_bulk(bulk, refresh_cache=refresh_cache)
    oracle_by_key: dict[str, str] = {}
    sets_by_oracle: dict[str, set[str]] = defaultdict(set)
    boosters_by_oracle: dict[str, set[str]] = defaultdict(set)
    indexed_sets: set[str] = set()
    collated = set(limited_sheets.collated_sets(collation_dir))
    indexed_sheets = [
        sheet
        for sheet in limited_sheets.SHEETS
        if sheet.indexed_in_boosters and sheet.host not in collated
    ]
    by_code = limited_sheets.sheets_by_code(indexed_sheets)
    found = set()
    for card in limited_sheets.printings(bulk):
        oracle = card.get("oracle_id")
        if oracle is None:
            continue
        set_code = card["set"]
        printing = card["id"]
        sets_by_oracle[oracle].add(set_code)
        if (key := rows.get(printing)) is not None:
            oracle_by_key[key] = oracle
        if set_code not in collated and limited_sheets.main_booster(card):
            boosters_by_oracle[oracle].add(set_code)
            indexed_sets.add(set_code)
        if set_code in by_code:
            matches = [sheet for sheet in by_code[set_code] if sheet.contains(card)]
            if len(matches) > 1:
                raise ValueError(
                    f"Duplicate bonus sheet selector for {set_code} printing {printing}"
                )
            for sheet in matches:
                boosters_by_oracle[oracle].add(sheet.host)
                found.add(sheet)

    if missing := sorted(set(rows.values()) - oracle_by_key.keys()):
        raise ValueError(f"No Oracle ID in {bulk.name} for {', '.join(missing)}")
    if missing_sheets := sorted(sheet.slug for sheet in set(indexed_sheets) - found):
        raise ValueError(
            f"Missing bonus sheet printings in {bulk.name}: {missing_sheets}"
        )
    if missing_hosts := sorted({sheet.host for sheet in indexed_sheets} - indexed_sets):
        raise ValueError(
            f"Bonus sheets have no indexed host in {bulk.name}: {missing_hosts}"
        )

    if len(set(oracle_by_key.values())) != len(oracle_by_key):
        raise ValueError(
            f"Duplicate Oracle IDs in the admitted catalog from {bulk.name}"
        )

    by_set: dict[str, dict[str, str]] = defaultdict(dict)
    for key, oracle in sorted(oracle_by_key.items()):
        authored_set, _, name = key.partition(".")
        sets = sets_by_oracle[oracle]
        boosters = boosters_by_oracle.get(oracle, set())
        if (
            not name
            or not ORACLE_ID.fullmatch(oracle)
            or not all(map(SET_CODE.fullmatch, sets | boosters))
        ):
            raise ValueError(f"{key}: invalid printing record in {bulk.name}")
        if authored_set not in sets:
            raise ValueError(f"{key} has no Scryfall printing in {authored_set}")
        reprint_codes = " ".join(sorted(sets - {authored_set})) or "-"
        booster_codes = " ".join(sorted(boosters)) or "-"
        by_set[authored_set][key] = f"{key}\t{oracle}\t{reprint_codes}\t{booster_codes}"

    out_dir.mkdir(parents=True, exist_ok=True)
    sources = {}
    for code, records in by_set.items():
        filename = f"{code}.tsv"
        write_printing_rows(
            out_dir / filename, records, lambda line: line.partition("\t")[0]
        )
        include = f'    ("{code}", include_str!("{filename}")),'
        sources[include] = include
    write_printing_rows(
        out_dir / "sources.rs",
        sources,
        header="// Generated by scripts/cards/refresh_printings.py.\n"
        "pub(super) const SOURCES: &[(&str, &str)] = &[\n",
        footer="];\n",
    )
    for path in out_dir.glob("*.tsv"):
        if path.stem not in by_set:
            path.unlink()


def main(argv: list[str] | None = None) -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "bulk",
        nargs="?",
        type=Path,
        help="Scryfall Default Cards .jsonl.gz (defaults to .cache/scryfall/default-cards.jsonl.gz, downloading when absent)",
    )
    parser.add_argument(
        "--refresh-cache",
        action="store_true",
        help="Re-download Scryfall Default Cards into the local cache",
    )
    args = parser.parse_args(argv)
    refresh(args.bulk, refresh_cache=args.refresh_cache)


if __name__ == "__main__":
    main()
