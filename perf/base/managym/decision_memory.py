"""Read-only viewer decision records, reconstructed from native projections.

These values carry historical snapshots. They confer no execution authority and
must never be refreshed by looking up an appearance in the current game.
"""

from typing import Annotated

from pydantic import BaseModel, ConfigDict, Field, TypeAdapter

UnsignedWord = Annotated[int, Field(ge=0, le=0xFFFFFFFF)]
SignedWord = Annotated[int, Field(ge=-(1 << 31), le=(1 << 31) - 1)]
BoardCounts = tuple[
    UnsignedWord,
    UnsignedWord,
    UnsignedWord,
    UnsignedWord,
    UnsignedWord,
    UnsignedWord,
    UnsignedWord,
    UnsignedWord,
]


class _Record(BaseModel):
    model_config = ConfigDict(extra="forbid", frozen=True, strict=True)


class DecisionReference(_Record):
    role: Annotated[int, Field(ge=0, le=2)]
    definition: UnsignedWord | None
    appearance: UnsignedWord | None
    name: str | None
    description: str
    power: SignedWord
    toughness: SignedWord
    tapped: bool
    ready: bool
    attacking: bool
    blocking: bool
    program: list[tuple[Annotated[int, Field(ge=1, le=9)], SignedWord]]
    mana: list[
        tuple[
            UnsignedWord,
            UnsignedWord,
            UnsignedWord,
            UnsignedWord,
            UnsignedWord,
            UnsignedWord,
        ]
    ]


class DecisionContext(_Record):
    turn: UnsignedWord
    phase: Annotated[int, Field(ge=0, le=4)]
    step: Annotated[int, Field(ge=0, le=11)]
    life: tuple[SignedWord, SignedWord]
    hand: tuple[UnsignedWord, UnsignedWord]
    board_counts: tuple[BoardCounts, BoardCounts]
    mana_sources: list[DecisionReference]


class PublicChoice(_Record):
    kind: str | None
    mode: UnsignedWord | None
    ability: UnsignedWord | None
    named: str | None
    name_row: UnsignedWord | None
    declared: bool | None
    references: list[DecisionReference]


class DecisionRecord(_Record):
    actor: Annotated[int, Field(ge=1, le=2)]
    ordinal: UnsignedWord
    first_position: UnsignedWord
    last_position: UnsignedWord
    count: UnsignedWord
    kind: str
    context: DecisionContext
    response: list[DecisionReference]
    choice: PublicChoice


_LOG = TypeAdapter(list[DecisionRecord])


def read_records(source: str) -> list[DecisionRecord]:
    """Validate serialized native or retained viewer records once at the boundary."""
    return _LOG.validate_json(source)
