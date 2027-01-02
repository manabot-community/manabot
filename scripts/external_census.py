"""Check pinned XMage and Forge test methods against the external rules ledger."""

from __future__ import annotations

from collections import Counter
from collections.abc import Iterator
from dataclasses import dataclass, field
import fcntl
import json
from pathlib import Path
import re
import subprocess
import sys
from tempfile import TemporaryDirectory
import unicodedata

if __package__:
    from .card_tests import CARD_ROOT, card_sets
else:
    from card_tests import CARD_ROOT, card_sets


LEDGER = Path("managym/tests/fixtures/external_scenarios.jsonl")
CR_LEDGER = LEDGER.with_name("cr_examples.jsonl")
BASICS = {"plains", "island", "swamp", "mountain", "forest"}

# Files selected for their rules interactions, independent of the test class name.
XMAGE_SUITES = (
    "cards/abilities/keywords/DisturbTest.java",
    "cards/abilities/keywords/EarthbendTest.java",
    "cards/abilities/keywords/PrepareTest.java",
    "cards/cost/omen/OmenCardsTest.java",
    "cards/mana/WaterbendTest.java",
    "cards/planeswalker/EmpowerJaceEffectTest.java",
    "cards/replacement/ShieldCounterTest.java",
)
FORGE_SUITES = (
    "game/combat/CombatExplainerTest.java",
    "game/mana/ManaRefundServiceTest.java",
    "game/spellability/BeamMeUpTest.java",
    "game/spellability/GrantedCastTest.java",
    "game/trigger/SimultaneousEntryTriggerTest.java",
    "gamesimulationtests/ReplacementHandlerTest.java",
    "gamesimulationtests/comprehensiverules/ComprehensiveRulesSection104.java",
    "gamesimulationtests/priority/CancelledCastDuringResolutionTest.java",
    "gamesimulationtests/priority/CastDuringResolutionPriorityTest.java",
    "gamesimulationtests/priority/CopyOrderOnStackTest.java",
    "gamesimulationtests/priority/EndTurnCleanupPriorityTest.java",
    "gamesimulationtests/priority/TurnBasedActionCastPriorityTest.java",
    "gamesimulationtests/priority/UntapStepCastTest.java",
    "gamesimulationtests/util/PerfPatchFollowUpRulesTest.java",
    "gamesimulationtests/util/PerfPatchRulesTest.java",
)

JAVA_TOKEN = re.compile(
    r'"(?:\\.|[^"\\])*"|\'(?:\\.|[^\'\\])*\'|//[^\n]*|/\*[\s\S]*?\*/'
)
JAVA_TEST = re.compile(r"(?m)^\s*@(?:[\w.]+\.)?Test\b")
JAVA_METHOD = re.compile(
    r"(?:\s*\([^()]*\))?(?:\s*@\w+(?:\([^()]*\))?)*"
    r"\s+(?:(?:public|protected|private|static|final)\s+)*void\s+(\w+)\s*\("
)

SourceTest = tuple[str, str, str]


@dataclass(frozen=True)
class Upstream:
    engine: str
    url: str
    pin: str
    directory: str
    suites: tuple[str, ...]
    extra_paths: tuple[str, ...] = ()

    @property
    def checkout_paths(self) -> tuple[str, ...]:
        return (self.directory, *self.extra_paths)


XMAGE = Upstream(
    "xmage",
    "https://github.com/magefree/mage.git",
    "2fa03deedc0950efa2a41563ea01c86823962524",
    "Mage.Tests/src/test/java/org/mage/test",
    XMAGE_SUITES,
)
FORGE = Upstream(
    "forge",
    "https://github.com/Card-Forge/forge.git",
    "068513f95dba4820cd02d9c7c96581559f364fda",
    "forge-gui-desktop/src/test/java/forge",
    FORGE_SUITES,
    ("forge-game",),
)


def name_key(name: str) -> str:
    return re.sub(r"[^a-z0-9]", "", unicodedata.normalize("NFKD", name).casefold())


def catalog_cards(root: Path) -> Iterator[dict]:
    cards = root / CARD_ROOT
    for card_set in card_sets(cards):
        yield from json.loads((cards / "data" / f"{card_set}.json").read_text("utf-8"))


