"""Small signed-outcome policy for Academy and benchmark searches on the TLA matchup."""

from pathlib import Path

import torch

import managym
from tests.fixtures.tiny_policy import save_tiny_policy


def write_search_checkpoint(path: Path, *, width: int = 16) -> None:
    torch.set_num_threads(1)
    torch.manual_seed(15)
    save_tiny_policy(
        path,
        width=width,
        player_configs=[
            managym.authored_deck_setup("ur-lessons-vs-gw-allies", key)
            for key in ("ur_lessons", "gw_allies")
        ],
    )
