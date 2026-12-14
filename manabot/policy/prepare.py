"""Host-side features and integer indexes shared by all policy backends.

The native preparer writes one graph, a program table and a mapping from
offered edges to legal action slots for each batch.
"""

from collections.abc import Sequence
from dataclasses import dataclass, field
from typing import TYPE_CHECKING

import numpy as np

from manabot.policy.rows import ACTION_TYPE_DIM, PolicyRows

if TYPE_CHECKING:
    from manabot.policy.input import InputBatch, ProgramTable

__all__ = [
    "Prepared",
    "reference_distribution",
]

Array = np.ndarray


@dataclass(frozen=True)
class Packed[A]:
    """Variable-length sequences over a flat token table, packed step-major.

    Sequences are sorted by descending length (PyTorch's packing order). Step t
    reads `sizes[t]` live sequences, the prefix of that order. `gather` is the
    flat token of each packed row; `unpack` the packed row of each token;
    `restore` each original sequence's position in the sorted order. `lengths`
    keeps the original sequence boundaries on the host, including after transfer.
    """

    gather: A
    sizes: tuple[int, ...] = field(metadata={"host_only": True})
    unpack: A
    restore: A
    lengths: tuple[int, ...] = field(metadata={"host_only": True})


def pack(
    lengths: Sequence[int] | Array,
) -> Packed[Array]:
    """Schedule sequences in stable descending length order."""
    lengths = np.asarray(lengths, dtype=np.int64)
    offsets = np.concatenate(([0], np.cumsum(lengths)[:-1]))
    order = np.argsort(-lengths, kind="stable")
    ordered = lengths[order]
    sizes: list[int] = []
    gather: list[Array] = []
    for step in range(int(lengths.max(initial=0))):
        live = order[: int((ordered > step).sum())]
        sizes.append(len(live))
        gather.append(offsets[live] + step)
    flat = np.concatenate(gather) if gather else np.zeros(0, np.int64)
    unpack = np.empty_like(flat)
    unpack[flat] = np.arange(len(flat))
    restore = np.empty(len(order), dtype=np.int64)
    restore[order] = np.arange(len(order))
    return Packed(flat, tuple(sizes), unpack, restore, tuple(int(n) for n in lengths))


@dataclass(frozen=True)
class CatalogPrograms[A]:
    """Packed definition programs and their one-based output rows."""

    rows: A
    tokens: A
    schedule: Packed[A]


def catalog_programs(
    tokens: Array,
    lengths: Array,
    rows: Array,
) -> CatalogPrograms[Array]:
    selected_lengths = lengths[rows - 1]
    schedule = pack(selected_lengths)
    if len(rows):
        flat = np.concatenate(
            [
                tokens[row - 1, :length]
                for row, length in zip(rows, selected_lengths, strict=True)
            ]
        )
    else:
        flat = np.zeros(0, np.int64)
    return CatalogPrograms(rows, flat[schedule.gather], schedule)


@dataclass(frozen=True)
class Prepared[A]:
    """Packed policy inputs on the host or on the backend device."""

    batch: int
    legal: A
    graph: "InputBatch[A]"
    programs: "ProgramTable[A]"
    offer_slots: A


def reference_distribution(obs: PolicyRows, kind: str) -> Array:
    """Full-support KL reference [B,A], with zero mass off the legal offers."""
    if kind not in {"uniform", "action_type_uniform"}:
        raise ValueError(f"unknown reference: {kind}")
    counts = obs.action_counts
    rows = np.repeat(np.arange(len(obs)), counts)
    ends = counts.cumsum()
    slots = np.arange(counts.sum()) - np.repeat(ends - counts, counts)
    types = (
        obs.action_columns(rows, slots, range(ACTION_TYPE_DIM))
        if kind == "action_type_uniform"
        else None
    )
    return offer_probabilities((len(obs), obs.action_capacity), rows, slots, types)


def offer_probabilities(
    shape: tuple[int, int], rows: Array, slots: Array, types: Array | None
) -> Array:
    weights = np.zeros(shape, np.float32)
    if types is None:
        weights[rows, slots] = 1
    else:
        # Each type gets one unit of mass, shared by the offers of that type.
        groups = rows * types.shape[1] + types.argmax(-1)
        weights[rows, slots] = 1 / np.bincount(groups)[groups]
    total = weights.sum(axis=1, keepdims=True)
    if (total == 0).any():
        raise ValueError("reference requires at least one legal offer per row")
    return weights / total
