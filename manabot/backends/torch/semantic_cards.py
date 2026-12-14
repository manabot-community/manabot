"""Encode the deck hypothesizer's printed card programs with its saved GRU."""

import torch
from torch import nn

from manabot.backends.torch.packed_gru import packed_gru
from manabot.policy.catalog import CatalogTables
from manabot.policy.prepare import CatalogPrograms


class SemanticCardEncoder(nn.Module):
    def __init__(self, catalog: CatalogTables, hidden_dim: int) -> None:
        super().__init__()
        self.token_embedding = nn.Embedding(catalog.embedding_rows, hidden_dim)
        self.encoder = nn.GRU(hidden_dim, hidden_dim, batch_first=True)
        for name, array in catalog.buffers.items():
            self.register_buffer(name, torch.from_numpy(array))

    def definitions(self, programs: CatalogPrograms[torch.Tensor]) -> torch.Tensor:
        """Encode catalog programs into a [definitions + 1, hidden] table; row 0
        is the zero padding row and every consumer indexes by catalog row + 1.

        The host schedule selects the programs that run through the GRU; every
        other definition row stays zero.
        Each program is encoded independently, so selected rows and parameter
        gradients agree with full encoding up to floating-point roundoff;
        unreferenced rows receive none. Training uses this because the catalog
        grows with the world while a batch references a small subset. Inference
        caches the full table once per policy scope instead.
        """
        count = len(self.tokens)
        rows = programs.rows
        table = self.token_embedding.weight.new_zeros(
            (count + 1, self.token_embedding.embedding_dim)
        )
        if len(rows) == 0:
            return table
        encoded = self._encode_programs(programs)
        return table.index_copy(0, rows, encoded)

    @torch.compiler.disable
    def _encode_programs(self, programs: CatalogPrograms[torch.Tensor]) -> torch.Tensor:
        """Encode nonempty one-based catalog rows, preserving their supplied order.

        Packing sorts programs by length. Within each chunk, completed programs
        occupy the hidden state's suffix; only the active prefix continues.
        """
        # nn.GRU's packed backward creates a packed-input-sized slice gradient
        # at each time step. Bound that copying to 64 steps per call. This is
        # full backpropagation through time: hidden states keep their gradients
        # at every chunk boundary. The same GRU encodes every real token once.
        # MPS runs the hand-written recurrence, which has no such cost, in one call.
        tokens = self.token_embedding(programs.tokens)
        steps = programs.schedule.sizes
        chunk = len(steps) if tokens.device.type == "mps" else 64
        state: torch.Tensor | None = None
        finished: list[torch.Tensor] = []
        offset = 0
        for start in range(0, len(steps), chunk):
            batch = steps[start : start + chunk]
            data = tokens[offset : offset + sum(batch)]
            offset += sum(batch)
            _, state = packed_gru(
                self.encoder, data, batch, None if state is None else state[: batch[0]]
            )
            remaining = steps[start + chunk] if start + chunk < len(steps) else 0
            finished.append(state[remaining:])
        # Packed sequences end shortest first. Reverse their completed suffixes
        # to restore descending-length order, then undo the original sorting.
        encoded = torch.cat(finished[::-1])
        return encoded[programs.schedule.restore]
