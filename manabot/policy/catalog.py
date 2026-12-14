"""Host lookup tables for encoding the running catalog and binding stored policies."""

from dataclasses import dataclass

import numpy as np

from manabot.semantic.learning import (
    FROZEN_VOCABULARY_LABELS,
    BoundSemanticPack,
    ContentPackBindingError,
)
import managym


def bind_policy_catalog(pack_key: str) -> BoundSemanticPack:
    """Bind the engine's catalog to the world pool's native descriptor.

    The pool supplies transport IDs and the digest the catalog must match
    before any IDs reach the encoder.
    """
    if pack_key not in FROZEN_VOCABULARY_LABELS:
        raise ValueError(f"unsupported policy semantic pack: {pack_key}")
    pool = managym.content_pool(managym.WORLD_SETUP)
    manifest = {
        "schema_version": 1,
        "content_digest": pool["content_digest"],
        "definitions": [
            {
                "card_def_id": row["card_def_id"],
                "key": row["key"],
                "registry_name": row["registry_name"],
            }
            for row in pool["definitions"]
        ],
    }
    pack = BoundSemanticPack.bind(manifest)
    if len(pack.definition_row_by_card_def_id) != len(manifest["definitions"]):
        raise ContentPackBindingError(
            "policy catalog does not cover native definitions"
        )
    return pack


@dataclass(frozen=True)
class CatalogTables:
    buffers: dict[str, np.ndarray]
    vocabulary: tuple[tuple[int, int], ...]
    embedding_rows: int


def catalog_tables() -> CatalogTables:
    pack = bind_policy_catalog(managym.WORLD_SETUP)
    catalog = pack.catalog
    pairs = list(
        zip(map(int, catalog.token_kind), map(int, catalog.token_value), strict=True)
    )
    vocabulary = {pair: index + 1 for index, pair in enumerate(sorted(set(pairs)))}
    references = dict(
        zip(
            map(int, catalog.definition_ref_source_tokens),
            map(int, catalog.definition_ref_target_rows),
            strict=True,
        )
    )

    def definition_tokens(row: int, ancestors: tuple[int, ...] = ()) -> list[int]:
        start, stop = catalog.definition_offsets[row : row + 2]
        spans = [(int(start), int(stop))]
        for program in pack.program_rows(row):
            start, stop = catalog.program_offsets[program : program + 2]
            spans.append((int(start), int(stop)))
        tokens: list[int] = []
        for start, stop in spans:
            for offset in range(start, stop):
                tokens.append(vocabulary[pairs[offset]])
                # A referenced definition is inlined once per path. Meld
                # partners name each other, so a reference back to a definition
                # being written keeps only its reference token.
                target = references.get(offset)
                if target is not None and target not in (*ancestors, row):
                    tokens.extend(definition_tokens(target, (*ancestors, row)))
        return tokens

    # Structure, execution order, program boundaries and referenced token
    # definitions come from the checked catalog. Nothing is truncated.
    rows = [definition_tokens(row) for row in range(pack.definition_count)]
    width = max(map(len, rows))

    buffers = {
        "tokens": np.asarray(
            [row + [0] * (width - len(row)) for row in rows], dtype=np.int64
        ),
        "lengths": np.asarray(list(map(len, rows)), dtype=np.int64),
    }
    lookup = np.full(max(pack.definition_row_by_card_def_id) + 2, -1, dtype=np.int64)
    lookup[0] = 0
    for definition, row in pack.definition_row_by_card_def_id.items():
        lookup[definition + 1] = row + 1
    buffers["definition_rows"] = lookup
    return CatalogTables(
        buffers,
        tuple(sorted(vocabulary)),
        len(vocabulary) + 1,
    )
