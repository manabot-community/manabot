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
def presets() -> dict[str, dict[str, Any]]:
    """The engine's preset Fights by name, seat 0's build first."""
    return dict(json.loads(_managym._pitfight_presets()))


@validated_dataclass(frozen=True, config=ConfigDict(extra="forbid"))
class PitfightConfig:
    """One Fight by role. Each build is the engine's `SeatBuild` JSON; `build`
    names the preset side the person took, the villain holds the other."""

    scenario: PitfightScenario
    build: PitfightBuild
    stage: StrictInt
    hero: dict[str, Any]
    villain: dict[str, Any]

    def fight(self, human_seat: int) -> dict[str, Any]:
        """The engine's Fight with builds in seat order."""
        builds = [self.hero, self.villain]
        if human_seat == 1:
            builds.reverse()
        return {"stage": self.stage, "builds": builds}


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


def admit_build(build: Mapping[str, Any], stage: int) -> None:
    """Raise `ValueError` with the engine's reason when one build is not admissible."""
    _managym._pitfight_admit(json.dumps(build), stage)


def resolve_pitfight_config(data: Any) -> PitfightConfig:
    """A Fight from `{scenario, build, hand?, basics?}`: the chosen preset side,
    with the person's own hand and basics when given."""
    if not isinstance(data, Mapping):
        raise ValueError("pitfight must be an object.")
    unknown = set(data) - {"scenario", "build", "hand", "basics"}
    if unknown:
        raise ValueError(f"Unknown pitfight fields: {', '.join(sorted(unknown))}.")
    scenario = data.get("scenario", "round1")
    if scenario not in presets():
        raise ValueError("pitfight.scenario must be one of: round1, carryover.")
    build = data.get("build", "a")
    if build not in ("a", "b"):
        raise ValueError("pitfight.build must be 'a' or 'b'.")
    preset = presets()[scenario]
    side = 0 if build == "a" else 1
    hero = dict(preset["builds"][side])
    for key in ("hand", "basics"):
        if data.get(key) is not None:
            value = data[key]
            if not isinstance(value, list) or not all(
                isinstance(name, str) for name in value
            ):
                raise ValueError(f"pitfight.{key} must be a list of card names.")
            hero[key] = value
    admit_build(hero, preset["stage"])
    return PitfightConfig(
        scenario=scenario,
        build=build,
        stage=preset["stage"],
        hero=hero,
        villain=dict(preset["builds"][1 - side]),
    )


def _hint(error: str, stage: int) -> str:
    if error.startswith("needs "):
        return f"Choose exactly {stage} cards for your opening hand."
    if error.startswith("unknown Pitfight card"):
        return "Pick a card from the Pitfight pool list."
    if error.startswith("duplicate card"):
        return "Each card appears once across your hand and sideboard; pick another."
    if error.startswith("invalid upgrade name"):
        return "An Upgrade must name a card in the Pitfight pool."
    return "Fix the build and try again."


def validate_pitfight_draft(data: Any) -> dict[str, Any]:
    """Validate the person's own build only. The opponent's build is never read."""
    try:
        config = resolve_pitfight_config(data)
    except ValueError as error:
        stage = (
            presets()
            .get(data.get("scenario") if isinstance(data, Mapping) else None, {})
            .get("stage", 3)
        )
        return {"valid": False, "error": str(error), "hint": _hint(str(error), stage)}
    return {"valid": True, "stage": config.stage}


def pitfight_catalog() -> dict[str, Any]:
    """The pool, basics and each preset side a person may take."""
    return {
        "pool": list(_managym._pitfight_pool()),
        "basics": list(BASIC_LANDS),
        "scenarios": [
            {
                "scenario": name,
                "label": SCENARIO_LABELS[name],
                "stage": fight["stage"],
                "builds": {
                    build: fight["builds"][side] for build, side in (("a", 0), ("b", 1))
                },
            }
            for name, fight in presets().items()
        ],
    }


def fight_result(env: managym.Env) -> dict[str, Any] | None:
    """The engine's terminal `FightResult`, or None before the end."""
    raw = _managym._pitfight_result(env)
    return None if raw is None else json.loads(raw)
