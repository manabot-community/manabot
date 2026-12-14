"""Bind packed policy rows to shared runtime programs and card rules.

Node, offer and edge references select rows in one embedding table. The
card bank supplies one row per visible definition. Runtime text and card
rules share the contextual program encoder.
"""

from __future__ import annotations

from collections.abc import Callable, Iterator, Sequence
from dataclasses import dataclass
from functools import cache, cached_property
from itertools import accumulate
from typing import NamedTuple

import numpy as np

from manabot.policy.config import Encoder
from manabot.policy.prepare import Prepared
from manabot.policy.readings import (
    ColumnKind,
    ColumnReading,
    kind_reading,
    signed_log,
)
from manabot.policy.rows import PackedInputs, PolicyRow, PolicyRows
from manabot.semantic.learning import TOKEN_KINDS
import managym
from managym._managym import (
    _PackedInputs,
    _PolicyInput,
    _PreparedBuffer,
    _Preparer,
    _ProgramCatalog,
)

type Word = tuple[int, int]
type Program = tuple[Word, ...]
type InputColumns = tuple[
    tuple[Word, tuple[tuple[str, str, int | None, int | None], ...]], ...
]
_NUMBER_KINDS = (TOKEN_KINDS["integer"], TOKEN_KINDS["boolean"])
_DEFINITION = TOKEN_KINDS["definition_ref"]


@dataclass(frozen=True)
class ProgramCatalog:
    """Installed word rows and card rules shared by both card frame layouts."""

    words: dict[Word, int]
    card_rules: tuple[tuple[Program, ...], ...]

    def __reduce__(self):
        # Rust handles cached below are not copyable; rebuild them on demand.
        return ProgramCatalog, (self.words, self.card_rules)

    @cached_property
    def ordered_words(self) -> tuple[Word, ...]:
        return tuple(sorted(self.words, key=self.words.__getitem__))

    @cached_property
    def binding(self) -> _ProgramCatalog:
        return _ProgramCatalog(
            self.words, self.card_rules, signed_log(np.arange(256)).tolist()
        )

    @cached_property
    def card_bank(self) -> tuple[tuple[Program, ...], ...]:
        return tuple(
            tuple(tuple(program) for program in rules)
            for rules in self.binding.card_bank()
        )


@dataclass(frozen=True)
class Vocabulary:
    catalog: ProgramCatalog
    card_frames: bool

    def __reduce__(self):
        return Vocabulary, (self.catalog, self.card_frames)

    @cached_property
    def columns(self) -> dict[Word, tuple[ColumnReading, ...]]:
        return {
            kind: tuple(kind_reading(ColumnKind(*field)) for field in fields)
            for kind, fields in input_columns(self.card_frames)
        }

    @cached_property
    def viewer_column(self) -> tuple[Word, int]:
        return next(
            (kind, column)
            for kind, fields in input_columns(self.card_frames)
            for column, (name, *_) in enumerate(fields)
            if name == "is_viewer"
        )

    @cached_property
    def preparer(self) -> _Preparer:
        return _Preparer(
            self.catalog.binding,
            [
                (kind, tuple(map(str, readings)))
                for kind, readings in self.columns.items()
            ],
            self.viewer_column,
            self.card_frames,
        )


@cache
def program_catalog() -> ProgramCatalog:
    catalog = managym.catalog_tokens()
    tokens = tuple(zip(catalog["token_kind"], catalog["token_value"], strict=True))
    words = set(tokens)
    words.update((kind, value) for kind, _, value in managym.runtime_tokens())
    words.update(_PolicyInput.words())
    categories = {
        word for word in words if word[0] not in (*_NUMBER_KINDS, _DEFINITION)
    }
    categories.update((kind, 0) for kind in (*_NUMBER_KINDS, _DEFINITION))

    def spans(offsets: list[int]) -> list[Program]:
        return [tokens[start:end] for start, end in zip(offsets, offsets[1:])]

    characteristics = spans(catalog["definition_offsets"])
    abilities = spans(catalog["program_offsets"])
    offsets = catalog["definition_program_offsets"]
    abilities_by_card = catalog["definition_program_rows"]
    return ProgramCatalog(
        {word: row for row, word in enumerate(sorted(categories))},
        tuple(
            (
                text,
                *(
                    abilities[i]
                    for i in abilities_by_card[offsets[row] : offsets[row + 1]]
                ),
            )
            for row, text in enumerate(characteristics)
        ),
    )


