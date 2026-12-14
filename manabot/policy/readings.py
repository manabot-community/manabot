"""Numeric projections of native graph columns, shared by both backends."""

from collections.abc import Sequence
from dataclasses import dataclass
from enum import StrEnum

import numpy as np

Array = np.ndarray


class Reading(StrEnum):
    """What preparation does with one column. Names are stored in checkpoints."""

    AS_IS = "as_is"  # the value as stored
    # Sized (`Sized`): n + 1 flags, one per code 1..n then one for "above n";
    # 0 (absent) sets none.
    ONE_HOT = "one_hot"
    # Sized: a column stored in tenths as stored, then n flags for the true
    # value being at least 1..n; a negative value sets none.
    STEPS = "steps"
    LOG = "log"  # sign(x) * log1p(|x|) / 10
    RANK = "rank"  # rank / 128, independent of any row capacity
    GATHER = "gather"  # an object join; never a number
    LOOKUP = "lookup"


SIZED = frozenset({Reading.ONE_HOT, Reading.STEPS})


@dataclass(frozen=True)
class Sized:
    """A reading that needs a size, stored as `name:size`. The size is
    recorded, so a stored model keeps its width when a category grows."""

    reading: Reading
    size: int

    def __post_init__(self) -> None:
        if self.reading not in SIZED or self.size < 1:
            raise ValueError(f"no sized reading {self.reading}:{self.size}")

    def __str__(self) -> str:
        return f"{self.reading}:{self.size}"


type ColumnReading = Reading | Sized

# Every rank divides by this, whatever the capacity of its rows.
RANK_SCALE = 128
# A selector's one-hot size: indexes 1..15, then "above 15".
SELECTOR_SIZE = 15
# Threshold flags of a column stored in tenths: at least 1..8.
TENTHS_STEPS = 8
# Unsized readings `read_numeric` applies, one input each; the others are
# joins or belong to their buffer's own code.
NUMERIC = frozenset(
    {
        Reading.AS_IS,
        Reading.LOG,
        Reading.RANK,
    }
)


@dataclass(frozen=True)
class ColumnKind:
    """One published column: its name, native kind, encoder divisor and, for a
    category, its largest code."""

    name: str
    kind: str
    scale: int | None
    size: int | None = None


def kind_reading(column: ColumnKind) -> ColumnReading:
    """The reading a fresh model gives a column of this kind.

    Raises for a kind the rule does not know, or a category without its size,
    so a new native kind stops a fresh model from building until it is given a
    reading here.
    """
    scale = column.scale
    match column.kind:
        case "flag":
            return Reading.AS_IS
        case "count" | "number" if scale == 10:
            return Sized(Reading.STEPS, TENTHS_STEPS)
        case "count" | "number" | "mana" if scale is not None:
            return Reading.AS_IS if scale > 1 else Reading.LOG
        case "rank":
            return Reading.RANK
        case "category" if column.size is not None:
            return Sized(Reading.ONE_HOT, column.size)
        case "selector":
            return Sized(Reading.ONE_HOT, SELECTOR_SIZE)
        case "position":
            return Reading.LOG
        case "reference":
            return Reading.GATHER
        case "id":
            return Reading.LOOKUP
    raise ValueError(
        f"no reading for column {column.name} of kind {column.kind!r} "
        f"(scale {scale}, size {column.size})"
    )


def signed_log(values: Array) -> Array:
    """sign(x) * log1p(|x|) / 10 in float64, returned as float32."""
    values = np.asarray(values, dtype=np.float64)
    return (np.sign(values) * np.log1p(np.abs(values)) / 10).astype(np.float32)


def input_width(reading: ColumnReading) -> int:
    """How many projection inputs a column becomes; 0 when it is not numeric."""
    if isinstance(reading, Sized):
        return reading.size + 1
    return int(reading in NUMERIC)


def read_numeric(values: Array, readings: Sequence[ColumnReading]) -> Array:
    """Project diagnostic edits and reference rows in the checkpoint's column order."""
    out = np.empty((*values.shape[:-1], sum(map(input_width, readings))), np.float32)
    start = 0
    for index, reading in enumerate(readings):
        width = input_width(reading)
        if not width:
            continue
        target = out[..., start : start + width]
        start += width
        stored = values[..., index]
        if isinstance(reading, Sized):
            if reading.reading is Reading.STEPS:
                target[..., 0] = stored
                count = np.rint(stored.astype(np.float64) * 10)
                target[..., 1:] = count[..., None] >= np.arange(1, width)
            else:
                code = np.trunc(np.clip(stored, 0, width))
                target[...] = code[..., None] == np.arange(1, width + 1)
            continue

        column = stored.astype(np.float32, copy=False)
        if reading is Reading.LOG:
            column = signed_log(column)
        elif reading is Reading.RANK:
            column = column / np.float32(RANK_SCALE)
        target[..., 0] = column
    return out
