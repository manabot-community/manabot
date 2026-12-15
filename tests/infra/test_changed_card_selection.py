"""Exercise changed-card selection against real Git trees, independent of CI clone depth."""

import json
import os
from pathlib import Path
import subprocess
import sys

import pytest
import yaml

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


@pytest.fixture
def workflow_repo(repo: Path) -> Path:
    for directory in ("scripts", ".github"):
        (repo / directory).symlink_to(ROOT / directory, target_is_directory=True)
    commit(repo)
    return repo


def classify(
    repo: Path, event: str, before: str = "", measure: str = ""
) -> dict[str, str]:
    jobs = yaml.safe_load((repo / ".github/workflows/ci.yml").read_text())["jobs"]
    changes = jobs["changes"]
    assert (
        changes["outputs"]["changed_cards"]
        == "${{ steps.classify.outputs.changed_cards }}"
    )
    step = next(step for step in changes["steps"] if step.get("id") == "classify")
    output = repo / ".git/outputs"
    output.write_text("")
    subprocess.run(
        ["bash", "-eo", "pipefail", "-c", step["run"]],
        cwd=repo,
        env={
            **os.environ,
            "GITHUB_OUTPUT": str(output),
            "EVENT": event,
            "BEFORE": before,
            "MEASURE": measure,
        },
        check=True,
    )
    return dict(line.split("=", 1) for line in output.read_text().splitlines())


def test_classify_uses_same_range_for_jobs_and_cards(workflow_repo: Path) -> None:
    repo = workflow_repo
    before = git(repo, "rev-parse", "HEAD").decode().strip()
    (repo / DATA / "abc.json").write_text('[{"key":"abc.added"}]')
    commit(repo)
    assert classify(repo, "pull_request")["changed_cards"] == "abc.added"
    (repo / "README.md").write_text("docs only")
    commit(repo)

    pr = classify(repo, "pull_request")
    assert pr["semantic_conformance"] == "false" and pr["changed_cards"] == ""
    push = classify(repo, "push", before)
    assert (
        push["semantic_conformance"] == "true" and push["changed_cards"] == "abc.added"
    )


def test_selector_error_fails_detection_only_when_comparing(
    workflow_repo: Path,
) -> None:
    repo = workflow_repo
    (repo / DATA / "abc.json").write_text("[")
    commit(repo)
    with pytest.raises(subprocess.CalledProcessError):
        classify(repo, "pull_request")
    assert classify(repo, "push", "0" * 40)["changed_cards"] == ""
    assert classify(repo, "workflow_dispatch")["changed_cards"] == ""
    measured = classify(repo, "workflow_dispatch", measure="main")
    assert measured["changed_cards"] == ""
    assert {job for job, value in measured.items() if value == "true"} == {
        "engine_budget"
    }
