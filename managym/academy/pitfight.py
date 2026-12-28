"""A Pitfight battle as an Academy game.

The engine owns the Fight: its presets, one-build admission, setup and result
(`managym/src/pitfight/`). This module keeps the Fight's builds by setup role
(`hero`/`villain`, like the rest of `GameConfig`) and puts them in seat order
only when it hands the engine a setup. `villain` is authority-private: it never
leaves the server.
"""

from __future__ import annotations

from collections.abc import Mapping
from functools import cache
import json
from typing import Any, Literal

from pydantic import ConfigDict, StrictInt
from pydantic.dataclasses import dataclass as validated_dataclass

import managym
from managym import _managym

PitfightScenario = Literal["round1", "carryover"]
PitfightBuild = Literal["a", "b"]
PITFIGHT_DECK_NAME = "pitfight"
SCENARIO_LABELS: dict[str, str] = {"round1": "Round 1", "carryover": "Carryover"}
PITFIGHT_HIDDEN_BUILD = "Pitfight · Hidden build"


def pitfight_label(scenario: str) -> str:
    return f"Pitfight · {SCENARIO_LABELS.get(scenario, scenario)}"


BASIC_LANDS = ("Plains", "Island", "Swamp", "Mountain", "Forest")


@cache
def _presets() -> dict[str, dict[str, Any]]:
    """Label native seats once, in the order the picker displays them."""
    return {
        name: {
            "scenario": name,
            "label": SCENARIO_LABELS[name],
            "stage": fight["stage"],
            "builds": dict(zip(("a", "b"), fight["builds"], strict=True)),
        }
        for name, fight in json.loads(_managym._pitfight_presets())
    }


@validated_dataclass(frozen=True, config=ConfigDict(extra="forbid"))
class PitfightConfig:
    """One Fight by role. Each build is the engine's `SeatBuild` JSON; `build`
    names the preset side the person took, the villain holds the other."""

    scenario: PitfightScenario
    build: PitfightBuild
    stage: StrictInt
    hero: dict[str, Any]
    villain: dict[str, Any]


class PitfightSetup(managym.GameSetup):
    """A `GameSetup` whose seats start from a Fight. Native reset reads the
    Fight's starting format from `_format_json`; nothing else needs it."""

    _format_json: str

    def __init__(
        self,
        fight: dict[str, Any],
        *,
        mana_payment: tuple[managym.ManaPayment, managym.ManaPayment],
        mana_floats: tuple[managym.ManaFloats, managym.ManaFloats],
    ) -> None:
        players, format_json = _managym._pitfight_format(json.dumps(fight))
        super().__init__(
            players,
            decklists="closed",
            mana_payment=mana_payment,
            mana_floats=mana_floats,
        )
        object.__setattr__(self, "_format_json", format_json)


def _admit_draft(
    data: Any,
) -> tuple[dict[str, Any], PitfightBuild, dict[str, Any]]:
    """Check only the chosen preset side, including any hand and land edits."""
    if not isinstance(data, Mapping):
        raise ValueError("pitfight must be an object.")
    unknown = set(data) - {"scenario", "build", "hand", "basics"}
    if unknown:
        raise ValueError(f"Unknown pitfight fields: {', '.join(sorted(unknown))}.")
    scenario = data.get("scenario", "round1")
    if not isinstance(scenario, str) or scenario not in _presets():
        raise ValueError("pitfight.scenario must be one of: round1, carryover.")
    build = data.get("build", "a")
    if build not in ("a", "b"):
        raise ValueError("pitfight.build must be 'a' or 'b'.")
    preset = _presets()[scenario]
    hero = dict(preset["builds"][build])
    for key in ("hand", "basics"):
        if data.get(key) is not None:
            value = data[key]
            if not isinstance(value, list) or not all(
                isinstance(name, str) for name in value
            ):
                raise ValueError(f"pitfight.{key} must be a list of card names.")
            hero[key] = value
    _managym._pitfight_admit(json.dumps(hero), preset["stage"])
    return preset, build, hero


def resolve_pitfight_config(data: Any) -> PitfightConfig:
    preset, build, hero = _admit_draft(data)
    return PitfightConfig(
        scenario=preset["scenario"],
        build=build,
        stage=preset["stage"],
        hero=hero,
        villain=dict(preset["builds"]["b" if build == "a" else "a"]),
    )


def _hint(error: str) -> str:
    if error.startswith("needs "):
        return "Choose one card for each opening hand slot."
    if error.startswith("unknown Pitfight card"):
        return "Pick a card from the Pitfight pool list."
    if error.startswith("duplicate card"):
        return "Each card appears once across your hand and sideboard; pick another."
    return "Fix the build and try again."


def validate_pitfight_draft(data: Any) -> dict[str, Any]:
    """Validate the person's own build only. The opponent's build is never read."""
    try:
        preset, _, _ = _admit_draft(data)
    except ValueError as error:
        return {"valid": False, "error": str(error), "hint": _hint(str(error))}
    return {"valid": True, "stage": preset["stage"]}


def pitfight_catalog() -> dict[str, Any]:
    """The pool, basics and each preset side a person may take."""
    return {
        "pool": list(_managym._pitfight_pool()),
        "basics": list(BASIC_LANDS),
        "scenarios": list(_presets().values()),
    }


def fight_result(env: managym.Env) -> dict[str, Any] | None:
    """The engine's terminal `FightResult`, or None before the end."""
    raw = _managym._pitfight_result(env)
    return None if raw is None else json.loads(raw)