def face_names(row: dict) -> Iterator[str]:
    front = name_key(row["key"].partition(".")[2])
    if front not in BASICS:
        yield front
    if back := row.get("back_face"):
        yield name_key(back["name"])


def catalog_faces(root: Path) -> dict[str, str]:
    """Map each normalized non-basic face name to its set-qualified catalog key."""
    return {name: row["key"] for row in catalog_cards(root) for name in face_names(row)}


def git(path: Path, *args: str) -> str:
    return subprocess.check_output(("git", "-C", str(path), *args), text=True).strip()


def checkout(cache: Path, upstream: Upstream) -> Path:
    cache.mkdir(parents=True, exist_ok=True)
    with (cache / f".{upstream.engine}.lock").open("a") as lock:
        # Keep pin checks and sparse updates out of another invocation's writes.
        fcntl.flock(lock, fcntl.LOCK_EX)
        return prepare_checkout(cache / upstream.engine, upstream)


def prepare_checkout(path: Path, upstream: Upstream) -> Path:
    if not path.exists():
        with TemporaryDirectory(dir=path.parent) as temporary:
            staging = Path(temporary) / upstream.engine
            staging.mkdir()
            git(staging, "init", "-q")
            git(staging, "remote", "add", "origin", upstream.url)
            git(staging, "sparse-checkout", "set", *upstream.checkout_paths)
            git(
                staging,
                "fetch",
                "--depth=1",
                "--filter=blob:none",
                "origin",
                upstream.pin,
            )
            git(
                staging,
                "-c",
                "advice.detachedHead=false",
                "checkout",
                "--detach",
                "FETCH_HEAD",
            )
            staging.rename(path)
    if git(path, "rev-parse", "HEAD") != upstream.pin:
        raise ValueError(f"{path} must be at {upstream.pin}; delete it to fetch again")
    if git(
        path,
        "status",
        "--porcelain",
        "--untracked-files=no",
        "--",
        *upstream.checkout_paths,
    ):
        raise ValueError(f"{path} has modified test sources; delete it to fetch again")
    configured = git(path, "sparse-checkout", "list").splitlines()
    missing = [entry for entry in upstream.checkout_paths if entry not in configured]
    if missing:
        git(path, "sparse-checkout", "add", *missing)
    return path


def java_tests(source: str, path: str) -> set[str]:
    # Mask comments and literals so examples inside them cannot become tests.
    code = JAVA_TOKEN.sub(lambda match: " " + "\n" * match[0].count("\n"), source)
    tests = set()
    for annotation in JAVA_TEST.finditer(code):
        method = JAVA_METHOD.match(code, annotation.end())
        if method is None:
            line = code.count("\n", 0, annotation.start()) + 1
            raise ValueError(f"{path}:{line}: cannot read method after @Test")
        if method[1] in tests:
            raise ValueError(
                f"{path}: overloaded tests cannot be identified by method name"
            )
        tests.add(method[1])
    return tests


@dataclass
class Checkout:
    root: Path
    methods: dict[str, set[str]] = field(default_factory=dict)

    def tests(self, path: str) -> set[str]:
        if path not in self.methods:
            source = self.root / path
            self.methods[path] = (
                java_tests(source.read_text(encoding="utf-8"), path)
                if source.is_file()
                else set()
            )
        return self.methods[path]


def census(
    root: Path, faces: dict[str, str]
) -> tuple[set[SourceTest], dict[str, str], dict[str, Checkout]]:
    tests = set()
    subjects = {}
    checkouts = {}
    for upstream in (XMAGE, FORGE):
        local = checkouts[upstream.engine] = Checkout(
            checkout(root / ".cache/external", upstream)
        )
        files = {f"{upstream.directory}/{path}" for path in upstream.suites}
        if upstream == XMAGE:
            paths = git(
                local.root,
                "ls-tree",
                "-r",
                "--name-only",
                "HEAD",
                "--",
                upstream.directory,
            )
            for path in paths.splitlines():
                stem = Path(path).stem
                if path.endswith("Test.java") and (
                    owner := faces.get(name_key(stem[:-4]))
                ):
                    files.add(path)
                    subjects[path] = owner
        for path in sorted(files):
            methods = local.tests(path)
            if not methods:
                raise ValueError(f"{path}: no @Test methods in a covered file")
            tests.update((upstream.engine, path, method) for method in methods)
    return tests, subjects, checkouts