@cache
def input_columns(card_frames: bool) -> InputColumns:
    return tuple(
        (kind, tuple(fields)) for kind, fields in _PolicyInput.columns(card_frames)
    )


@cache
def program_vocabulary(card_frames: bool = False) -> Vocabulary:
    return Vocabulary(program_catalog(), card_frames)


class JaggedPrograms[A](NamedTuple):
    """Long programs packed in program order, with positions restarting at zero."""

    gather: A  # Indices into the flat token table.
    offsets: A  # Cumulative program lengths with a leading zero.
    positions: A
    lengths: tuple[int, ...]  # Host metadata for attention dispatch.


class RecurrentPrograms[A](NamedTuple):
    """Long program tokens in GRU step order and the live batch size per step."""

    gather: A
    sizes: tuple[int, ...]


class ProgramTable[A](NamedTuple):
    words: A
    numbers: A
    schedule: JaggedPrograms[A] | RecurrentPrograms[A] | None
    pool_tokens: A
    pool_offsets: A
    divisor: A
    card_definitions: tuple[int, ...]
    card_rows: A
    card_batch: CardBatch[A] | None = None


class CardBatch[A](NamedTuple):
    """Map each pooled program occurrence to its definition's slot."""

    programs: ProgramTable[A]
    program_rows: A
    card_slots: A


@dataclass(frozen=True)
class InputGraph[A]:
    # Gather each distinct program once per use, then sum at its owning node.
    node_text: A
    text_node: A
    node_kind: A
    node_count: A
    node_card: A  # One card vector row per node, or the empty row (0).
    # One matrix per native column set, with its destinations in the shared sequence.
    value_nodes: tuple[A, ...]
    node_values: tuple[A, ...]
    edge_source: A
    edge_target: A
    edge_span: A
    edge_label: A
    edge_literal: A
    edge_kind: A
    edge_slot: A
    edge_offered: A
    # Gather the scored edges in action order from the same table used by the trunk.
    offer_edges: A


@dataclass(frozen=True)
class PolicyInput[A](InputGraph[A]):
    viewer_player: int
    turn: int
    actions: tuple[int, ...]
    programs: ProgramTable[A]


@dataclass(frozen=True)
class InputBatch[A](InputGraph[A]):
    """One execution chunk in a shared node and edge coordinate space."""

    node_offsets: A
    node_lengths: tuple[int, ...]
    node_games: A
    viewer_players: A
    turns: A


def pack_nodes[A](
    inputs: Sequence[PolicyInput[A]],
    concatenate: Callable[[tuple[A, ...]], A],
    indices: Callable[[np.ndarray], A],
) -> InputBatch[A]:
    """Rebase joins after selection, which can reorder or repeat native rows."""
    lengths = tuple(len(item.node_kind) for item in inputs)
    offsets = tuple(accumulate(lengths, initial=0))
    positions = offsets[:-1]
    edges = tuple(accumulate((len(item.edge_source) for item in inputs), initial=0))[
        :-1
    ]
    return InputBatch(
        node_text=concatenate(tuple(s.node_text for s in inputs)),
        text_node=concatenate(
            tuple(s.text_node + i for s, i in zip(inputs, positions, strict=True))
        ),
        node_kind=concatenate(tuple(s.node_kind for s in inputs)),
        node_count=concatenate(tuple(s.node_count for s in inputs)),
        node_card=concatenate(tuple(s.node_card for s in inputs)),
        value_nodes=tuple(
            concatenate(
                tuple(group + i for group, i in zip(groups, positions, strict=True))
            )
            for groups in zip(*(s.value_nodes for s in inputs), strict=True)
        ),
        node_values=tuple(
            concatenate(groups)
            for groups in zip(*(s.node_values for s in inputs), strict=True)
        ),
        edge_source=concatenate(
            tuple(s.edge_source + i for s, i in zip(inputs, positions, strict=True))
        ),
        edge_target=concatenate(
            tuple(s.edge_target + i for s, i in zip(inputs, positions, strict=True))
        ),
        edge_span=concatenate(tuple(s.edge_span for s in inputs)),
        edge_label=concatenate(tuple(s.edge_label for s in inputs)),
        edge_literal=concatenate(tuple(s.edge_literal for s in inputs)),
        edge_kind=concatenate(tuple(s.edge_kind for s in inputs)),
        edge_slot=concatenate(tuple(s.edge_slot for s in inputs)),
        edge_offered=concatenate(tuple(s.edge_offered for s in inputs)),
        offer_edges=concatenate(
            tuple(s.offer_edges + i for s, i in zip(inputs, edges, strict=True))
        ),
        node_offsets=indices(np.asarray(offsets, dtype=np.int64)),
        node_lengths=lengths,
        node_games=indices(np.repeat(np.arange(len(inputs), dtype=np.int64), lengths)),
        viewer_players=indices(
            np.asarray(
                [s.viewer_player + i for s, i in zip(inputs, positions, strict=True)],
                dtype=np.int64,
            )
        ),
        turns=indices(
            np.asarray(
                [s.turn + i for s, i in zip(inputs, positions, strict=True)],
                dtype=np.int64,
            )
        ),
    )


