"""Mine catalogued Cranial Insertion questions and audit the judge Q&A ledger."""

from __future__ import annotations

import argparse
from collections import Counter
from dataclasses import asdict, dataclass
from datetime import date, datetime
import gzip
from html import unescape
from html.parser import HTMLParser
from http.client import IncompleteRead
import json
import math
import os
from pathlib import Path
import re
import signal
import sys
from tempfile import NamedTemporaryFile
import time
from typing import Callable, Iterable
from urllib.error import HTTPError, URLError
from urllib.parse import parse_qs, urlsplit
from urllib.request import Request, urlopen
import zlib

if __package__:
    from .external_census import BASICS, catalog_cards, face_names, name_key
else:
    from external_census import BASICS, catalog_cards, face_names, name_key

SITE = "https://www.cranial-insertion.com"
CR_EFFECTIVE_DATE = date(2026, 11, 6)
CR = (
    f"https://media.wizards.com/{CR_EFFECTIVE_DATE:%Y}/downloads/"
    f"MagicCompRules%20{CR_EFFECTIVE_DATE:%Y%m%d}.txt"
)
ROOT = Path(__file__).resolve().parents[1]
INDEX = ROOT / "managym/tests/fixtures/judge_qa_index.json"
LEDGER = ROOT / "managym/tests/fixtures/judge_qa.jsonl"
SINCE = "2021-01-01"
SETS = ("fdn", "tla", "fra", "hob")
BASIC_NAMES = BASICS | {f"snowcovered{name}" for name in BASICS} | {"wastes"}
FOUNDATIONS_COLUMNS = (4314, 4318)
QUIZ_COLUMNS = (
    3468,
    3548,
    3624,
    3686,
    3742,
    3814,
    3870,
    3912,
    4052,
    4157,
    4249,
    4302,
    4324,
)
# The 2025 season ended with the hiatus on July 14.
ISSUES = {2021: 52, 2022: 52, 2023: 52, 2024: 52, 2025: 28}
ARCHIVE_ROW = re.compile(
    r'<div class="excerpt-category">\s*(\d\d/\d\d/\d{4})\s*</div>'
    r'.*?<h2><a href="/article/([1-9][0-9]*)">(.*?)</h2>',
    re.S,
)


@dataclass(frozen=True)
class Column:
    id: int
    date: str
    title: str

    @property
    def url(self) -> str:
        return f"{SITE}/article/{self.id}"


def archive_columns(source: str, year: int) -> list[Column]:
    columns = [
        Column(
            int(id_),
            datetime.strptime(date, "%m/%d/%Y").date().isoformat(),
            unescape(re.sub(r"<[^>]+>", "", title)).strip(),
        )
        for date, id_, title in ARCHIVE_ROW.findall(source)
    ]
    if (
        len(columns) != ISSUES[year]
        or len({column.id for column in columns}) != len(columns)
        or any(
            not column.title or not column.date.startswith(f"{year}-")
            for column in columns
        )
    ):
        raise ValueError(f"archive {year}: expected {ISSUES[year]} English columns")
    return columns


ANCHOR = re.compile(r'<span\b[^>]*\sid=["\'](q[1-9][0-9]*)["\'][^>]*>', re.I)
ANSWER = re.compile(
    r"<(?:b|strong)\b[^>]*>\s*(?:A\s*:|The answer is)\s*</(?:b|strong)>", re.I
)
NUMBERED_HEADING = re.compile(r"<b>Question #[0-9]+:</b>", re.I)
SEPARATOR = re.compile(r"<hr\b[^>]*>", re.I)
QUIZ_CHOICES = re.compile(r"<blockquote\b[^>]*>(.*?)</blockquote>", re.I | re.S)
RULE = r"[1-9][0-9]{2}\.[1-9][0-9]*[a-z]{0,2}"
CITE = re.compile(rf"(?<![\w.]){RULE}(?!\w|\.\d)")
CR_ENTRY = re.compile(rf"^({RULE})(?:\. | )", re.M)


class Fragment(HTMLParser):
    """Read linked card identities and plain text, ignoring all HTML attributes but links."""

    def __init__(self, source: str) -> None:
        super().__init__()
        self.text: list[str] = []
        self.cards: list[str] = []
        self.link: str | None = None
        self.label: list[str] = []
        self.feed(source)
        self.close()
        if self.link is not None:
            raise ValueError("unclosed autocard link")

    def handle_starttag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        if tag in {"p", "div", "br", "li", "blockquote"}:
            self.text.append(" ")
        props = dict(attrs)
        if tag == "a" and "autocard" in (props.get("class") or "").split():
            self.link = props.get("href") or ""
            self.label = []

    def handle_data(self, data: str) -> None:
        self.text.append(data)
        if self.link is not None:
            self.label.append(data)

    def handle_endtag(self, tag: str) -> None:
        if tag == "a" and self.link is not None:
            query = parse_qs(urlsplit(self.link).query)
            name = query.get("name", ["".join(self.label)])[0].strip()
            if not name:
                raise ValueError("autocard link has neither a name nor a label")
            self.cards.append(name)
            self.link = None


