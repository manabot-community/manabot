"""Frozen MTGTop8 appearances, split by maindeck similarity before admission.

A component stays together even if the current engine rejects a bridge list.
Training balances admitted archetypes by LCM replication across each
archetype's admitted training lists. Evaluation can group the same records by
cluster_id without counting repeated finishes as independent decks.
"""

from __future__ import annotations

from collections import Counter
from collections.abc import Sequence
from dataclasses import dataclass
from functools import cache
from hashlib import sha256
from math import lcm
import os
from pathlib import Path
from typing import TYPE_CHECKING, Literal

from etude.spec import Input
from pydantic import Field, model_validator

from manabot.data import ROOT, load_manifest
from manabot.infra.identity import SHA256_PATTERN, StrictModel
from manabot.pools import Count, Population
from manabot.recipes import limited_pools
import managym

if TYPE_CHECKING:
    from manabot.training.deck_schedule import DeckSchedule
    from manabot.training.decks import UniformDecks

STANDARD_CORPUS = "experiments/data/standard/corpus-v1/corpus.json"
ANCHOR_SETS: tuple[Population, ...] = ("FDN", "TLA", "FIN", "VOW")
StandardSplit = Literal["train", "held_out_archetype", "held_out_late"]
MacroBucket = Literal["aggro", "midrange_combo", "control"]

_UNSEEN = {"Dimir Aggro", "Orzhov Amalia", "UW Control"}
_LATE = {"95253", "95255", "95486"}

# The first link in each event was a navigation arrow. Preserve that raw label
# and identify the shell from its cards, independently of the event ordering.
_ARROWS = {
    "912137": "Selesnya Aggro",
    "915390": "Dimir Aggro",
    "913714": "UW Control",
    "922673": "Dimir Control",
    "924384": "4/5C Control",
    "922645": "Red Deck Wins",
}
_MACROS: dict[str, MacroBucket] = {
    "4/5C Control": "control",
    "Dimir Control": "control",
    "UW Control": "control",
    "Azorius Momo": "aggro",
    "Boros Aggro": "aggro",
    "Boros Dwarves": "aggro",
    "Boros Momo": "aggro",
    "Boros Pixie": "aggro",
    "Boros Tokens": "aggro",
    "Dimir Aggro": "aggro",
    "Grixis Aggro": "aggro",
    "Gruul Aggro": "aggro",
    "Izzet Prowess": "aggro",
    "Mono Green Aggro": "aggro",
    "Mono Green Landfall": "aggro",
    "Red Deck Wins": "aggro",
    "Selesnya Aggro": "aggro",
    "Selesnya Landfall": "aggro",
    "UR Aggro": "aggro",
    "Bant Airbending": "midrange_combo",
    "Izzet Mission": "midrange_combo",
    "Izzet Spellementals": "midrange_combo",
    "Jund Sacrifice": "midrange_combo",
    "Orzhov Amalia": "midrange_combo",
}


class TournamentList(StrictModel):
    deck_id: str = Field(pattern=r"^[0-9]+$")
    event_id: str = Field(pattern=r"^[0-9]+$")
    event_label: str = Field(min_length=1)
    weight: Count
    source_label: str
    main: dict[str, Count]
    sideboard: dict[str, Count]

    @model_validator(mode="after")
    def valid_boards(self) -> TournamentList:
        if sum(self.main.values()) != 60 or sum(self.sideboard.values()) > 15:
            raise ValueError(f"{self.deck_id}: expected 60 main and at most 15 side")
        return self


class StandardDeck(TournamentList):
    archetype: str
    macro: MacroBucket
    cluster_id: str
    split: StandardSplit


def swap_distance(left: TournamentList, right: TournamentList) -> int:
    """Copies replaced between two 60-card maindecks, ignoring sideboards."""
    return sum(max(0, n - right.main.get(card, 0)) for card, n in left.main.items())


def _archetype(entry: TournamentList) -> str:
    name = entry.source_label.strip()
    if name == "→":
        name = _ARROWS.get(entry.deck_id, name)
    if name not in _MACROS:
        raise ValueError(f"{entry.deck_id}: unclassified {entry.source_label!r}")
    return name


def _partition(entries: Sequence[TournamentList]) -> tuple[StandardDeck, ...]:
    remaining = {entry.deck_id: entry for entry in entries}
    if len(remaining) != len(entries):
        raise ValueError("duplicate MTGTop8 deck ID")
    decks = []
    for root in sorted(remaining, key=int):
        if root not in remaining:
            continue
        # Grow through every neighbor, including bridges the engine may reject.
        component = [remaining.pop(root)]
        for member in component:
            for candidate in list(remaining.values()):
                if swap_distance(member, candidate) <= 4:
                    component.append(remaining.pop(candidate.deck_id))

        names = [_archetype(entry) for entry in component]
        unseen = [name in _UNSEEN for name in names]
        split: StandardSplit = "train"
        if all(unseen):
            split = "held_out_archetype"
        elif any(unseen):
            raise ValueError(f"cluster {root} crosses the unseen archetype boundary")
        elif all(entry.event_id in _LATE for entry in component):
            split = "held_out_late"
        for entry, name in zip(component, names, strict=True):
            decks.append(
                StandardDeck(
                    **entry.model_dump(include=set(TournamentList.model_fields)),
                    archetype=name,
                    macro=_MACROS[name],
                    cluster_id=root,
                    split=split,
                )
            )
    return tuple(sorted(decks, key=lambda deck: int(deck.deck_id)))


