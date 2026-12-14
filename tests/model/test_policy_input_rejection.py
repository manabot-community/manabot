"""Academy refuses retired checkpoints before seating either player."""

from pathlib import Path

import pytest

from manabot.env.match import Match
from manabot.model.catalog import NotAPolicyCheckpoint
from manabot.sim.policy_provider import provider
from managym.policy import PolicyRegistry, PolicySpec


def test_academy_lists_v11_but_requires_its_last_reader_to_play() -> None:
    path = Path("tests/fixtures/pinned_pilot/v11/pilot.safetensors")
    registry = PolicyRegistry(providers={"manabot": provider})
    key = registry.register(PolicySpec("manabot", str(path)))
    descriptor = registry.descriptor(key)
    assert not descriptor.supports_search
    assert descriptor.search_reason == descriptor.incompatibility
    with pytest.raises(ValueError, match=r"v0\.3\.4"):
        registry.admit(key, Match().to_rust())


def test_academy_refuses_legacy_archives_before_registration(tmp_path: Path) -> None:
    path = tmp_path / "policy.pt"
    path.write_bytes(b"PK\x03\x04" + bytes(128))
    registry = PolicyRegistry(providers={"manabot": provider})
    with pytest.raises(NotAPolicyCheckpoint, match=r"v0\.3\.4"):
        registry.register(PolicySpec("manabot", str(path)))