@dataclass(frozen=True)
class Question:
    column: Column
    anchor: str | None
    cards: tuple[str, ...]
    cites: tuple[str, ...]

    @property
    def names(self) -> set[str]:
        return {name_key(card) for card in self.cards} - BASIC_NAMES

    @property
    def url(self) -> str:
        if self.anchor is None:
            raise ValueError(f"{self.column.url}: in-scope question has no permalink")
        return f"{self.column.url}#{self.anchor}"


def questions(column: Column, source: str) -> list[Question]:
    intro, marker, body = source.partition('class="articleTitle"')
    date = datetime.fromisoformat(column.date).strftime("%m/%d/%Y")
    if (
        not marker
        or f"Published on {date}" not in intro
        or 'name="comments"' not in body
    ):
        raise ValueError(f"{column.url}: expected the dated article body")
    body = body.split('name="comments"', 1)[0]
    parts = ANCHOR.split(body)
    blocks: list[tuple[str | None, str]] = list(
        zip(parts[1::2], parts[2::2], strict=True)
    )
    if not blocks:
        numbered = NUMBERED_HEADING.split(body)
        if column.id != 4142 or len(numbered) != 21:
            raise ValueError(f"{column.url}: no question anchors")
        # These 20 questions have visible numbers, but no linkable anchors.
        blocks = [(None, block) for block in numbered[1:]]
    result = []
    previous = parts[0]
    for ordinal, (anchor, block) in enumerate(blocks, 1):
        try:
            if anchor is not None and anchor != f"q{ordinal}":
                raise ValueError(f"expected anchor q{ordinal}")
            # Topsy Turvy deliberately prints every answer before its question.
            if column.id == 3459:
                prompt = SEPARATOR.split(block, maxsplit=1)[0]
                markers = list(ANSWER.finditer(previous))
                answer = previous[markers[-1].end() :] if markers else ""
            elif marker := ANSWER.search(block):
                prompt = block[: marker.start()]
                answer = SEPARATOR.split(block[marker.end() :], maxsplit=1)[0]
            else:
                raise ValueError("missing answer marker")
            if re.match(r"\s*The answer is\.{3}", answer, re.I):
                options = QUIZ_CHOICES.search(answer)
                if options is None:
                    raise ValueError("missing quiz answer choices")
                prompt += options[1]
                answer = answer[options.end() :]
            prompt, answer = Fragment(prompt), Fragment(answer)
            if not "".join(answer.text).strip():
                raise ValueError("empty answer")
            result.append(
                Question(
                    column,
                    anchor,
                    tuple(dict.fromkeys(prompt.cards)),
                    tuple(dict.fromkeys(CITE.findall("".join(answer.text)))),
                )
            )
        except ValueError as error:
            label = f"#{anchor}" if anchor else f" question {ordinal}"
            raise ValueError(f"{column.url}{label}: {error}") from error
        previous = block
    return result


def parse_rules(source: str) -> set[str]:
    effective = (
        f"{CR_EFFECTIVE_DATE:%B} {CR_EFFECTIVE_DATE.day}, {CR_EFFECTIVE_DATE:%Y}"
    )
    rules = set(CR_ENTRY.findall(source))
    if f"These rules are effective as of {effective}." not in source or not rules:
        raise ValueError(f"expected the {CR_EFFECTIVE_DATE} Comprehensive Rules")
    return rules


def default_cache_dir() -> Path:
    return (
        Path(os.environ.get("XDG_CACHE_HOME") or Path.home() / ".cache")
        / "managym/judge_qa"
    )


def write_atomic(path: Path, content: bytes) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    with NamedTemporaryFile(dir=path.parent, delete=False) as pending:
        temporary = Path(pending.name)
        try:
            pending.write(content)
            pending.close()
            temporary.replace(path)
        finally:
            temporary.unlink(missing_ok=True)


