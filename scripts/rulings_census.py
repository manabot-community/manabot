"""Audit Oracle rulings against Scryfall or find related cards offline."""

from __future__ import annotations

import argparse
from collections import Counter, defaultdict
from collections.abc import Iterator
from datetime import date
import gzip
import hashlib
import json
from pathlib import Path
import re
import signal
import subprocess
import sys
from tempfile import TemporaryDirectory

if __package__:
    from .cards.printing_records import Printing, read_printings
    from .external_census import catalog_cards, name_key
else:
    from cards.printing_records import Printing, read_printings
    from external_census import catalog_cards, name_key


ROOT = Path(__file__).resolve().parents[1]
PRINTINGS = Path("managym/cards/src/printings")
FIXTURES = Path("managym/tests/fixtures")
LEDGER = FIXTURES / "oracle_rulings"
BULK_URL = "https://api.scryfall.com/bulk-data/rulings"
SPARSE_LIMIT = 1
PREVENT_WITH_SIDE_EFFECT = {
    "PreventAndAddCounters",
    "PreventAndRemoveCounters",
    "PreventAndMill",
}
QUOTES = str.maketrans("’‘“”", "''\"\"")
TICKETED_TEST = re.compile(
    r'^#\[ignore = "(?:MTG-[0-9]+|[0-9a-f]{6}): [^\n]+"\]\n'
    r"(?:^#\[[^\n]+\]\n)*^(?:pub )?fn (\w+)\(",
    re.M,
)


def json_rows(path: Path):
    opener = gzip.open if path.suffix == ".gz" else open
    with opener(path, "rt", encoding="utf-8") as source:
        for line, text in enumerate(source, 1):
            try:
                row = json.loads(text)
                if not isinstance(row, dict):
                    raise ValueError("expected a JSON object")
            except ValueError as error:
                raise ValueError(f"{path}:{line}: {error}") from error
            yield line, row


def rulings(
    path: Path, card_by_oracle: dict[str, str]
) -> dict[tuple[str, str], tuple[str, str]]:
    by_card = {}
    texts = {}
    for line, row in json_rows(path):
        try:
            oracle_id = row["oracle_id"]
            if row["source"] != "wotc" or oracle_id not in card_by_oracle:
                continue
            published_at = row["published_at"]
            if date.fromisoformat(published_at).isoformat() != published_at:
                raise ValueError(f"noncanonical date {published_at!r}")
            comment = " ".join(row["comment"].translate(QUOTES).split())
            if not comment:
                raise ValueError("empty WotC ruling")
        except (AttributeError, KeyError, TypeError, ValueError) as error:
            raise ValueError(f"{path}:{line}: invalid ruling: {error}") from error
        digest = hashlib.sha256(comment.encode()).hexdigest()[:12]
        if texts.setdefault(digest, comment) != comment:
            raise ValueError(f"{path}:{line}: ruling hash collision {digest}")
        key = (card_by_oracle[oracle_id], digest)
        if key not in by_card or published_at < by_card[key][0]:
            by_card[key] = published_at, comment
    return by_card


def ledger(root: Path):
    rows = {}
    classifications = {}
    fields = {"tested": "test", "out-of-scope": "reason", "needs": "needs"}
    for path in sorted((root / LEDGER).glob("*.jsonl")):
        for line, row in json_rows(path):
            try:
                card, digest = row["card"], row["ruling_hash"]
                if not isinstance(card, str) or not card.startswith(f"{path.stem}."):
                    raise ValueError(f"misplaced ruling for {card}")
                status = row["status"]
                detail = fields[status]
                classification = {
                    key: row[key] for key in ("status", "summary", detail)
                }
                if detail == "needs" and not isinstance(row[detail], list):
                    raise ValueError("needs must be a list")
                if (card, digest) in rows:
                    raise ValueError(f"duplicate ruling {card} {digest}")
                prior = classifications.setdefault(digest, classification)
                if prior["summary"] != row["summary"]:
                    raise ValueError(f"inconsistent summary for ruling {digest}")
                if prior != classification:
                    classifications[digest] = {"summary": row["summary"]}
            except (KeyError, TypeError, ValueError) as error:
                raise ValueError(f"{path}:{line}: {error}") from error
            rows[card, digest] = row
    return rows, classifications


