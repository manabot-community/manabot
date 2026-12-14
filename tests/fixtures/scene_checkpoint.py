"""A tiny saved Scene policy for the search evaluators."""

from collections.abc import Sequence
from pathlib import Path

from manabot.backends.torch.checkpoint import BACKEND
from manabot.backends.torch.scene_policy import ScenePolicy
from manabot.env.decision_settings import DecisionSettings
from manabot.policy.rows import PolicySpace
import managym


def save_scene_checkpoint(
    path: Path,
    settings: DecisionSettings,
    *,
    card_frames: bool = False,
    player_configs: Sequence[managym.PlayerConfig] | None = None,
) -> None:
    """Bind to `player_configs` when given, otherwise to the world decks."""
    space = PolicySpace(settings, card_frames)
    BACKEND.save_policy(
        ScenePolicy(16, 2, depth=1, space=space, card_frames=card_frames),
        space,
        path,
        player_configs=player_configs,
    )