class StandardCorpus(StrictModel):
    source_sha256: str = Field(pattern=SHA256_PATTERN)
    decks: tuple[StandardDeck, ...] = Field(min_length=1)

    @classmethod
    def from_lists(
        cls, entries: Sequence[TournamentList], source_sha256: str
    ) -> StandardCorpus:
        return cls(source_sha256=source_sha256, decks=_partition(entries))

    @model_validator(mode="after")
    def frozen_split(self) -> StandardCorpus:
        if self.decks != _partition(self.decks):
            raise ValueError(
                "Standard labels, clusters or splits differ from the frozen partition"
            )
        return self


@cache
def standard_corpus_input() -> Input:
    entry = load_manifest().files[STANDARD_CORPUS]
    return Input(
        name="standard.json",
        key=f"sha256/{entry.sha256}",
        sha256=entry.sha256,
        size_bytes=entry.bytes,
        uri=(ROOT / STANDARD_CORPUS).as_uri(),
    )


def load_standard_corpus() -> StandardCorpus:
    source = standard_corpus_input()
    directory = os.environ.get("ETUDE_INPUTS_DIR")
    path = Path(directory) / source.name if directory else ROOT / STANDARD_CORPUS
    try:
        data = path.read_bytes()
    except FileNotFoundError as error:
        raise FileNotFoundError(
            f"{path} missing. Run python -m manabot.data fetch {STANDARD_CORPUS}"
        ) from error
    if sha256(data).hexdigest() != source.sha256:
        raise ValueError(f"Standard corpus SHA-256 mismatch for {path}")
    return StandardCorpus.model_validate_json(data)


@dataclass(frozen=True)
class StandardAdmission:
    admitted: tuple[StandardDeck, ...]
    rejected: dict[str, tuple[managym.DeckIssue, ...]]


def admit_standard_corpus(
    corpus: StandardCorpus, *, include_sideboard: bool = False
) -> StandardAdmission:
    lists = []
    for deck in corpus.decks:
        lines = [f"{n} {card}" for card, n in deck.main.items()]
        if include_sideboard:
            lines.append("Sideboard")
            lines.extend(f"{n} {card}" for card, n in deck.sideboard.items())
        lists.append((deck.deck_id, managym.Decklist("\n".join(lines))))
    try:
        managym.admit_decklists(lists)
    except managym.DeckImportError as error:
        # Batch admission reports every failing label, including sideboard issues.
        rejected = {key: tuple(deck.issues) for key, deck in error.decklists.items()}
        admitted = tuple(d for d in corpus.decks if d.deck_id not in rejected)
        return StandardAdmission(admitted, rejected)
    return StandardAdmission(corpus.decks, {})


def build_standard_training_roster(
    admission: StandardAdmission, *, mixed: bool = False
) -> tuple[UniformDecks, DeckSchedule | None]:
    """Build the closed deck source and its aligned self-play schedule.

    Every admitted training archetype receives equal selection weight, split
    uniformly across its admitted training lists via LCM integer replication in
    deterministic deck-ID order.
    """
    from manabot.training.deck_schedule import DeckSchedule, DeckStage
    from manabot.training.decks import UniformDecks

    train = [entry for entry in admission.admitted if entry.split == "train"]
    archetype_counts = Counter(entry.archetype for entry in train)
    per_archetype = lcm(*archetype_counts.values()) if archetype_counts else 0
    decks = []
    ids = []
    for entry in train:
        copies = per_archetype // archetype_counts[entry.archetype]
        deck = managym.Deck(entry.main)
        decks.extend([deck] * copies)
        ids.extend(f"standard:{entry.deck_id}:{i}" for i in range(copies))
    sizes = [len(decks)]
    schedule = None
    if mixed:
        schedule = DeckSchedule(
            groups=("standard", *ANCHOR_SETS),
            stages=(DeckStage(name="mixed", weights=(0.8, 0.05, 0.05, 0.05, 0.05)),),
            same_group_prob=1.0,
        )
        for population in ANCHOR_SETS:
            pools = limited_pools.playable_population_pools(population, "train")
            sizes.append(len(pools))
            decks.extend(limited_pools.deck(pool) for pool in pools)
            ids.extend(f"{population}:{pool.id}" for pool in pools)
    return UniformDecks(
        decks=tuple(decks),
        entry_ids=tuple(ids),
        group_sizes=tuple(sizes),
        sampling="uniform-independent-v1",
        decklists="closed",
    ), schedule