def write_index(columns: Iterable[dict], rules: set[str]) -> None:
    def compact(value: object) -> str:
        return json.dumps(value, ensure_ascii=False, separators=(",", ":"))

    column_lines = ",\n".join(f"    {compact(column)}" for column in columns)
    index = (
        "{\n"
        f'  "cr_effective_date": "{CR_EFFECTIVE_DATE}",\n'
        f'  "cr_rules": {compact(sorted(rules))},\n'
        f'  "columns": [\n{column_lines}\n  ]\n'
        "}\n"
    )
    write_atomic(INDEX, index.encode("utf-8"))


def fetch(cache_dir: Path, *, delay: float, timeout: float, retries: int) -> None:
    last_request = None

    def cached[T](url: str, path: Path, parse: Callable[[str], T]) -> T:
        nonlocal last_request
        try:
            return parse(path.read_text(encoding="utf-8-sig"))
        except (OSError, ValueError):
            pass

        request = Request(
            url,
            headers={
                "User-Agent": "Mozilla/5.0 (compatible; mtg-rules-study/1.0)",
                "Accept-Encoding": "gzip",
            },
        )
        backoff = 2
        for attempt in range(retries + 1):
            if delay and last_request is not None:
                time.sleep(max(0, delay - (time.monotonic() - last_request)))
            last_request = time.monotonic()
            try:
                with urlopen(request, timeout=timeout) as response:
                    content = response.read()
                    if response.headers.get("Content-Encoding", "").lower() == "gzip":
                        content = gzip.decompress(content)
                result = parse(content.decode("utf-8-sig"))
            except HTTPError as error:
                error.close()
                transient = error.code in (408, 429) or 500 <= error.code < 600
                if not transient or attempt == retries:
                    raise OSError(f"{url}: {error}") from error
            except (
                URLError,
                ConnectionError,
                TimeoutError,
                IncompleteRead,
                EOFError,
                gzip.BadGzipFile,
                zlib.error,
                ValueError,
            ) as error:
                if attempt == retries:
                    raise OSError(f"{url}: {error}") from error
            else:
                write_atomic(path, content)
                return result
            if delay:
                time.sleep(backoff)
                backoff = min(30, backoff * 2)

    rules = cached(
        CR, cache_dir / f"MagicCompRules_{CR_EFFECTIVE_DATE:%Y%m%d}.txt", parse_rules
    )
    archive = cache_dir / "cranial_insertion"
    records = {}
    for year in ISSUES:
        filename = "archive.html" if year == 2025 else f"archive_{year}.html"
        url = f"{SITE}/archive?year={year}"
        columns = cached(
            url, archive / filename, lambda source: archive_columns(source, year)
        )
        for column in columns:
            if column.id in records:
                raise ValueError(
                    f"{url}: duplicate column ID {column.id} across archive years"
                )
            entries = cached(
                column.url,
                archive / f"article_{column.id}.html",
                lambda source: questions(column, source),
            )
            records[column.id] = {
                **asdict(column),
                "questions": [
                    {"anchor": q.anchor, "cards": q.cards, "cites": q.cites}
                    for q in entries
                ],
            }
        print(f"cached {year}: {len(columns)} columns", flush=True)
    write_index(records.values(), rules)
    print(f"wrote {INDEX}: {len(records)} columns")


def index_questions(column: Column, entries: list[dict]) -> list[Question]:
    if not isinstance(entries, list) or not entries:
        raise ValueError(f"column {column.id} has no questions")
    unanchored = (
        column.id == 4142 and len(entries) == 20 and entries[0]["anchor"] is None
    )
    result = []
    for ordinal, entry in enumerate(entries, 1):
        anchor = entry["anchor"]
        cards, cites = entry["cards"], entry["cites"]
        if anchor != (None if unanchored else f"q{ordinal}") or not all(
            isinstance(values, list) and all(isinstance(value, str) for value in values)
            for values in (cards, cites)
        ):
            raise ValueError(f"invalid question {ordinal} in column {column.id}")
        result.append(Question(column, anchor, tuple(cards), tuple(cites)))
    return result


