"""Bind a writer's expanded card programs and learned tables to the running world.

Runtime joins use the running vocabulary. Retired rows follow that vocabulary
so that a stored program can still read every vector it was trained with.
"""

from __future__ import annotations

from collections.abc import Mapping, Sequence
from dataclasses import dataclass

import numpy as np

from manabot.semantic.learning import TOKEN_KINDS
import managym


@dataclass(frozen=True)
class RowBinding:
    """Writer row of each bound row, or -1 for a key the writer never learned.

    A new spelling can borrow another row's weights without its Adam history.
    """

    sources: np.ndarray
    weight_seeds: tuple[tuple[int, int], ...] = ()

    def weights(self, values: np.ndarray) -> np.ndarray:
        sources = self.sources.copy()
        for target, source in self.weight_seeds:
            sources[target] = source
        bound = values[sources]
        missing = sources < 0
        if missing.any():
            bound[missing] = values[1:].mean(axis=0)
        return bound


def packed(kind: int, value: int) -> int:
    return (kind << 32) | (value & 0xFFFFFFFF)


def catalog_key(kind: int, name: str) -> int:
    return packed(kind, managym.catalog_token_value(name))


def renamed_name_texts() -> list[tuple[int, int]]:
    """Text token keys `(old, new)` of each renamed record name.

    A name is also emitted as text (a departed object's name in last known
    information). When the old spelling stays live as other text, such as the
    bare subtype `Ally` of the token now named `Ally Token` (CR 111.4), no
    token rename applies, so binding seeds the new text from the old."""
    _, records = managym.catalog_token_renames()
    text = TOKEN_KINDS["text"]
    return [
        (catalog_key(text, old), catalog_key(text, new))
        for space, old, new in records
        if space == "name" and new is not None
    ]


def catalog_program_rows(
    stored: Sequence[str], current: Sequence[str], program_count: int
) -> dict[int, int]:
    """Join stored card programs to running rows by definition key."""
    if len(stored) != program_count or len(set(stored)) != len(stored):
        raise ValueError("writer catalog does not identify each stored program")
    now = {key: i for i, key in enumerate(current)}
    return {i: now[key] for i, key in enumerate(stored) if key in now}


def rebind_program_tokens(
    writer_rows: int,
    old: dict[str, np.ndarray],
    buffers: dict[str, np.ndarray],
    embedding_rows: int,
    programs: Mapping[int, int],
) -> RowBinding:
    """Update the program buffers in place and return the shared token row map."""
    move = np.full(embedding_rows, -1, dtype=np.int64)
    move[0] = 0

    def assign(target: int, source: int) -> None:
        if not 0 < source < writer_rows or move[target] not in (-1, source):
            raise ValueError(
                f"ambiguous or invalid learned token row {source} for runtime row {target}"
            )
        move[target] = source

    tokens, _ = managym.catalog_token_renames()
    changes = {
        catalog_key(kind, old_name): None
        if new_name is None
        else catalog_key(kind, new_name)
        for kind, old_name, new_name in tokens
    }
    keys, rows = "record_token_keys", "record_token_rows"
    runtime = dict(zip(buffers[keys].tolist(), buffers[rows].tolist(), strict=True))
    writer_keys, learned_rows = old[keys].tolist(), old[rows].tolist()
    learned = dict(zip(writer_keys, learned_rows, strict=True))
    # Several old names can converge on a live key. Use the first learned
    # predecessor in table order if the writer has no row for the live key.
    preferred: dict[int, int] = {}
    for before, after in changes.items():
        if after is not None and before in learned and before not in runtime:
            preferred.setdefault(after, before)
    unexplained: list[int] = []
    for key, row in zip(writer_keys, learned_rows, strict=True):
        kind, value = divmod(key, 1 << 32)
        if kind == TOKEN_KINDS["definition_ref"]:
            if value not in programs:
                raise ValueError(
                    f"missing referenced definition for writer row {value}"
                )
            key = packed(kind, programs[value])
            if key not in runtime:
                # The definition still exists but no running card references it.
                continue
        if key not in runtime:
            if key not in changes:
                unexplained.append(key)
                continue
            successor = changes[key]
            if successor is None or successor in learned or preferred[successor] != key:
                continue
            if successor not in runtime:
                raise ValueError(f"missing successor record_token key {successor}")
            key = successor
        assign(runtime[key], row)
    if unexplained:
        listed = ", ".join(map(str, unexplained))
        raise ValueError(
            f"unexplained record_token key {listed}; classify it in managym/src/cards/token_renames.rs"
        )
    seeds = {
        runtime[after]: learned[before]
        for before, after in renamed_name_texts()
        if before in learned and after in runtime
    }
    retained = np.flatnonzero(move != -1)
    writer_to_bound = np.full(writer_rows, -1, dtype=np.int64)
    writer_to_bound[move[retained]] = retained
    retired_rows = np.flatnonzero(writer_to_bound < 0)
    writer_to_bound[retired_rows] = np.arange(len(move), len(move) + len(retired_rows))
    # Stored programs keep their original row. Seed the new spelling only after
    # that mapping is fixed, and only if the writer never learned the new row.
    weight_seeds = tuple(
        (target, source) for target, source in seeds.items() if move[target] == -1
    )
    rows = RowBinding(np.concatenate((move, retired_rows)), weight_seeds)
    lengths = buffers["lengths"].copy()
    tokens = buffers["tokens"]
    width = max(tokens.shape[1], old["tokens"].shape[1])
    tokens = np.pad(tokens, ((0, 0), (0, width - tokens.shape[1])))
    for index, row in programs.items():
        length = int(old["lengths"][index])
        stored = old["tokens"][index, :length]
        if not 0 < length <= old["tokens"].shape[1] or np.any(
            (stored < 1) | (stored >= writer_rows)
        ):
            raise ValueError(f"invalid stored card program at row {index}")
        stored = writer_to_bound[stored]
        tokens[row].fill(0)
        tokens[row, :length] = stored
        lengths[row] = length
    buffers.update(tokens=tokens, lengths=lengths)
    return rows