def ignored_tests(root: Path, tests: set[str]) -> set[str]:
    modules = {}
    ignored = set()
    paths = {
        "cards": root / "managym/cards/tests/cards",
        "rules": root / "managym/tests/rules",
    }
    for test in sorted(tests):
        match = re.fullmatch(r"(cards|rules)::(\w+)::(?:\w+::)*(\w+)", test, re.ASCII)
        if not match:
            raise ValueError(f"invalid test reference {test!r}")
        suite, module, name = match.groups()
        key = (suite, module)
        if key not in modules:
            source = paths[suite] / f"{module}.rs"
            # The Rust guard validates references and attributes with syn.
            modules[key] = set(
                TICKETED_TEST.findall(source.read_text(encoding="utf-8"))
            )
        if name in modules[key]:
            ignored.add(test)
    return ignored


def printing_scope(catalog: dict[str, Printing], sets: list[str]) -> set[str]:
    selected_sets = set(sets)
    scope = {
        card
        for card, row in catalog.items()
        if not selected_sets
        or selected_sets.intersection([card.split(".", 1)[0], *row.reprints])
    }
    if not scope:
        raise ValueError(f"no built cards in scope: {', '.join(sets) or 'catalog'}")
    return scope


def zero_ruling_cards(root: Path) -> set[str]:
    none = set()
    for shard in sorted((root / LEDGER).glob("*.none.txt")):
        set_code = shard.name.removesuffix(".none.txt")
        for line, card in enumerate(shard.read_text(encoding="utf-8").splitlines(), 1):
            if not card.startswith(f"{set_code}."):
                raise ValueError(f"{shard}:{line}: misplaced card {card}")
            if card in none:
                raise ValueError(f"{shard}:{line}: duplicate zero-ruling card {card}")
            none.add(card)
    return none


def check(
    root: Path, path: Path, sets: list[str], dump_missing: bool, snapshot: str
) -> bool:
    report = sys.stderr if dump_missing else sys.stdout
    catalog = read_printings(root / PRINTINGS)
    scope = printing_scope(catalog, sets)
    card_by_oracle = {catalog[card].oracle_id: card for card in scope}
    expected = rulings(path, card_by_oracle)
    with_rulings = {card for card, _ in expected}
    expected_none = scope - with_rulings
    rows, classifications = ledger(root)
    none = zero_ruling_cards(root)
    outside_scope = catalog.keys() - scope
    current_none = none - outside_scope
    stale = []
    statuses = Counter()
    tested_rows = []
    slugs = {name_key(card.split(".", 1)[1]) for card in catalog}
    for key, row in sorted(rows.items()):
        card, digest = key
        if card in outside_scope:
            continue
        if key not in expected:
            stale.append(f"{card} {digest}: no such WotC ruling")
            continue
        published_at, _ = expected[key]
        if row.get("published_at") != published_at:
            stale.append(f"{card} {digest}: expected published_at {published_at}")
        status = row["status"]
        statuses[status] += 1
        if status == "tested":
            tested_rows.append(row["test"])
        stale.extend(
            f"{card} {digest}: needs {slug}, now a catalog card"
            for slug in row.get("needs", ())
            if name_key(slug) in slugs
        )
    ignored = ignored_tests(root, set(tested_rows))
    missing = expected.keys() - rows.keys()
    missing_none = expected_none - current_none
    for card in sorted(current_none - expected_none):
        reason = "has WotC rulings" if card in with_rulings else "not a built card"
        stale.append(f"{card}: listed as zero-ruling but {reason}")

    print(f"rulings snapshot: {snapshot}", file=report)
    print(
        f"scope: {', '.join(sets) or 'catalog'} ({len(scope)} cards: "
        f"{len(with_rulings)} with {len(expected)} rulings, {len(expected_none)} with none)",
        file=report,
    )
    ignored_count = sum(test in ignored for test in tested_rows)
    print(
        f"ledger rows: {statuses['tested'] - ignored_count} tested, "
        f"{ignored_count} ignored, "
        f"{statuses['needs']} needs, {statuses['out-of-scope']} out-of-scope",
        file=report,
    )
    existing_tests: dict[str, list[str]] = {}
    if dump_missing:
        by_digest: dict[str, set[str]] = {}
        for (_, digest), row in rows.items():
            if row["status"] == "tested":
                by_digest.setdefault(digest, set()).add(row["test"])
        existing_tests = {digest: sorted(tests) for digest, tests in by_digest.items()}
    print(f"missing rulings: {len(missing)}", file=report)
    for card, digest in sorted(
        missing, key=lambda key: (key[0], expected[key][0], key[1])
    ):
        published_at, comment = expected[card, digest]
        if dump_missing:
            prefill = classifications.get(digest, {})
            hint = (
                {"existing_tests": existing_tests[digest]}
                if "status" not in prefill and digest in existing_tests
                else {}
            )
            print(
                json.dumps(
                    {
                        "card": card,
                        "published_at": published_at,
                        "ruling_hash": digest,
                        **prefill,
                        **hint,
                        "comment": comment,
                    },
                    ensure_ascii=False,
                )
            )
        else:
            print(f"{card} {published_at} {digest}", file=report)
    print(f"missing zero-ruling cards: {len(missing_none)}", file=report)
    for card in sorted(missing_none):
        print(card, file=report)
    print(f"stale rows: {len(stale)}", file=report)
    for issue in stale:
        print(issue, file=report)
    return not (missing or missing_none or stale)