def load_index() -> tuple[list[Column], list[Question], set[str]]:
    columns = []
    scanned = []
    try:
        data = json.loads(INDEX.read_text(encoding="utf-8"))
        if data["cr_effective_date"] != CR_EFFECTIVE_DATE.isoformat():
            raise ValueError(f"expected the {CR_EFFECTIVE_DATE} Comprehensive Rules")
        rules = data["cr_rules"]
        if (
            not isinstance(rules, list)
            or not rules
            or not all(isinstance(rule, str) and CITE.fullmatch(rule) for rule in rules)
        ):
            raise ValueError("invalid CR rules")
        years: Counter[int] = Counter()
        ids = set()
        for record in data["columns"]:
            column = Column(record["id"], record["date"], record["title"])
            if (
                type(column.id) is not int
                or column.id <= 0
                or column.id in ids
                or not isinstance(column.title, str)
                or not column.title
            ):
                raise ValueError(f"invalid or duplicate column {column.id}")
            ids.add(column.id)
            published = date.fromisoformat(column.date)
            if published.isoformat() != column.date:
                raise ValueError(f"invalid date for column {column.id}")
            years[published.year] += 1
            entries = index_questions(column, record["questions"])
            if column.date >= SINCE:
                columns.append(column)
                scanned.extend(entries)
        if years != ISSUES:
            raise ValueError(f"expected archive counts {ISSUES}, got {dict(years)}")
    except (OSError, ValueError, KeyError, TypeError) as error:
        raise ValueError(f"stale index ({error}); run fetch") from error
    return columns, scanned, set(rules)


def catalog_names(root: Path) -> dict[str, str]:
    """Extend XMage's face names with the archive's inset and combined links."""
    names = {}
    for row in catalog_cards(root):
        front, key = row["name"], row["key"]
        for face in face_names(row):
            names[face] = key
        if (printed := name_key(front)) not in BASIC_NAMES:
            names[printed] = key
        if back := row.get("back_face"):
            names[name_key(f"{front} // {back['name']}")] = key
        if inset := row.get("inset"):
            if "Split" in inset:
                for half in inset["Split"].values():
                    names[name_key(half["name"])] = key
            else:
                (spell,) = inset.values()
                names[name_key(spell["name"])] = key
                names[name_key(f"{front} // {spell['name']}")] = key
    return names


def classify(
    scanned: list[Question], catalog: dict[str, str]
) -> tuple[dict[str, Question], set[str]]:
    """Index candidates by permalink and mark the subset that needs ledger rows."""
    candidates = {}
    required = set()
    for question in scanned:
        column = question.column.id
        names = question.names
        foundations = column in FOUNDATIONS_COLUMNS
        if not foundations and any(name not in catalog for name in names):
            continue
        if (
            foundations
            or column in QUIZ_COLUMNS
            or any(catalog[name].partition(".")[0] in SETS for name in names)
        ):
            required.add(question.url)
        elif not question.anchor or not names:
            continue
        candidates[question.url] = question
    return candidates, required


def ignored_witnesses(rows: list[dict]) -> dict[str, str]:
    modules = {"rules": "tests/rules", "cards": "cards/tests/cards"}
    sources = {}
    reasons = {}
    for path in sorted({row["test"] for row in rows if row["status"] == "tested"}):
        suite, *names = path.split("::")
        if (
            suite not in modules
            or len(names) < 2
            or not all(re.fullmatch(r"[a-z][a-z0-9_]*", name) for name in names)
        ):
            raise ValueError(f"invalid witness path {path}")
        module, function = names[0], names[-1]
        file = ROOT / "managym" / modules[suite] / f"{module}.rs"
        if file not in sources:
            sources[file] = file.read_text(encoding="utf-8")
        attributes = re.search(
            rf"^((?:[ \t]*#\[[^\n]+\]\s*\n)+)[ \t]*fn {function}\b", sources[file], re.M
        )
        if attributes and (
            ignored := re.search(
                r'^[ \t]*#\[ignore\s*=\s*"(.+)"\]', attributes[1], re.M
            )
        ):
            reasons[path] = ignored[1]
    return reasons


def ledger() -> dict[str, dict]:
    rows: dict[str, dict] = {}
    for number, line in enumerate(LEDGER.read_text(encoding="utf-8").splitlines(), 1):
        try:
            row = json.loads(line)
            url = row["url"]
        except (ValueError, KeyError, TypeError) as error:
            raise ValueError(
                f"{LEDGER}:{number}: unreadable ledger row: {error!r}"
            ) from error
        if url in rows:
            raise ValueError(f"{LEDGER}:{number}: duplicate ledger URL {url}")
        rows[url] = row
    return rows