_SLAB_DTYPES = tuple(map(np.dtype, (np.float32, np.int64, np.bool_)))


def _slab_arrays(
    buffers: Sequence[_PreparedBuffer],
    descriptions: Sequence[tuple[str, int, int, Sequence[int]]],
) -> dict[str, np.ndarray]:
    arrays = {}
    for name, dtype, start, shape in descriptions:
        kind = _SLAB_DTYPES[dtype]
        arrays[name] = np.ndarray(
            shape, dtype=kind, buffer=buffers[dtype], offset=start * kind.itemsize
        )
    return arrays


def _program_table[A](
    arrays: dict[str, np.ndarray],
    prefix: str,
    steps: Sequence[int],
    encoder: Encoder,
    array: Callable[[np.ndarray], A],
    *,
    card_definitions: tuple[int, ...] = (),
    card_batch: CardBatch[A] | None = None,
) -> ProgramTable[A]:
    def get(name: str) -> A:
        return array(arrays[f"{prefix}/{name}"])

    schedule = None
    if steps:
        schedule = (
            JaggedPrograms(
                get("gather"), get("offsets"), get("positions"), tuple(steps)
            )
            if encoder == "transformer"
            else RecurrentPrograms(get("gather"), tuple(steps))
        )
    return ProgramTable(
        get("words"),
        get("numbers"),
        schedule,
        get("pool_tokens"),
        get("pool_offsets"),
        get("divisor"),
        card_definitions,
        get("card_rows"),
        card_batch,
    )


def _card_batch[A](
    arrays: dict[str, np.ndarray],
    steps: Sequence[int],
    encoder: Encoder,
    array: Callable[[np.ndarray], A],
) -> CardBatch[A]:
    return CardBatch(
        _program_table(arrays, "cards/programs", steps, encoder, array),
        array(arrays["cards/program_rows"]),
        array(arrays["cards/card_slots"]),
    )


def prepare_card_batch[A](
    definitions: tuple[int, ...],
    catalog: ProgramCatalog,
    array: Callable[[np.ndarray], A],
    encoder: Encoder,
) -> CardBatch[A]:
    """Pack each distinct card program across the requested definitions."""
    buffers, descriptions, steps = catalog.binding.prepare_card_batch(
        definitions, encoder
    )
    return _card_batch(_slab_arrays(buffers, descriptions), steps, encoder, array)


def _prepare_batch[A](
    rows: PolicyRows,
    vocabulary: Vocabulary,
    array: Callable[[np.ndarray], A],
    encoder: Encoder,
    prepare_cards: bool,
) -> tuple[InputBatch[np.ndarray], np.ndarray, np.ndarray, ProgramTable[A]]:
    owner_indexes: dict[_PackedInputs, int] = {}
    selection = [
        (owner_indexes.setdefault(row.batch.handle, len(owner_indexes)), row.index)
        for row in rows.inputs
    ]
    buffers, descriptions, node_lengths, steps, definitions, card_steps = (
        vocabulary.preparer.prepare_rows(
            list(owner_indexes), selection, rows.action_capacity, encoder, prepare_cards
        )
    )
    arrays = _slab_arrays(buffers, descriptions)
    kinds = range(len(vocabulary.columns))
    graph = InputBatch(
        node_text=arrays["node_text"],
        text_node=arrays["text_node"],
        node_kind=arrays["node_kind"],
        node_count=arrays["node_count"],
        node_card=arrays["node_card"],
        value_nodes=tuple(arrays[f"value_nodes/{kind}"] for kind in kinds),
        node_values=tuple(arrays[f"node_values/{kind}"] for kind in kinds),
        edge_source=arrays["edge_source"],
        edge_target=arrays["edge_target"],
        edge_span=arrays["edge_span"],
        edge_label=arrays["edge_label"],
        edge_literal=arrays["edge_literal"],
        edge_kind=arrays["edge_kind"],
        edge_slot=arrays["edge_slot"],
        edge_offered=arrays["edge_offered"],
        offer_edges=arrays["offer_edges"],
        node_offsets=arrays["node_offsets"],
        node_lengths=tuple(node_lengths),
        node_games=arrays["node_games"],
        viewer_players=arrays["viewer_players"],
        turns=arrays["turns"],
    )
    programs = _program_table(
        arrays,
        "programs",
        steps,
        encoder,
        array,
        card_definitions=tuple(definitions),
        card_batch=(
            None
            if card_steps is None
            else _card_batch(arrays, card_steps, encoder, array)
        ),
    )
    return graph, arrays["legal"], arrays["offer_slots"], programs


