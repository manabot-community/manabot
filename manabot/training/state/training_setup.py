"""The deck, policy inputs and collection procedure admitted for training.

Attempts and portable saves share one explicit representation.
"""

from __future__ import annotations

from collections.abc import Mapping
from hashlib import sha256
from typing import TYPE_CHECKING, Literal, NotRequired, TypedDict

import numpy as np
from pydantic import BaseModel, TypeAdapter, ValidationError
from pydantic_core import to_jsonable_python

from manabot.backends.torch import state
from manabot.infra.config import MatchConfig
from manabot.policy.checkpoint import training_input
from manabot.training.decks import UniformDecks
from manabot.training.learning import BatchClosure
from manabot.training.rollout.matchups import Curriculum
from manabot.training.state.policy_sources import PolicyReferences
from managym.disclosure import DecklistSampling

if TYPE_CHECKING:
    from manabot.backends.torch.policy import Policy
    from manabot.training.loops.self_play import SelfPlay


Behavior = Literal["current-self", "ema-self", "random"]


class DeckReference(TypedDict):
    path: str
    digest: str
    deck_count: int
    decklists: DecklistSampling
    sampling: str


class InputBinding(TypedDict):
    readings: dict[str, list[str]]
    buffers: dict[str, list[object]]
    scene: str


class CollectionSettings(TypedDict):
    learning_seats: Literal["one", "both"]
    batch_closure: BatchClosure
    games_per_stream: int | None
    matchup_curriculum: Curriculum
    deck_schedule: NotRequired[dict[str, object]]
    lp_allocator: NotRequired[dict[str, object]]


class AdmittedSetup(PolicyReferences):
    """The inputs and rollout behavior shared by attempts and portable saves."""

    decks: MatchConfig | DeckReference
    behavior: Behavior
    policy_input: InputBinding
    collection: CollectionSettings


def explicit_fields(config: BaseModel) -> dict[str, object]:
    """Expand omitted fields without changing the model's identity encoding."""
    values = config.model_dump(mode="json")
    for name in type(config).model_fields.keys() - values.keys():
        values[name] = to_jsonable_python(getattr(config, name))
    return values


def deck_reference(source: UniformDecks) -> DeckReference:
    digest = source.digest
    return DeckReference(
        path=f"inputs/decks-{digest}.json",
        digest=digest,
        deck_count=len(source.decks),
        decklists=source.decklists,
        sampling=source.sampling,
    )


def buffer_digests(buffers: Mapping[str, np.ndarray]) -> dict[str, list[object]]:
    return {
        name: [str(value.dtype), list(value.shape), sha256(value.tobytes()).hexdigest()]
        for name, value in buffers.items()
    }


def collection_settings(settings: SelfPlay) -> CollectionSettings:
    """Read the collector's procedure. The deck source is bound in setup.decks."""
    collection = CollectionSettings(
        learning_seats=settings.learning_seats,
        batch_closure=settings.batch_closure,
        games_per_stream=settings.games_per_stream,
        matchup_curriculum=settings.matchup_curriculum,
    )
    if settings.deck_schedule is not None:
        collection["deck_schedule"] = settings.deck_schedule.model_dump(mode="json")
    if settings.lp_allocator is not None:
        collection["lp_allocator"] = settings.lp_allocator.model_dump(mode="json")
    return collection


def admitted_setup(
    settings: SelfPlay,
    agent: Policy,
    references: PolicyReferences | None,
) -> AdmittedSetup:
    decks = (
        deck_reference(settings.deck_source)
        if settings.deck_source is not None
        else settings.match
    )
    assert decks is not None
    policy_input = InputBinding(
        readings={},
        buffers=buffer_digests(state.policy_buffers(agent)),
        scene=training_input(settings.policy, agent.vocabulary),
    )
    return AdmittedSetup(
        decks=decks,
        behavior=settings.behavior,
        collection=collection_settings(settings),
        policy_input=policy_input,
        pretrained=references["pretrained"] if references is not None else None,
        teacher=references["teacher"] if references is not None else None,
    )


def setup_payload(setup: AdmittedSetup) -> dict[str, object]:
    decks = setup["decks"]
    return {
        **setup,
        "decks": explicit_fields(decks) if isinstance(decks, MatchConfig) else decks,
    }


def decode_inputs(value: dict[str, object]) -> AdmittedSetup:
    try:
        return TypeAdapter(AdmittedSetup).validate_python(value)
    except ValidationError as error:
        raise ValueError(
            "invalid training setup; implicit saves require v0.3.4"
        ) from error


def differing_keys(
    saved: Mapping[str, object], current: Mapping[str, object]
) -> list[str]:
    changed = {
        key for key in saved.keys() & current.keys() if saved[key] != current[key]
    }
    return sorted(changed | (saved.keys() ^ current.keys()))


def resume_setup(saved: AdmittedSetup, current: AdmittedSetup) -> None:
    for name in differing_keys(saved["collection"], current["collection"]):
        raise ValueError(
            f"resumed collection setting {name} differs from the saved run"
        )
    if saved["decks"] != current["decks"]:
        source = (
            "match" if isinstance(current["decks"], MatchConfig) else "deck population"
        )
        raise ValueError(f"resumed {source} differs from the saved run")
    if (
        saved["pretrained"] != current["pretrained"]
        or saved["teacher"] != current["teacher"]
    ):
        raise ValueError(
            "learner.safetensors: saved policies differ from the admitted run"
        )
    if saved["behavior"] != current["behavior"]:
        raise ValueError(
            f"resumed behavior differs from the saved run "
            f"({saved['behavior']} -> {current['behavior']})"
        )
    if saved["policy_input"] != current["policy_input"]:
        raise ValueError(
            "resumed policy architecture or input differs from the saved run"
        )