def ledger_rows(path: Path) -> Iterator[dict]:
    with path.open(encoding="utf-8") as lines:
        for number, line in enumerate(lines, 1):
            try:
                yield json.loads(line)
            except json.JSONDecodeError as error:
                raise ValueError(f"{path}:{number}: {error}") from error


def definition_identifiers(value: object) -> Iterator[str]:
    if isinstance(value, dict):
        for key, child in value.items():
            if key not in {"key", "name"}:
                yield key
                yield from definition_identifiers(child)
    elif isinstance(value, list):
        for child in value:
            yield from definition_identifiers(child)
    elif isinstance(value, str) and re.fullmatch(r"[A-Z][a-zA-Z0-9]*", value):
        yield value


def catalog_identifiers(root: Path) -> dict[str, str]:
    """Report the first file using each identifier, including tokens and emblems."""
    identifiers = {}
    for path in sorted((root / CARD_ROOT / "data").glob("*.json")):
        for identifier in definition_identifiers(json.loads(path.read_text("utf-8"))):
            identifiers.setdefault(name_key(identifier), path.name)
    return identifiers


def stale_needs(
    row: dict, label: str, faces: dict[str, str], identifiers: dict[str, str]
) -> Iterator[str]:
    for slug in row.get("needs", ()):
        key = name_key(slug)
        if key in faces:
            yield f"{label}: needs {slug}, now a catalog card"
        elif source := identifiers.get(key):
            yield f"{label}: needs {slug}, now used by {source}"


def check(root: Path) -> bool:
    faces = catalog_faces(root)
    identifiers = catalog_identifiers(root)
    owners = set(faces.values())
    if not owners:
        raise ValueError(f"{root / CARD_ROOT}: no non-basic catalog cards")
    tests, subjects, checkouts = census(root, faces)
    rows = {}
    stale = []
    for row in ledger_rows(root / LEDGER):
        key = (row["engine"], row["source_file"], row["source_test"])
        label = " ".join(key)
        if key in rows:
            raise ValueError(f"Duplicate ledger row: {label}")
        rows[key] = row["status"]
        engine, path, method = key
        if engine in checkouts and method not in checkouts[engine].tests(path):
            stale.append(f"{label}: no such test at the pin")
        stale.extend(stale_needs(row, label, faces, identifiers))
    for row in ledger_rows(root / CR_LEDGER):
        stale.extend(stale_needs(row, f"{row['rule']} #{row['n']}", faces, identifiers))

    files = {(engine, path) for engine, path, _ in tests}
    counts = Counter(engine for engine, _, _ in tests)
    missing = tests - rows.keys()
    statuses = Counter(rows[key] for key in tests & rows.keys())
    dedicated = set(subjects.values())
    in_scope = {
        subjects[key[1]]
        for key in tests
        if key[1] in subjects and rows.get(key) != "out-of-scope"
    }
    print(f"catalog: {len(owners)} non-basic cards")
    print(
        f"whole-file scope: {len(files)} files, {len(tests)} tests"
        f" (xmage {counts['xmage']}, forge {counts['forge']})"
    )
    print(
        f"cards with dedicated XMage files: {len(dedicated)} ({len(dedicated) / len(owners):.1%})"
    )
    print(
        f"dedicated XMage subjects with only out-of-scope rows: {len(dedicated - in_scope)}"
    )
    print(
        "whole-file ledger rows: "
        + ", ".join(f"{count} {status}" for status, count in sorted(statuses.items()))
    )
    print(f"missing ledger rows: {len(missing)}")
    for key in sorted(missing):
        print("\t".join(key))
    print(f"stale ledger rows: {len(stale)}")
    for line in stale:
        print(line)
    return not missing and not stale


def main() -> int:
    try:
        return 0 if check(Path(__file__).resolve().parents[1]) else 1
    except KeyboardInterrupt:
        print("External census interrupted", file=sys.stderr)
        return 130
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        print(error, file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