def check(
    columns: list[Column],
    scanned: list[Question],
    catalog: dict[str, str],
    current_rules: set[str],
) -> bool:
    candidates, required = classify(scanned, catalog)
    rows = ledger()
    stale = []
    anchors = {question.url for question in scanned if question.anchor}
    for url, row in rows.items():
        if url not in anchors:
            stale.append(f"{url}: no such question anchor in the archive window")
        elif url not in candidates:
            stale.append(f"{url}: no longer belongs to the census")
        else:
            question = candidates[url]
            if row["date"] != question.column.date:
                stale.append(f"{url}: expected publication date {question.column.date}")
            if tuple(row.get("cites", ())) != question.cites:
                stale.append(f"{url}: expected answer citations {list(question.cites)}")
        if "rule" in row and row["rule"] not in current_rules:
            stale.append(f"{url}: not a current CR subrule: {row['rule']}")
        stale.extend(
            f"{url}: needs {slug}, now a catalog card"
            for slug in row.get("needs", ())
            if name_key(slug) in catalog
        )

    missing = required - rows.keys()
    covered = [row for url, row in rows.items() if url in candidates]

    def by_status(counts: Counter[str]) -> str:
        return (
            f"tested {counts['tested']}, blocked {counts['needs']}, "
            f"out-of-scope {counts['out-of-scope']}"
        )

    statuses = Counter(rows[url]["status"] for url in required & rows.keys())
    ignored = ignored_witnesses(covered)
    print(f"index: {len(columns)} columns ({len(scanned)} questions) since {SINCE}")
    print(f"required: {len(required)} ({by_status(statuses)})")
    unmined = len(candidates) - len(covered)
    print(f"candidates: {len(candidates)}, rows {len(covered)} ({unmined} unmined)")
    overlays = {
        key: Counter(row["status"] for row in covered if key in row)
        for key in ("superseded", "disagreement")
    }
    print(
        "overlays: "
        + ", ".join(f"{key} {sum(counts.values())}" for key, counts in overlays.items())
        + f", ignored divergences {len(ignored)}"
    )
    for key, counts in overlays.items():
        if counts:
            print(f"{key}: {by_status(counts)}")
    for path, reason in ignored.items():
        print(f"{path}: {reason}")
    print(f"missing ledger rows: {len(missing)}")
    for url in sorted(missing):
        print(url)
    print(f"stale ledger rows: {len(stale)}")
    for message in stale:
        print(message)
    return not missing and not stale


def mine(
    scanned: list[Question], catalog: dict[str, str], args: argparse.Namespace
) -> None:
    candidates, _ = classify(scanned, catalog)
    mined = ledger() if args.unmined else {}
    cards = set()
    for name in args.card:
        if not (key := catalog.get(name_key(name))):
            raise ValueError(f"no built card named: {name}")
        cards.add(key)
    prefixes = tuple(f"{code}." for code in args.set)
    for prefix in prefixes:
        if not any(key.startswith(prefix) for key in catalog.values()):
            raise ValueError(f"no built card first printed in: {prefix[:-1]}")
    for url, question in candidates.items():
        if url in mined:
            continue
        if cards or prefixes:
            linked = {catalog.get(name, name) for name in question.names}
            if cards and cards.isdisjoint(linked):
                continue
            if prefixes and not any(key.startswith(prefixes) for key in linked):
                continue
        row = {
            "url": url,
            "date": question.column.date,
            "title": question.column.title,
            "cards": question.cards,
            "cites": question.cites,
        }
        print(json.dumps(row, ensure_ascii=False))


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command")
    downloader = commands.add_parser("fetch")
    downloader.add_argument("--delay", type=float, default=1.5)
    downloader.add_argument("--cache-dir", type=Path)
    downloader.add_argument("--timeout", type=float, default=60)
    downloader.add_argument("--retries", type=int, default=3)
    mining = commands.add_parser("mine")
    mining.add_argument("--unmined", action="store_true")
    mining.add_argument(
        "--set",
        action="append",
        default=[],
        type=str.lower,
        metavar="CODE",
        help="set of a linked card's first printing",
    )
    mining.add_argument(
        "--card", action="append", default=[], metavar="NAME", help="linked card name"
    )
    commands.add_parser("check")
    args = parser.parse_args()
    try:
        if args.command == "fetch":
            if not math.isfinite(args.delay) or args.delay < 0:
                parser.error("--delay must be finite and nonnegative")
            if not math.isfinite(args.timeout) or args.timeout <= 0:
                parser.error("--timeout must be finite and positive")
            if args.retries < 0:
                parser.error("--retries must be nonnegative")
            fetch(
                args.cache_dir or default_cache_dir(),
                delay=args.delay,
                timeout=args.timeout,
                retries=args.retries,
            )
            return 0
        columns, scanned, current_rules = load_index()
        catalog = catalog_names(ROOT)
        if args.command == "mine":
            # Exit quietly when a reader such as `head` closes the pipe.
            signal.signal(signal.SIGPIPE, signal.SIG_DFL)
            mine(scanned, catalog, args)
            return 0
        return int(not check(columns, scanned, catalog, current_rules))
    except (OSError, ValueError, KeyError) as error:
        print(error, file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