def variant(value: str | dict, tag: str = "") -> str:
    """Card enums encode units as strings, structs by tag and newtypes by key."""
    if isinstance(value, str):
        return value
    if isinstance(value, dict):
        if tag in value:
            if not isinstance(value[tag], str):
                raise ValueError(f"invalid {tag} tag: {value[tag]!r}")
            return value[tag]
        if len(value) == 1:
            return next(iter(value))
    raise ValueError(f"invalid card variant: {value!r}")


def replacement_primitives(effect: str | dict) -> Iterator[str]:
    while (name := variant(effect, "replace")) == "ActiveIf":
        effect = effect["effect"]
    yield f"ReplacementEffect::{name}"
    if name == "ModifyDamage":
        transform = variant(effect["transform"])
        yield f"DamageTransform::{transform}"
        if transform in PREVENT_WITH_SIDE_EFFECT:
            yield "DamageTransform::PreventWithSideEffect"


def static_primitives(ability: str | dict) -> Iterator[str]:
    name = variant(ability, "static")
    yield f"StaticAbility::{name}"
    if name == "Continuous":
        for modification in ability["modifications"]:
            yield f"StaticAbility::Continuous/{variant(modification)}"


def primitives(card: dict) -> Iterator[str]:
    # Walk through all faces and nested programs, including abilities granted
    # by other abilities. Only interpret enum names in their typed slots.
    pending = [card]
    while pending:
        node = pending.pop()
        if isinstance(node, list):
            pending.extend(node)
            continue
        if not isinstance(node, dict):
            continue
        pending.extend(node.values())
        for effect in node.get("replacement_effects", ()):
            yield from replacement_primitives(effect)
        if "Replacement" in node:
            yield from replacement_primitives(node["Replacement"])
        for ability in node.get("statics", ()):
            yield from static_primitives(ability)
        for grant in ("GrantStatic", "GrantStaticIfAbsent"):
            if grant in node:
                yield from static_primitives(node[grant])
        if node.get("effect") == "ApplyContinuous":
            yield f"StaticAbility::Continuous/{variant(node['modification'])}"


def primitive_families(
    root: Path, prefix: str, max_family: int
) -> Iterator[tuple[str, set[str]]]:
    families: dict[str, set[str]] = defaultdict(set)
    for definition in catalog_cards(root):
        card = definition["key"]
        for primitive in primitives(definition):
            if primitive.startswith(prefix):
                families[primitive].add(card)

    def rank(name: str) -> tuple[str, int, str]:
        # DamageTransform, ReplacementEffect, StaticAbility.
        return name.partition("::")[0], len(families[name]), name

    if prefix and not families:
        raise ValueError(f"no primitive starts with: {prefix}")
    for name in sorted(families, key=rank):
        if len(families[name]) <= max_family:
            yield name, families[name]


