"""Torch policy encoder and conditional, without-replacement hand scorer."""

from dataclasses import dataclass
from pathlib import Path
from typing import Self

import numpy as np
import torch
from torch import Tensor, nn

from manabot.backends.torch.arrays import device_of, on_device, to_numpy
from manabot.backends.torch.checkpoint import (
    policy_arrays,
    policy_record,
    restore_encoder,
)
from manabot.backends.torch.scene_policy import BoardEncoder, CardRulesCache
from manabot.belief.hand_checkpoint import (
    HandCheckpoint,
    read_hand_checkpoint,
    write_hand_checkpoint,
)
from manabot.belief.hand_prediction import HandInputs
from manabot.policy.checkpoint import checkpoint_metadata
from manabot.policy.config import PolicyConfig
from manabot.policy.input import prepare_rows
from manabot.policy.rows import PolicyRows, PolicySpace


@dataclass(frozen=True)
class HandEncoding:
    context: Tensor  # [B, 2D], pooled board and opponent player
    definitions: Tensor  # [catalog rows + 1, D]


class HandHead(nn.Module):
    def __init__(self, width: int) -> None:
        super().__init__()
        self.context = nn.Linear(4 * width, width)
        self.card = nn.Linear(width, width, bias=False)
        self.counts = nn.Linear(5, width, bias=False)
        self.score = nn.Linear(width, 1, bias=False)
        nn.init.zeros_(self.score.weight)

    def forward(
        self,
        board: Tensor,
        definitions: Tensor,
        counts: Tensor,
        partial: Tensor,
    ) -> Tensor:
        """Return log probabilities for a draw from each row's remaining copies."""
        counts = counts.expand(len(partial), -1, -1)
        deck = counts[..., 0]
        remaining = counts[..., 3] - partial
        pooled_deck = (deck[:, None] @ definitions).squeeze(1) / deck.sum(
            1, keepdim=True
        ).clamp_min(1)
        pooled_hand = (partial[:, None] @ definitions).squeeze(1) / partial.sum(
            1, keepdim=True
        ).clamp_min(1)
        context = self.context(torch.cat((board, pooled_deck, pooled_hand), dim=-1))
        per_card = self.card(definitions)
        features = self.counts(
            torch.cat((counts, partial.unsqueeze(-1)), dim=-1).log1p()
        )
        score = self.score(torch.tanh(context[:, None] + per_card + features)).squeeze(
            -1
        )
        # The available count is a base measure. Starting with zero learned
        # scores makes the whole distribution the physical, uniform-copy deal.
        logits = score + remaining.clamp_min(1).log()
        return logits.masked_fill(remaining <= 0, -torch.inf).log_softmax(dim=-1)


class OpponentHandPredictor(nn.Module):
    """Learns with its own encoder, card-scoring head and optimizer."""

    def __init__(
        self, config: PolicyConfig, space: PolicySpace, *, identity: str | None = None
    ) -> None:
        super().__init__()
        self.encoder = BoardEncoder(config, space)
        self.identity = identity
        self.hand = HandHead(config.width)
        self._cache: CardRulesCache[BoardEncoder] | None = None
        player_kind, _ = self.encoder.vocabulary.viewer_column
        self._players = tuple(self.encoder.vocabulary.columns).index(player_kind)

    @property
    def observation_space(self) -> PolicySpace:
        return self.encoder.observation_space

    def train(self, mode: bool = True) -> Self:
        if mode:
            self._cache = None
        return super().train(mode)

    def encode(self, rows: PolicyRows, definition_ids: np.ndarray) -> HandEncoding:
        """Encode each decision once, sharing candidate card rules across decks."""
        encoder = self.encoder
        vocabulary = encoder.vocabulary
        prepared = prepare_rows(
            rows,
            vocabulary,
            encoder=encoder.config.encoder,
            prepare_cards=self.training,
        )
        batch = on_device(prepared, device_of(self))
        graph = batch.graph
        programs = encoder.encode_programs(batch.programs, self._cache)
        nodes, _ = encoder.encode_batch(graph, programs, max(graph.node_lengths))
        pooled = encoder.pool_nodes(graph, nodes)
        # Player nodes are grouped by game. Either seat can be the chooser.
        players = graph.value_nodes[self._players].reshape(len(rows), 2)
        opponent = torch.where(
            players[:, 0] == graph.viewer_players, players[:, 1], players[:, 0]
        )
        context = torch.cat((pooled, nodes[opponent]), dim=-1)

        # The hand axis reserves zero for padding. Card programs are zero-based.
        ids = np.unique(definition_ids)
        ids = ids[ids != 0]
        definitions = tuple((ids - 1).tolist())
        cards = (self._cache or encoder).encode_card_rules(definitions)
        table = cards.new_zeros(
            (len(vocabulary.catalog.card_rules) + 1, cards.shape[1])
        )
        table.index_copy_(0, torch.as_tensor(ids, device=cards.device), cards)
        return HandEncoding(context, table)

    @torch.no_grad()
    def encode_for_sampling(
        self, observation: PolicyRows, definition_ids: np.ndarray
    ) -> HandEncoding:
        if not self.training and self._cache is None:
            self._cache = CardRulesCache(self.encoder)
        return self.encode(observation, definition_ids)

    def score(
        self,
        encoded: HandEncoding,
        definition_ids: Tensor,
        counts: Tensor,
        partial: Tensor,
        row_indices: Tensor,
    ) -> Tensor:
        return self.hand(
            encoded.context[row_indices],
            encoded.definitions[definition_ids],
            counts,
            partial,
        )

    @torch.no_grad()
    def next_card(
        self,
        encoded: HandEncoding,
        row_indices: np.ndarray,
        inputs: HandInputs,
        partial: np.ndarray,
    ) -> np.ndarray:
        """Score prefixes against a single deck or a batch of candidate decks."""
        device = encoded.context.device
        return to_numpy(
            self.score(
                encoded,
                torch.as_tensor(inputs.definition_ids, device=device),
                torch.as_tensor(inputs.features, device=device, dtype=torch.float32),
                torch.as_tensor(partial, device=device, dtype=torch.float32),
                torch.as_tensor(row_indices, device=device),
            )
        )


def save_hand_predictor(model: OpponentHandPredictor, path: Path) -> None:
    encoder = model.encoder
    write_hand_checkpoint(
        path,
        checkpoint_metadata(policy_record(encoder)),
        policy_arrays(encoder),
        {name: to_numpy(value) for name, value in model.hand.state_dict().items()},
    )


def load_hand_predictor(path: Path, *, device: str = "cpu") -> OpponentHandPredictor:
    return assemble_hand_predictor(read_hand_checkpoint(path)).to(device).eval()


def assemble_hand_predictor(checkpoint: HandCheckpoint) -> OpponentHandPredictor:
    saved = checkpoint.encoder
    model = OpponentHandPredictor(
        saved.model, saved.space, identity=checkpoint.identity
    )
    restore_encoder(model.encoder, saved)
    model.hand.load_state_dict(
        {
            name: torch.from_numpy(value.copy())
            for name, value in checkpoint.head.items()
        },
        strict=True,
    )
    return model
