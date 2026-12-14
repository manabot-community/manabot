"""The checkpoint catalog lists trained policies and names world mismatches."""

import hashlib
import json
from pathlib import Path

import pytest
import torch

from manabot.backends.torch.checkpoint import BACKEND as TORCH_BACKEND, save_policy
from manabot.backends.torch.policy import Policy
from manabot.model.catalog import (
    NotAPolicyCheckpoint,
    discover_checkpoints,
    inspect_checkpoint,
)
from manabot.policy.checkpoint import (
    UnsupportedPolicy,
    read_safetensors,
    write_safetensors,
)
import managym

PACK = "ur-lessons-vs-gw-allies"


def _write_checkpoint(path: Path) -> None:
    agent = Policy(8, 2, depth=1)
    save_policy(
        agent,
        agent.observation_space,
        path,
        player_configs=[
            managym.authored_deck_setup(PACK, deck)
            for deck in ("ur_lessons", "gw_allies")
        ],
    )


def test_current_checkpoint_is_admissible_with_its_identity(tmp_path: Path) -> None:
    path = tmp_path / "run" / "step_0.pt"
    _write_checkpoint(path)

    summary = inspect_checkpoint(path)

    assert summary.compatible
    assert summary.sha256 == hashlib.sha256(path.read_bytes()).hexdigest()
    assert summary.model == "width 8, 1 attention layer × 2 heads"
    assert summary.parameters > 0
    assert summary.producer == "unknown"
    assert summary.label == "run/step_0"
    assert len(summary.setups) == 2


def test_pinned_v11_is_listed_but_cannot_play() -> None:
    path = Path("tests/fixtures/pinned_pilot/v11/pilot.safetensors")
    summary = inspect_checkpoint(path)
    assert summary.incompatibility and "v0.3.4" in summary.incompatibility
    with pytest.raises(UnsupportedPolicy, match="v0.3.4"):
        TORCH_BACKEND.load_policy(path)


@pytest.mark.parametrize(
    ("field", "value", "reason"),
    [
        ("belief_schema_identity", "required", "belief input"),
        ("belief_content_manifest_identity", "required", "belief input"),
        ("bc", {"value_semantic": "win_logit"}, "signed-outcome critic"),
    ],
)
def test_catalog_and_loader_agree_on_unsupported_policies(
    tmp_path: Path, field: str, value: object, reason: str
) -> None:
    path = tmp_path / "policy.safetensors"
    _write_checkpoint(path)
    tensors, metadata = read_safetensors(path)
    write_safetensors(path, tensors, metadata | {field: json.dumps(value)})
    summary = inspect_checkpoint(path)
    assert summary.incompatibility and reason in summary.incompatibility
    with pytest.raises(UnsupportedPolicy, match=reason):
        TORCH_BACKEND.load_policy(path)


def test_non_policy_files_are_refused_without_rereading(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    optimizer = tmp_path / "optimizer.pt"
    torch.save({"state": {}}, optimizer)

    def no_reload(*args: object, **kwargs: object) -> None:
        raise AssertionError("an unchanged refusal is read again")

    monkeypatch.setattr(torch, "load", no_reload)
    with pytest.raises(UnsupportedPolicy, match="v0.3.4"):
        TORCH_BACKEND.load_policy(optimizer)
    with pytest.raises(NotAPolicyCheckpoint, match="v0.3.4"):
        inspect_checkpoint(optimizer)
    monkeypatch.setattr("manabot.model.catalog.read_metadata", no_reload)
    with pytest.raises(NotAPolicyCheckpoint, match="holds no policy"):
        inspect_checkpoint(optimizer)


def test_discovery_reads_runs_paths_and_tournaments(tmp_path: Path) -> None:
    runs = tmp_path / ".runs"
    _write_checkpoint(runs / "self-play" / "step_1.pt")
    torch.save({"state": {}}, runs / "self-play" / "optimizer.pt")
    models = tmp_path / "models"
    models.mkdir()
    tensors, metadata = read_safetensors(runs / "self-play" / "step_1.pt")
    del metadata["policy_input"]
    write_safetensors(models / "entrant.pt", tensors, metadata)
    entrant_sha = hashlib.sha256((models / "entrant.pt").read_bytes()).hexdigest()
    tournament = models / "grid.json"
    tournament.write_text(
        json.dumps(
            {
                "entrants": [
                    {"id": "scripted-greedy", "label": "greedy", "origin": "code"},
                    {
                        "id": "entrant",
                        "label": "width 8 entrant",
                        "origin": "grid run final raw",
                        "file": "entrant.pt",
                        "sha256": entrant_sha,
                    },
                    {
                        "id": "absent",
                        "label": "absent entrant",
                        "origin": "elsewhere",
                        "file": "absent.pt",
                        "sha256": "0" * 64,
                    },
                ]
            }
        )
    )

    found, missing = discover_checkpoints([tournament], runs_dir=runs)

    by_label = {summary.label: summary for summary in found}
    assert set(by_label) == {"width 8 entrant", "self-play/step_1"}
    assert by_label["self-play/step_1"].source == "runs"
    entrant = by_label["width 8 entrant"]
    assert entrant.source == "tournament"
    assert entrant.producer == "Tournament grid: grid run final raw"
    assert "v0.3.4" in (entrant.incompatibility or "")
    assert [entry.label for entry in missing] == ["absent entrant"]
