"""Exercise changed-card selection against real Git trees, independent of CI clone depth."""

import json
from pathlib import Path
import subprocess
import sys

import pytest

from scripts.select_changed_cards import DATA, select_changed_cards
from scripts.verify_plan import git

ROOT = Path(__file__).resolve().parents[2]


@pytest.fixture
def repo(tmp_path: Path) -> Path:
    git(tmp_path, "init", "-q")
    (tmp_path / DATA).mkdir(parents=True)
    return tmp_path


def commit(repo: Path) -> None:
    git(repo, "add", ".")
    git(
        repo,
        "-c",
        "user.name=Fixture",
        "-c",
        "user.email=fixture@example.invalid",
        "-c",
        "core.hooksPath=/dev/null",
        "commit",
        "--allow-empty",
        "-qm",
        "catalog",
    )


def run_selector(repo: Path, base: str = "HEAD^1") -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [sys.executable, ROOT / "scripts/select_changed_cards.py", base, "HEAD"],
        cwd=repo,
        text=True,
        capture_output=True,
    )


def test_added_replaced_and_edited_cards_use_sorted_front_keys(repo: Path) -> None:
    path = repo / DATA / "mh3.json"
    rows = [
        {"key": "mh3.sink_into_stupor", "back_face": {"name": "Old"}},
        {"key": "mh3.other", "inset": {"name": "Old"}},
        {"key": "mh3.typed", "value": 0},
        {"key": "mh3.removed"},
    ]
    path.write_text(json.dumps(rows))
    commit(repo)

    rows[0]["back_face"]["name"] = "Soporific Springs"
    rows[1]["inset"]["name"] = "New"
    rows[2]["value"] = False
    rows[3]["key"] = "mh3.replacement"
    rows.append({"key": "mh3.added"})
    path.write_text(json.dumps(rows))
    (repo / DATA / "5dn.json").write_text('[{"key":"5dn.new_set"}]')
    commit(repo)
    path.write_text("uncommitted")

    result = run_selector(repo)
    assert result.returncode == 0, result.stderr
    assert result.stdout == (
        "5dn.new_set,mh3.added,mh3.other,mh3.replacement,mh3.sink_into_stupor,mh3.typed\n"
    )


def test_avishkar_raceway_edit_selects_one_card(repo: Path) -> None:
    path = DATA / "dft.json"
    raceway = next(
        row
        for row in json.loads((ROOT / path).read_text())
        if row["key"] == "dft.avishkar_raceway"
    )
    (repo / path).write_text(json.dumps([raceway]))
    commit(repo)
    raceway["activated_abilities"][0]["mana_cost"] = "{1}"
    (repo / path).write_text(json.dumps([raceway]))
    commit(repo)
    assert select_changed_cards(repo, "HEAD^1", "HEAD") == ["dft.avishkar_raceway"]


def test_reformat_reorder_and_deletions_select_nothing(repo: Path) -> None:
    path = repo / DATA / "abc.json"
    deleted = repo / DATA / "xyz.json"
    path.write_text('[{"key":"abc.a","n":1},{"key":"abc.b"},{"key":"abc.c"}]')
    deleted.write_text('[{"key":"xyz.d"}]')
    commit(repo)
    path.write_text('[\n  {"key": "abc.b"}, {"n": 1, "key": "abc.a"}\n]\n')
    deleted.unlink()
    commit(repo)
    assert select_changed_cards(repo, "HEAD^1", "HEAD") == []


def test_non_play_inputs_are_ignored(repo: Path) -> None:
    commit(repo)
    for name in (
        "tokens.json",
        "emblems.json",
        "meld_results.json",
        ".lock.json",
        "nested/set.json",
        "../src/printings/dft.tsv",
    ):
        path = repo / DATA / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text("not a play-card array")
    commit(repo)
    result = run_selector(repo)
    assert result.returncode == 0, result.stderr
    assert result.stdout == ""


@pytest.mark.parametrize(
    ("contents", "error"),
    [
        ("[", "invalid JSON"),
        ("{}", "expected an array"),
        ("[1]", "expected a card object"),
        ("[{}]", "invalid card key"),
        ('[{"key":"abc.a,abc.b"}]', "invalid card key"),
        (r'[{"key":"abc.a\nrust=true"}]', "invalid card key"),
    ],
)
def test_invalid_catalog_fails_with_source_and_no_keys(
    repo: Path, contents: str, error: str
) -> None:
    commit(repo)
    (repo / DATA / "abc.json").write_text(contents)
    commit(repo)
    result = run_selector(repo)
    assert result.returncode != 0
    assert result.stdout == ""
    assert "abc.json" in result.stderr and error in result.stderr


def test_invalid_revision_fails_even_without_catalog_changes(repo: Path) -> None:
    commit(repo)
    result = run_selector(repo, "missing")
    assert result.returncode != 0
    assert result.stdout == "" and "missing" in result.stderr


def test_oversized_output_fails_without_truncating(repo: Path) -> None:
    commit(repo)
    rows = [{"key": f"abc.long_card_name_{i}"} for i in range(6000)]
    (repo / DATA / "abc.json").write_text(json.dumps(rows))
    commit(repo)
    result = run_selector(repo)
    assert result.returncode != 0
    assert result.stdout == ""
    assert (
        "120,000" in result.stderr and "ability-coverage-nightly.yml" in result.stderr
    )
