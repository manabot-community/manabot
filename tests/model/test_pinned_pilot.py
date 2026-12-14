"""A pinned pilot must still compute the recorded policy on its complete game."""

import pytest
import torch

from manabot.backends.torch.checkpoint import load_policy
from manabot.policy.checkpoint import UnsupportedPolicy
from scripts.pinned_pilot import PILOT, Recording, verify


def test_recorded_game() -> None:
    recording = PILOT.with_name("game.json").read_bytes()
    threads = torch.get_num_threads()
    try:
        torch.set_num_threads(1)
        verify(PILOT, Recording.model_validate_json(recording))
    finally:
        torch.set_num_threads(threads)


def test_v11_pilot_requires_its_last_reader() -> None:
    with pytest.raises(UnsupportedPolicy, match=r"v11.*v0\.3\.4"):
        load_policy(PILOT.parent.parent / "v11" / PILOT.name)
