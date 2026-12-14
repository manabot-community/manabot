"""Small signed-outcome policy for Academy and benchmark searches on the TLA matchup."""

from pathlib import Path

import torch

from manabot.backends.torch.checkpoint import save_policy
from manabot.backends.torch.scene_policy import ScenePolicy
from manabot.policy.config import PolicyConfig
import managym


def write_search_checkpoint(path: Path, *, width: int = 16) -> None:
    torch.set_num_threads(1)
    torch.manual_seed(15)
    agent = ScenePolicy.from_config(PolicyConfig(width=width, heads=2, depth=1))
    save_policy(
        agent,
        agent.observation_space,
        path,
        player_configs=[
            managym.authored_deck_setup("ur-lessons-vs-gw-allies", key)
            for key in ("ur_lessons", "gw_allies")
        ],
    )
