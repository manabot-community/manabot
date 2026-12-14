"""Bind a policy to submitted decks or to an exact roster of decklists."""

from __future__ import annotations

from collections.abc import Mapping, Sequence
import hashlib
import json
import os
import subprocess
from typing import Any

from manabot.infra.source import source_commit, source_dirty
import managym

# The authored setup whose decks form the Elemental roster (`elemental-world-v1`
# names the same decks).
_ROSTER_SETUP = "optional_payments"


def _digest(value: Any) -> str:
    return hashlib.sha256(
        json.dumps(
            value, sort_keys=True, separators=(",", ":"), allow_nan=False
        ).encode()
    ).hexdigest()


def _setups(player_configs) -> list[dict]:
    return sorted(
        [
            dict(deck=dict(p.decklist), sideboard=dict(p.sideboard))
            for p in player_configs
        ],
        key=_digest,
    )


def _binds_world(binding: Mapping[str, Any]) -> bool:
    return "world_digest" in binding


def validate_agent_setup(
    agent: Any,
    player_configs: Sequence[managym.PlayerConfig],
    *,
    allow_deck_repetition: bool = False,
) -> None:
    """Check an admitted policy against the actual match at execution time."""
    validate_setup_binding(
        getattr(agent, "world_binding", None),
        player_configs,
        allow_deck_repetition=allow_deck_repetition,
    )


def validate_setup_binding(
    binding: Mapping[str, Any] | None,
    player_configs: Sequence[managym.PlayerConfig],
    *,
    allow_deck_repetition: bool = False,
) -> None:
    """Admit a checkpoint's binding without constructing its array framework."""
    if binding is None:
        return
    if _binds_world(binding):
        if len(player_configs) != 2:
            raise ValueError("execution requires two decks")
        admit_world_decks(player_configs)
        return
    actual = _setups(player_configs)
    roster_world = len(binding["setups"]) > 2
    if not roster_world and not allow_deck_repetition:
        if actual != binding["setups"]:
            raise ValueError("checkpoint setup differs from the execution match")
        return
    if len(actual) != 2 or any(setup not in binding["setups"] for setup in actual):
        raise ValueError("execution deck is outside checkpoint's exact setup roster")


def validate_agent_decks(
    agent: Any, player_configs: Sequence[managym.PlayerConfig]
) -> None:
    """Check that a checkpoint may play every one of these decks, in any pairing.

    Exact decks in the binding restrict play to that roster. Otherwise native
    admission checks each submitted deck.
    """
    binding = getattr(agent, "world_binding", None)
    if binding is None:
        return
    if _binds_world(binding):
        admit_world_decks(player_configs)
        return
    if any(setup not in binding["setups"] for setup in _setups(player_configs)):
        raise ValueError("execution deck is outside checkpoint's exact setup roster")


def admit_world_decks(player_configs: Sequence[managym.PlayerConfig]) -> None:
    """Admit every deck by the world's native validation; membership grants nothing."""
    if any(p.world != managym.WORLD_SETUP for p in player_configs):
        raise ValueError(
            "Supply a DeckMatchup with submitted decks for this checkpoint."
        )
    checked = managym.check_decks([player.deck for player in player_configs])
    for player, issues in zip(player_configs, checked, strict=True):
        if issues:
            raise ValueError(
                f"deck {player.name} is not admitted: "
                + "; ".join(issue.message for issue in issues)
            )


def checkpoint_setups(player_configs: Sequence[managym.PlayerConfig]) -> list[dict]:
    """Return the exact setup binding, expanding an authored roster when applicable."""
    if len(player_configs) != 2:
        raise ValueError("checkpoint world requires exactly two player setups")
    roster = _setups(
        [
            managym.authored_deck_setup(_ROSTER_SETUP, key)
            for key in managym.authored_deck_keys(_ROSTER_SETUP)
        ]
    )
    actual = _setups(player_configs)
    in_roster = all(setup in roster for setup in actual)
    return roster if in_roster else actual


def checkpoint_source() -> dict[str, str | bool | None]:
    """The revision and Etude run writing a checkpoint, for a later mismatch to name."""
    try:
        commit: str | None = source_commit()
        dirty: bool | None = source_dirty()
    except (OSError, subprocess.SubprocessError, ValueError):
        commit, dirty = None, None
    return {
        "commit": commit,
        "dirty": dirty,
        "etude_experiment": os.environ.get("ETUDE_EXPERIMENT"),
        "etude_run": os.environ.get("ETUDE_RUN"),
    }


def written_at(checkpoint: Mapping[str, Any]) -> str:
    """Where to run a checkpoint this runtime refuses."""
    source = checkpoint.get("source")
    commit = source.get("commit") if isinstance(source, Mapping) else None
    if not commit:
        return "it records no source revision"
    run = f", Etude run {source['etude_run']}" if source.get("etude_run") else ""
    dirty = " with uncommitted changes" if source.get("dirty") else ""
    return f"it was written at revision {commit}{dirty}{run}; run it from there"
