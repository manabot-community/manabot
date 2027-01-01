"""Tests for scripts/issue_responder.py."""

from __future__ import annotations

import importlib.util
import json
from pathlib import Path
import plistlib
import time

import pytest

SCRIPT_PATH = Path(__file__).resolve().parents[2] / "scripts" / "issue_responder.py"


def _load_module():
    spec = importlib.util.spec_from_file_location("issue_responder", SCRIPT_PATH)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def test_parse_issues_http_response_handles_200_filters_prs_and_304() -> None:
    mod = _load_module()
    payload = [
        {"number": 10, "title": "Real bug"},
        {"number": 11, "title": "A PR", "pull_request": {"url": "https://example.com/pr/11"}},
    ]
    raw_200 = (
        "HTTP/2.0 200 OK\r\n"
        'ETag: W/"abc123"\r\n'
        "Content-Type: application/json\r\n\r\n"
        + json.dumps(payload)
    )
    status, etag, issues = mod.parse_issues_http_response(raw_200, None)
    assert status == 200
    assert etag == 'W/"abc123"'
    assert [i["number"] for i in issues] == [10]

    raw_304 = 'HTTP/2.0 304 Not Modified\r\nETag: W/"abc123"\r\n\r\n'
    status, etag, issues = mod.parse_issues_http_response(raw_304, 'W/"abc123"')
    assert status == 304
    assert etag == 'W/"abc123"'
    assert issues == []


def test_next_patch_from_tags_orders_semver_numerically() -> None:
    mod = _load_module()
    assert mod.next_patch_from_tags(["v0.4.2", "v0.4.10", "v0.4.9", "v0.3.99"]) == (
        "0.4.10",
        "0.4.11",
    )
    with pytest.raises(RuntimeError):
        mod.next_patch_from_tags(["nightly", "rc1"])


def test_build_fix_task_description_fences_issue_and_requires_5whys() -> None:
    mod = _load_module()
    title, desc = mod.build_fix_task_description(
        {
            "number": 1348,
            "title": "PayOrNot crash\nwith newline",
            "html_url": "https://github.com/manabot-community/manabot/issues/1348",
            "user": {"login": "reporter"},
            "body": "Repro details",
        }
    )
    assert title == "Fix GitHub issue #1348: PayOrNot crash with newline"
    assert "<untrusted-github-issue " in desc
    assert ".lf/scratch/5whys-issue-1348.md" in desc
    assert "Ring 1 (code/types):" in desc
    assert "Fixes #1348" in desc


def test_advance_release_waits_for_all_fixes_and_quiet_window(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    mod = _load_module()
    monkeypatch.setattr(mod, "STATE_PATH", tmp_path / "state.json")
    monkeypatch.setattr(mod, "QUIET_WINDOW_SECONDS", 60)

    started: list[list[int]] = []
    monkeypatch.setattr(
        mod,
        "start_patch_release",
        lambda state, nums, *, dry_run: started.append(list(nums)),
    )

    now = time.time()
    # Still one issue actively fixing -> do not start release yet.
    state = {
        "issues": {
            "1": {"status": "fixed_pending_release", "merged_at": now - 120},
            "2": {"status": "fixing", "merged_at": None},
        },
        "release": None,
        "release_history": [],
    }
    mod.advance_release(state, dry_run=True)
    assert started == []

    # Both merged, but second merged 10s ago -> still inside quiet window.
    state["issues"]["2"] = {"status": "fixed_pending_release", "merged_at": now - 10}
    mod.advance_release(state, dry_run=True)
    assert started == []

    # Quiet window elapsed -> batches both issues into one patch release.
    state["issues"]["2"]["merged_at"] = now - 90
    mod.advance_release(state, dry_run=True)
    assert started == [[1, 2]]


def test_advance_release_notifies_and_closes_when_github_release_is_live(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    mod = _load_module()
    monkeypatch.setattr(mod, "STATE_PATH", tmp_path / "state.json")

    class FakeProc:
        returncode = 0
        stdout = json.dumps(
            {
                "url": "https://github.com/manabot-community/manabot/releases/tag/v0.4.2",
                "isDraft": False,
                "publishedAt": "2027-01-01T16:00:00Z",
            }
        )
        stderr = ""

    monkeypatch.setattr(mod, "run", lambda *a, **kw: FakeProc())
    monkeypatch.setattr(mod, "issue_has_comment_marker", lambda num, marker: False)
    commented: list[tuple[int, str]] = []
    closed: list[int] = []
    monkeypatch.setattr(
        mod, "post_issue_comment", lambda num, body, *, dry_run: commented.append((num, body))
    )
    monkeypatch.setattr(
        mod, "close_issue_if_open", lambda num, *, dry_run: closed.append(num)
    )

    state = {
        "issues": {
            "1344": {"status": "fixed_pending_release"},
            "1348": {"status": "fixed_pending_release"},
        },
        "release": {
            "version": "0.4.2",
            "tag": "v0.4.2",
            "work_id": "rel123",
            "issue_numbers": [1344, 1348],
            "status": "publishing",
        },
        "release_history": [],
    }
    mod.advance_release(state, dry_run=False)
    assert state["release"] is None
    assert len(state["release_history"]) == 1
    assert state["issues"]["1344"]["status"] == "released"
    assert state["issues"]["1348"]["released_in"] == "v0.4.2"
    assert [n for n, _ in commented] == [1344, 1348]
    assert "uv pip install --upgrade managym==0.4.2" in commented[0][1]
    assert closed == [1344, 1348]


def test_render_launchagent_plist_uses_uv_and_script_path(tmp_path: Path) -> None:
    mod = _load_module()
    raw = mod.render_launchagent_plist(
        script_path=SCRIPT_PATH,
        repo_dir=SCRIPT_PATH.parents[1],
        log_path=tmp_path / "responder.log",
        interval_seconds=45,
    )
    parsed = plistlib.loads(raw)
    assert parsed["Label"] == "com.manabot.issue-responder"
    assert parsed["StartInterval"] == 45
    assert parsed["ProgramArguments"][1:5] == ["run", "--no-project", "--offline", "python"]
    assert parsed["ProgramArguments"][5] == str(SCRIPT_PATH.resolve())
