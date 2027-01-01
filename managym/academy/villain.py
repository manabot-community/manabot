"""Build a native or optional training opponent from the game's configuration."""

from __future__ import annotations

from typing import TYPE_CHECKING

import managym
from managym.bots import (
    DEFAULT_SEARCH_SIMS,
    BotPolicy,
    FlatSearchPolicy,
    RandomPolicy,
    passive_policy,
)

from .hosted import HostedOpponent
from .opponent import policy_registry

if TYPE_CHECKING:
    from .trace import GameConfig

NATIVE_WATCH_PLAYERS = ("random", "search")
MAX_SEARCH_SIMS = 4096


def player_fields(choice: str) -> dict[str, str | int]:
    """Game-config fields for `policy:<id>`, `search-<playouts>` or a native name."""
    if choice.startswith("policy:"):
        return {
            "villain_type": "policy",
            "opponent_sha256": choice.removeprefix("policy:"),
        }
    if choice.startswith("search-"):
        try:
            return {
                "villain_type": "search",
                "villain_sims": int(choice.removeprefix("search-")),
            }
        except ValueError as error:
            raise ValueError("Invalid search playout count.") from error
    return {"villain_type": choice}


class HeuristicPolicy:
    """The engine's native Heuristic, built in so an installed Academy can
    play a Pitfight battle without a training stack."""

    def __init__(self) -> None:
        self._native = managym.Heuristic()

    def __call__(self, env: managym.Env, obs: managym.Observation) -> int:
        del env
        return self._native.select_action(obs)


def build_villain_policy(config: "GameConfig", *, seat: int = 1) -> BotPolicy:
    """Build the policy for one seat from a parsed GameConfig."""
    seed = config.seed if config.seed is not None else 0
    villain_type = config.villain_type
    mirror = config.mirror

    if villain_type == "passive":
        return passive_policy
    if villain_type == "random":
        return RandomPolicy(seed=seed)
    if villain_type == "heuristic":
        return HeuristicPolicy()
    if villain_type == "search":
        sims = config.villain_sims or DEFAULT_SEARCH_SIMS
        return FlatSearchPolicy(sims=sims, seed=seed)
    if villain_type == "policy":
        if config.opponent is None:
            raise ValueError("Policy opponent requires a registered identity.")
        runner = policy_registry().load(
            config.opponent.get("base_sha256", config.opponent["sha256"]),
            config.to_rust(),
            seat=seat,
            seed=seed,
            search=mirror,
        )
        if config.hosted_mode is not None:
            return HostedOpponent(runner, seed)
        return runner
    raise ValueError(f"Unsupported villain_type: {villain_type}")