def prepare_rows(
    rows: PolicyRows,
    vocabulary: Vocabulary,
    *,
    encoder: Encoder,
    prepare_cards: bool = True,
    allow_empty_actions: bool = False,
) -> Prepared[np.ndarray]:
    rows.check_action_support(allow_empty=allow_empty_actions)
    if not rows.inputs:
        raise IndexError("tuple index out of range")
    graph, legal, offer_slots, programs = _prepare_batch(
        rows, vocabulary, np.asarray, encoder, prepare_cards
    )
    return Prepared(len(rows), legal, graph, programs, offer_slots)


def prepare[A](
    inputs: Sequence[_PolicyInput | PolicyRow],
    vocabulary: Vocabulary,
    array: Callable[[np.ndarray], A],
    *,
    encoder: Encoder,
    prepare_cards: bool = True,
) -> list[PolicyInput[A]]:
    if not inputs:
        return []
    projected = [item for item in inputs if isinstance(item, _PolicyInput)]
    packed: Iterator[PolicyRow] = iter(())
    if projected:
        batch = PackedInputs.from_inputs(projected)
        packed = (batch.row(i) for i in range(len(projected)))
    selected = tuple(
        item if isinstance(item, PolicyRow) else next(packed) for item in inputs
    )
    capacity = max(row.action_count for row in selected)
    graph, _, offer_slots, programs = _prepare_batch(
        PolicyRows(selected, capacity), vocabulary, array, encoder, prepare_cards
    )

    # The scalar interface uses local coordinates and shares the batch program table.
    edge_offsets = tuple(accumulate((len(row.edges) for row in selected), initial=0))
    text_offsets = graph.text_node.searchsorted(graph.node_offsets)
    offer_offsets = graph.offer_edges.searchsorted(edge_offsets)
    value_offsets = tuple(
        nodes.searchsorted(graph.node_offsets) for nodes in graph.value_nodes
    )
    result = []
    for game, node_start in enumerate(graph.node_offsets[:-1]):
        edge_start = edge_offsets[game]
        nodes = slice(node_start, graph.node_offsets[game + 1])
        edges = slice(edge_start, edge_offsets[game + 1])
        text = slice(text_offsets[game], text_offsets[game + 1])
        offers = slice(offer_offsets[game], offer_offsets[game + 1])
        values = tuple(
            slice(offsets[game], offsets[game + 1]) for offsets in value_offsets
        )
        result.append(
            PolicyInput(
                node_text=array(graph.node_text[text]),
                text_node=array(graph.text_node[text] - node_start),
                node_kind=array(graph.node_kind[nodes]),
                node_count=array(graph.node_count[nodes]),
                node_card=array(graph.node_card[nodes]),
                value_nodes=tuple(
                    array(group[rows] - node_start)
                    for group, rows in zip(graph.value_nodes, values, strict=True)
                ),
                node_values=tuple(
                    array(group[rows])
                    for group, rows in zip(graph.node_values, values, strict=True)
                ),
                edge_source=array(graph.edge_source[edges] - node_start),
                edge_target=array(graph.edge_target[edges] - node_start),
                edge_span=array(graph.edge_span[edges]),
                edge_label=array(graph.edge_label[edges]),
                edge_literal=array(graph.edge_literal[edges]),
                edge_kind=array(graph.edge_kind[edges]),
                edge_slot=array(graph.edge_slot[edges]),
                edge_offered=array(graph.edge_offered[edges]),
                offer_edges=array(graph.offer_edges[offers] - edge_start),
                viewer_player=int(graph.viewer_players[game] - node_start),
                turn=int(graph.turns[game] - node_start),
                actions=tuple((offer_slots[offers] - game * capacity).tolist()),
                programs=programs,
            )
        )
    return result