def transfer(
    root: Path, sets: list[str], prefix: str, max_family: int, as_json: bool
) -> None:
    scope = printing_scope(read_printings(root / PRINTINGS), sets) if sets else None
    none = zero_ruling_cards(root)
    summaries: dict[str, list[str]] = defaultdict(list)
    rows, _ = ledger(root)
    for row in rows.values():
        card = row["card"]
        if card in none:
            raise ValueError(f"{card}: listed as zero-ruling but has WotC rulings")
        summaries[card].append(row["summary"])

    for primitive, members in primitive_families(root, prefix, max_family):
        targets = {}
        cousins = {}
        for card in sorted(members):
            rulings = summaries[card]
            if len(rulings) > SPARSE_LIMIT:
                cousins[card] = rulings
            elif scope is None or card in scope:
                targets[card] = len(rulings)
        if not targets or not cousins:
            continue
        if as_json:
            report = {
                "primitive": primitive,
                "family_size": len(members),
                "targets": targets,
                "cousins": cousins,
            }
            print(json.dumps(report, ensure_ascii=False))
            continue
        sparse = len(members) - len(cousins)
        shown = str(sparse) if sparse == len(targets) else f"{len(targets)} of {sparse}"
        plural = "s" if len(cousins) != 1 else ""
        print(
            f"{primitive} ({len(members)} cards: {shown} sparse, "
            f"{len(cousins)} cousin{plural})"
        )
        print("  targets:")
        for card, count in targets.items():
            label = (
                "none" if card in none else f"{count} ruling{'s' if count != 1 else ''}"
            )
            print(f"    {card} ({label})")
        print("  cousins:")
        for card, rulings in cousins.items():
            print(f"    {card} ({len(rulings)} rulings)")
            for summary in rulings:
                print(f"      - {summary}")


def fetch(directory: Path) -> tuple[Path, str]:
    curl = ["curl", "-fsSL", "--max-time", "60"]
    bulk = json.loads(subprocess.check_output([*curl, BULK_URL]))
    path = directory / "rulings.jsonl.gz"
    subprocess.run([*curl, bulk["jsonl_download_uri"], "-o", str(path)], check=True)
    return path, bulk["updated_at"]


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--set", action="append", default=[], metavar="CODE", type=str.lower
    )
    parser.add_argument(
        "--rulings", type=Path, help="local Scryfall JSONL or JSONL gzip"
    )
    parser.add_argument(
        "--dump-missing", action="store_true", help="write authoring stubs to stdout"
    )
    group = parser.add_argument_group("offline ruling transfer")
    group.add_argument(
        "--transfer", action="store_true", help="find sparse cards with ruled cousins"
    )
    group.add_argument("--primitive", metavar="PREFIX", help="filter primitive names")
    group.add_argument(
        "--max-family", type=int, metavar="N", help="maximum family size (default 25)"
    )
    group.add_argument("--json", action="store_true", help="emit JSON lines by family")
    args = parser.parse_args()
    if args.transfer and (args.rulings or args.dump_missing):
        parser.error("--rulings and --dump-missing cannot be used with --transfer")
    if not args.transfer and (
        args.primitive is not None or args.max_family is not None or args.json
    ):
        parser.error("--primitive, --max-family and --json require --transfer")
    if args.max_family is not None and args.max_family < 1:
        parser.error("--max-family must be positive")
    try:
        if args.transfer:
            transfer(
                ROOT, args.set, args.primitive or "", args.max_family or 25, args.json
            )
            return 0
        if args.rulings is not None:
            return int(
                not check(
                    ROOT, args.rulings, args.set, args.dump_missing, str(args.rulings)
                )
            )
        with TemporaryDirectory() as temporary:
            path, snapshot = fetch(Path(temporary))
            return int(not check(ROOT, path, args.set, args.dump_missing, snapshot))
    except (
        OSError,
        EOFError,
        KeyError,
        ValueError,
        subprocess.CalledProcessError,
    ) as error:
        print(error, file=sys.stderr)
        return 1


if __name__ == "__main__":
    # Exit quietly when a reader such as `head` closes the pipe.
    signal.signal(signal.SIGPIPE, signal.SIG_DFL)
    raise SystemExit(main())
