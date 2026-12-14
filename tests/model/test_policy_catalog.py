"""Explicit native catalog binding and shared encoder dimensions, not strength."""

from collections.abc import Iterator
from copy import deepcopy
from typing import Literal

import numpy as np
import pytest
import torch

from manabot.backends.torch.arrays import on_device
from manabot.backends.torch.semantic_cards import SemanticCardEncoder
from manabot.policy.catalog import CatalogTables, bind_policy_catalog, catalog_tables
from manabot.policy.prepare import catalog_programs
from manabot.semantic.learning import ContentPackBindingError
import managym


def packed_definitions(
    encoder: SemanticCardEncoder, rows: torch.Tensor | None = None
) -> torch.Tensor:
    """Original GRU execution for value and parameter-gradient comparisons."""
    count = len(encoder.tokens)
    if rows is None:
        rows = torch.arange(1, count + 1, device=encoder.tokens.device)
    table = encoder.token_embedding.weight.new_zeros(
        (count + 1, encoder.token_embedding.embedding_dim)
    )
    if len(rows) == 0:
        return table
    packed = torch.nn.utils.rnn.pack_padded_sequence(
        encoder.token_embedding(encoder.tokens[rows - 1]),
        encoder.lengths[rows - 1].cpu(),
        batch_first=True,
        enforce_sorted=False,
    )
    _, state = encoder.encoder(packed)
    return table.index_copy(0, rows, state[0])


@pytest.fixture
def one_torch_thread() -> Iterator[None]:
    previous = torch.get_num_threads()
    torch.set_num_threads(1)
    try:
        yield
    finally:
        torch.set_num_threads(previous)


@pytest.mark.usefixtures("one_torch_thread")
@pytest.mark.parametrize("selection", ["full", "reordered", "empty"])
@pytest.mark.parametrize("width", [16, 64])
def test_program_execution_preserves_values_and_parameter_gradients(
    selection: Literal["full", "reordered", "empty"],
    width: int,
) -> None:
    torch.manual_seed(243)
    # End programs before, on, and after 64-step chunk boundaries, with
    # a bounded number of tokens regardless of the live catalog's size.
    lengths = np.array([63, 129, 1, 65, 64, 128], dtype=np.int64)
    vocabulary = tuple((0, value) for value in range(1, 8))
    embedding_rows = len(vocabulary) + 1
    tokens = np.random.default_rng(243).integers(
        1, embedding_rows, size=(len(lengths), int(lengths.max())), dtype=np.int64
    )
    tokens[np.arange(tokens.shape[1]) >= lengths[:, None]] = 0
    catalog = CatalogTables(
        buffers={"tokens": tokens, "lengths": lengths},
        vocabulary=vocabulary,
        embedding_rows=embedding_rows,
    )
    # Chunked input-weight reductions change float32 summation order.
    encoder = SemanticCardEncoder(catalog, width).double()
    reference = deepcopy(encoder)
    rows = {
        "full": None,
        "reordered": torch.tensor([4, 2, 3]),
        "empty": torch.empty(0, dtype=torch.long),
    }[selection]
    selected = np.arange(1, len(lengths) + 1) if rows is None else rows.numpy()
    programs = catalog_programs(tokens, lengths, selected)
    actual = encoder.definitions(on_device(programs, "cpu"))
    expected = packed_definitions(reference, rows)
    torch.testing.assert_close(actual, expected, atol=1e-12, rtol=1e-10)
    if selection == "empty":
        assert not actual.any()
        return
    weights = torch.randn_like(actual)
    (actual * weights).sum().backward()
    (expected * weights).sum().backward()
    for (name, parameter), (refname, old) in zip(
        encoder.named_parameters(), reference.named_parameters(), strict=True
    ):
        assert name == refname
        torch.testing.assert_close(
            parameter.grad, old.grad, atol=1e-11, rtol=1e-9, msg=name
        )
    # Padding contributes no learning signal, even after long real programs.
    assert encoder.token_embedding.weight.grad is not None
    assert not encoder.token_embedding.weight.grad[0].any()


def test_catalog_uses_actual_native_ids() -> None:
    pack = bind_policy_catalog("world")
    catalog = catalog_tables()
    assert len(catalog.buffers["tokens"]) == pack.definition_count
    assert catalog.embedding_rows == len(catalog.vocabulary) + 1
    for definition, row in pack.definition_row_by_card_def_id.items():
        assert catalog.buffers["definition_rows"][definition + 1] == row + 1


def test_unknown_catalog_is_not_a_name_alias() -> None:
    with pytest.raises(ValueError, match="unsupported"):
        bind_policy_catalog("simple-subset")


def test_native_pool_digest_must_match_the_catalog(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    pool = managym.content_pool("world")
    pool["content_digest"] = "0" * 64
    monkeypatch.setattr(managym, "content_pool", lambda key: pool)
    with pytest.raises(ContentPackBindingError, match="differs from the live pack"):
        bind_policy_catalog("ur-lessons-vs-gw-allies")


def test_every_registered_name_binds_the_one_world_catalog() -> None:
    world = bind_policy_catalog("world")
    assert world.definition_count == managym.CARD_DEFINITION_COUNT
    for key in ("ur-lessons-vs-gw-allies", "elemental-world-v2"):
        pack = bind_policy_catalog(key)
        assert pack.content_pack_hash == world.content_pack_hash
        assert pack.binding_hash == world.binding_hash
