"""Two-stage purely-learned `CatalogTokens` Limited deckbuilder, `V_deck`, and Deck-to-Board JEPA.

Internal module (off `PUBLIC_MODULES`):
- `CardRulesEncoder` wraps `BoardEncoder`'s exact rotary Transformer stack over
  `CatalogTokens` with exact `5! = 120` WUBRG color-permutation symmetry.
- `TwoStageCardSetModel` separates Stage 1 nonbasic selection (factored Bernoulli
  `STOP_NONBASICS` gate + pool nonbasic softmax, zero basic lands in Stage 1) from
  Stage 2 WUBRG basic-land proportion allocation (`Plains..Forest` tokens attending
  to the selected nonbasics), plus a complete-deck encoder `(z_deck, V_deck)` and
  an optional matchup-conditioned Deck-to-Board JEPA predictor:
  `predictor(z_deck_viewer, z_deck_opp, turn_t) -> stop_grad(EMA_BoardEncoder(game_state_t))`
  for `turn_t in {4, 6, 8}` (anchored by the frozen RL champion, zero VICReg bloat).
- Zero hand-crafted `deck_stats` features are fed into `TwoStageCardSetModel`.
"""

from __future__ import annotations

from collections.abc import Mapping, Sequence
from dataclasses import asdict, dataclass
import json
from math import sqrt
from pathlib import Path
from typing import Any

import numpy as np
import torch
from torch import Tensor, nn
from torch.nn import functional as F

from manabot.backends.torch.arrays import from_numpy, to_numpy
from manabot.backends.torch.deck_hypothesis import OpponentDeckHypothesizer
from manabot.backends.torch.deck_hypothesis_fit import DeckHypothesisTrainer
from manabot.backends.torch.policy import (
    BoardEncoder,
    ProgramBlock,
    layer_init,
    qk_rms_norm,
)
from manabot.belief.deck_belief import Format, format_cards
from manabot.belief.deck_gameplay import JournalCursor
from manabot.belief.deck_hypothesis import (
    ArchetypeSettings,
    DeckBeliefTraining,
    DeckHypothesisBuffer,
    MemberFormat,
)
from manabot.infra.config import validate_training_head_width
from manabot.infra.files import atomic_output
from manabot.infra.identity import StrictModel
from manabot.policy.checkpoint import encode_safetensors, read_safetensors
from manabot.policy.config import Backbone, PolicyConfig
from manabot.policy.input import (
    CardBatch,
    ProgramCatalog,
    ProgramTable,
    prepare_card_batch,
    program_catalog,
)
from manabot.training.deck_build_env import (
    DEFAULT_MAX_NONBASICS,
    DEFAULT_MIN_NONBASICS,
    TARGET_DECK_SIZE,
    DeckSpec,
    PoolBuildInfo,
    TwoStageLimitedBuildBatch,
    WubrgTokenSymmetry,
    allocate_basics_largest_remainder,
    basic_land_def_ids,
    deck_spec_to_deck,
    mutate_mana_and_curve,
    mutate_spell_swap,
    wubrg_token_symmetry,
)

TWO_STAGE_BUILDER_FORMAT = "stage2-1-two-stage-deck-builder/v1"
IN_DECK_BUCKETS = 25  # 0..24+ copies in deck (covers up to 20 basics cleanly)
REM_BUCKETS = 7  # 0..5 remaining copies in pool, 6 = unlimited basic
MAX_DECK_SIZE_TOKEN = 45
JEPA_TURNS: tuple[int, ...] = (4, 6, 8)
NUM_JEPA_TURNS = len(JEPA_TURNS)


class TwoStageDeckBuilderConfig(StrictModel):
    """Architecture and objective settings for `TwoStageCardSetModel`."""

    width: int = 256
    heads: int = 4
    set_depth: int = 4
    mlp_mult: int = 4
    backbone: Backbone = "rmsnorm_swiglu"
    min_nonbasics: int = DEFAULT_MIN_NONBASICS
    max_nonbasics: int = DEFAULT_MAX_NONBASICS
    target_deck_size: int = TARGET_DECK_SIZE
    wubrg_symmetry: bool = True
    jepa_enabled: bool = False
    jepa_target_dim: int = 768  # 2 * pilot.width (pooled_board + viewer_node)
    jepa_weight: float = 0.50
    value_weight: float = 0.50
    rank_weight: float = 0.25
    basic_loss_weight: float = 1.0
    stop_loss_weight: float = 1.0

    def validate_heads(self) -> None:
        validate_training_head_width(self.width, self.heads)


# ---------------------------------------------------------------------------
# Fast on-device WUBRG-permutable CatalogTokens card batch


@dataclass(frozen=True)
class WubrgCardBatch:
    """Precomputed `CardBatch` on device + WUBRG color-array token offsets."""

    definitions: tuple[int, ...]
    batch: CardBatch[Tensor]
    array_starts: Tensor  # int64 [K]
    word_remap: Tensor  # int64 [120, V]
    inv_perms: Tensor  # int64 [120, 5]

    @classmethod
    def prepare(
        cls,
        definitions: Sequence[int],
        catalog: ProgramCatalog,
        device: torch.device,
        *,
        symmetry: WubrgTokenSymmetry | None = None,
    ) -> "WubrgCardBatch":
        defs = tuple(int(d) for d in definitions)
        sym = wubrg_token_symmetry(catalog) if symmetry is None else symmetry
        host_batch = prepare_card_batch(defs, catalog, np.asarray, "transformer")
        starts = sym.find_color_array_starts(host_batch.programs.words)
        dev_batch = prepare_card_batch(
            defs, catalog, lambda arr: from_numpy(arr, device), "transformer"
        )
        return cls(
            definitions=defs,
            batch=dev_batch,
            array_starts=from_numpy(starts, device),
            word_remap=from_numpy(sym.word_remap.copy(), device),
            inv_perms=from_numpy(sym.inv_perms.copy(), device),
        )

    def permuted(self, perm_id: int) -> CardBatch[Tensor]:
        if perm_id == 0:
            return self.batch
        table = self.batch.programs
        new_words = self.word_remap[perm_id, table.words]
        new_numbers = table.numbers.clone()
        if self.array_starts.numel() > 0:
            offsets = torch.arange(5, device=new_numbers.device, dtype=torch.int64)
            dst = self.array_starts[:, None] + offsets[None, :]
            src = self.array_starts[:, None] + self.inv_perms[perm_id][None, :]
            new_numbers[dst] = table.numbers[src]
        permuted_table = ProgramTable(
            words=new_words,
            numbers=new_numbers,
            schedule=table.schedule,
            pool_tokens=table.pool_tokens,
            pool_offsets=table.pool_offsets,
            divisor=table.divisor,
            card_definitions=table.card_definitions,
            card_rows=table.card_rows,
            card_batch=table.card_batch,
        )
        return CardBatch(
            programs=permuted_table,
            program_rows=self.batch.program_rows,
            card_slots=self.batch.card_slots,
        )


# ---------------------------------------------------------------------------
# CardRulesEncoder: rotary Transformer over CatalogTokens


def _pool_program_tokens(table: ProgramTable[Tensor], states: Tensor) -> Tensor:
    occurrences = states[table.pool_tokens]
    if states.device.type == "mps":
        rows = torch.arange(len(table.divisor), device=states.device)
        rows = rows.repeat_interleave(
            table.pool_offsets.diff(), output_size=len(occurrences)
        )
        pooled = states.new_zeros((len(table.divisor), states.shape[-1]))
        return pooled.index_add(0, rows, occurrences) / table.divisor[:, None]
    pooled = F.embedding_bag(
        torch.arange(len(occurrences), device=states.device),
        occurrences,
        table.pool_offsets,
        mode="sum",
        include_last_offset=True,
    )
    return pooled / table.divisor[:, None]


class CardRulesEncoder(nn.Module):
    """Encode `CatalogTokens` via `BoardEncoder`'s exact rotary Transformer stack."""

    def __init__(
        self,
        policy_config: PolicyConfig,
        *,
        catalog: ProgramCatalog | None = None,
    ) -> None:
        super().__init__()
        self.policy_config = policy_config
        self.width = policy_config.width
        self.catalog = program_catalog() if catalog is None else catalog
        self.words = nn.Embedding(len(self.catalog.words), policy_config.width)
        self.number = nn.Linear(1, policy_config.width, bias=False)
        self.transformer = nn.ModuleList(
            ProgramBlock(policy_config) for _ in range(policy_config.program_depth)
        )
        self.program_norm = (
            nn.RMSNorm(policy_config.width, eps=1e-5)
            if policy_config.uses_swiglu
            else nn.LayerNorm(policy_config.width)
        )
        head_width = policy_config.width // policy_config.heads
        self.register_buffer(
            "rope_frequencies",
            10000.0
            ** (-torch.arange(0, head_width, 2, dtype=torch.float32) / head_width),
            persistent=False,
        )

    @classmethod
    def copy_from_board(cls, board: BoardEncoder) -> "CardRulesEncoder":
        enc = cls(board.config, catalog=board.vocabulary.catalog)
        enc.words.load_state_dict(board.words.state_dict())
        enc.number.load_state_dict(board.number.state_dict())
        enc.transformer.load_state_dict(board.transformer.state_dict())
        assert board.program_norm is not None and enc.program_norm is not None
        enc.program_norm.load_state_dict(board.program_norm.state_dict())
        return enc

    @property
    def device(self) -> torch.device:
        return self.words.weight.device

    def encode_card_batch(self, card_batch: CardBatch[Tensor]) -> Tensor:
        table = card_batch.programs
        numbers = table.numbers.to(self.number.weight.dtype)
        tokens = self.words(table.words) + self.number(numbers.unsqueeze(-1))
        schedule = table.schedule
        if schedule is not None:
            assert self.program_norm is not None
            hidden = tokens[schedule.gather]
            angles = schedule.positions[:, None].float() * self.rope_frequencies
            cos_a, sin_a = angles.cos()[:, None, :], angles.sin()[:, None, :]
            mps_lengths = schedule.lengths if tokens.device.type == "mps" else ()
            max_len = max(schedule.lengths)
            for layer in self.transformer:
                hidden = layer(
                    hidden, schedule.offsets, max_len, mps_lengths, cos_a, sin_a
                )
            hidden = self.program_norm(hidden).to(tokens.dtype)
            tokens = tokens.index_copy(0, schedule.gather, hidden)

        pooled = _pool_program_tokens(table, tokens)
        num_cards = (
            int(card_batch.card_slots.max().item()) + 1
            if card_batch.card_slots.numel()
            else 0
        )
        cards = pooled.new_zeros((num_cards, self.width))
        return cards.index_add(
            0, card_batch.card_slots, pooled[card_batch.program_rows]
        )

    def encode_wubrg(self, wubrg_batch: WubrgCardBatch, perm_id: int = 0) -> Tensor:
        return self.encode_card_batch(wubrg_batch.permuted(perm_id))

    def encode_definitions(
        self, definitions: Sequence[int], *, perm_id: int = 0
    ) -> Tensor:
        if not definitions:
            return self.words.weight.new_zeros((0, self.width))
        wb = WubrgCardBatch.prepare(definitions, self.catalog, self.device)
        return self.encode_wubrg(wb, perm_id=perm_id)


# ---------------------------------------------------------------------------
# Permutation-invariant Set Transformer (`TwoStageCardSetModel` + `V_deck` + JEPA)


class _SwiGLU(nn.Module):
    def __init__(self, width: int, hidden: int, output_gain: float) -> None:
        super().__init__()
        self.w_gate = layer_init(nn.Linear(width, hidden, bias=False))
        self.w_up = layer_init(nn.Linear(width, hidden, bias=False))
        self.w_down = layer_init(nn.Linear(hidden, width, bias=False), gain=output_gain)

    def forward(self, x: Tensor) -> Tensor:
        return self.w_down(F.silu(self.w_gate(x)) * self.w_up(x))


class SetTransformerBlock(nn.Module):
    """Permutation-invariant pre-norm QK-RMSNorm attention + SwiGLU block."""

    def __init__(self, config: TwoStageDeckBuilderConfig) -> None:
        super().__init__()
        config.validate_heads()
        width = config.width
        self.heads = config.heads
        self.head_dim = width // config.heads
        gain = 1.0 / sqrt(2.0 * max(config.set_depth, 1))
        self.attn_norm = (
            nn.RMSNorm(width, eps=1e-5)
            if config.backbone == "rmsnorm_swiglu"
            else nn.LayerNorm(width)
        )
        self.qkv = nn.Linear(width, 3 * width)
        nn.init.xavier_uniform_(self.qkv.weight)
        nn.init.zeros_(self.qkv.bias)
        self.out_proj = layer_init(nn.Linear(width, width), gain=gain)
        self.mlp_norm = (
            nn.RMSNorm(width, eps=1e-5)
            if config.backbone == "rmsnorm_swiglu"
            else nn.LayerNorm(width)
        )
        relu_dim = config.mlp_mult * width
        if config.backbone == "rmsnorm_swiglu":
            hidden = max(64, ((2 * relu_dim // 3 + 32) // 64) * 64)
            self.mlp: nn.Module = _SwiGLU(width, hidden, gain)
        else:
            self.mlp = nn.Sequential(
                layer_init(nn.Linear(width, relu_dim)),
                nn.ReLU(),
                layer_init(nn.Linear(relu_dim, width), gain=gain),
            )

    def forward(self, x: Tensor, valid_mask: Tensor) -> Tensor:
        b, s, d = x.shape
        qkv = self.qkv(self.attn_norm(x)).view(b, s, 3, self.heads, self.head_dim)
        q, k, v = qkv.unbind(dim=2)
        q, k = qk_rms_norm(q, k, 1.3)
        q = q.transpose(1, 2)
        k = k.transpose(1, 2)
        v = v.transpose(1, 2)
        attn_mask = valid_mask[:, None, None, :]
        attn = F.scaled_dot_product_attention(q, k, v, attn_mask=attn_mask)
        x = x + self.out_proj(attn.transpose(1, 2).reshape(b, s, d))
        return x + self.mlp(self.mlp_norm(x))


class TwoStageCardSetModel(nn.Module):
    """Two-stage `CatalogTokens` Limited deckbuilder, `V_deck`, and Deck-to-Board JEPA.

    Modes (`stage_id`):
    - `0` (Stage 1): select nonbasic pool cards + factored Bernoulli `STOP_NONBASICS`.
      Basic lands never enter Stage 1's candidate softmax, eliminating argmax flooding.
    - `1` (Stage 2): allocate `K_basics = 40 - N_nb` basics across `Plains..Forest`
      by attending the 5 basic `CatalogTokens` embeddings to the selected nonbasics.
    - `2` (Complete Deck): encode the complete 40-card deck (nonbasics + basics) into
      `z_deck` `[B, W]` and scalar `V_deck` `[B]` (and feed `z_deck` into the
      matchup-conditioned Deck-to-Board JEPA predictor in Arm 2).
    """

    def __init__(
        self,
        config: TwoStageDeckBuilderConfig,
        *,
        card_input_dim: int,
    ) -> None:
        super().__init__()
        config.validate_heads()
        self.config = config
        self.card_input_dim = card_input_dim
        w = config.width

        self.card_in_norm = nn.LayerNorm(card_input_dim)
        self.card_in_proj = layer_init(nn.Linear(card_input_dim, w))
        self.in_deck_emb = nn.Embedding(IN_DECK_BUCKETS, w)
        self.rem_emb = nn.Embedding(REM_BUCKETS, w)
        self.deck_size_emb = nn.Embedding(MAX_DECK_SIZE_TOKEN + 1, w)
        self.stage_emb = nn.Embedding(3, w)
        self.is_basic_slot_emb = nn.Embedding(2, w)
        self.deck_cls = nn.Parameter(torch.zeros(1, 1, w))
        nn.init.normal_(self.deck_cls, std=0.02)

        self.blocks = nn.ModuleList(
            SetTransformerBlock(config) for _ in range(config.set_depth)
        )
        self.trunk_norm = (
            nn.RMSNorm(w, eps=1e-5)
            if config.backbone == "rmsnorm_swiglu"
            else nn.LayerNorm(w)
        )

        # Stage 1: nonbasic card logits + factored Bernoulli STOP_NONBASICS gate.
        self.card_logit = layer_init(nn.Linear(w, 1), gain=0.01)
        self.stop_gate = nn.Sequential(
            layer_init(nn.Linear(2 * w, w)),
            nn.SiLU(),
            layer_init(nn.Linear(w, 1), gain=0.01),
        )
        # Stage 2: WUBRG basic-land proportion logit head over the 5 basic tokens.
        self.basic_logit = layer_init(nn.Linear(w, 1), gain=0.01)

        # Complete-deck latent projection `z_deck` + FP32 `V_deck` scalar value head.
        self.deck_proj = nn.Sequential(
            layer_init(nn.Linear(3 * w, w)),
            nn.LayerNorm(w),
            nn.SiLU(),
            layer_init(nn.Linear(w, w)),
        )
        self.value_head = nn.Sequential(
            layer_init(nn.Linear(w, w)),
            nn.SiLU(),
            layer_init(nn.Linear(w, 1), gain=0.1),
        )

        # Arm 2 only: matchup-conditioned Deck-to-Board JEPA predictor (`T4, T6, T8`).
        self.jepa_turn_emb = nn.Embedding(NUM_JEPA_TURNS, w)
        self.jepa_predictor = nn.Sequential(
            layer_init(nn.Linear(4 * w, 2 * w)),
            nn.LayerNorm(2 * w),
            nn.SiLU(),
            layer_init(nn.Linear(2 * w, config.jepa_target_dim), gain=0.1),
        )

    def _run_set_transformer(
        self,
        card_vecs: Tensor,  # [B, S, card_input_dim]
        cand_valid: Tensor,  # bool [B, S]
        in_deck: Tensor,  # int64 [B, S]
        rem_buckets: Tensor,  # int64 [B, S]
        is_basic_slot: Tensor,  # int64 [B, S]
        deck_sizes: Tensor,  # int64 [B]
        stage_id: int,
    ) -> tuple[Tensor, Tensor]:
        b = card_vecs.shape[0]
        c_tok = (
            self.card_in_proj(self.card_in_norm(card_vecs))
            + self.in_deck_emb(in_deck.clamp(0, IN_DECK_BUCKETS - 1))
            + self.rem_emb(rem_buckets.clamp(0, REM_BUCKETS - 1))
            + self.is_basic_slot_emb(is_basic_slot.clamp(0, 1))
        )
        stage_t = torch.full((b,), stage_id, device=card_vecs.device, dtype=torch.int64)
        cls_tok = (
            self.deck_cls.expand(b, 1, -1)
            + self.deck_size_emb(deck_sizes.clamp(0, MAX_DECK_SIZE_TOKEN)).unsqueeze(1)
            + self.stage_emb(stage_t).unsqueeze(1)
        )
        tokens = torch.cat((cls_tok, c_tok), dim=1)
        valid = torch.cat(
            (torch.ones((b, 1), device=card_vecs.device, dtype=torch.bool), cand_valid),
            dim=1,
        )
        for block in self.blocks:
            tokens = block(tokens, valid)
        tokens = self.trunk_norm(tokens)
        return tokens[:, 0], tokens[:, 1:]

    def forward_stage1(
        self,
        nb_vecs: Tensor,  # [B, M_nb, card_input_dim]
        nb_valid: Tensor,  # bool [B, M_nb]
        in_deck_nb: Tensor,  # int64 [B, M_nb]
        rem_nb: Tensor,  # int64 [B, M_nb]
        nb_sizes: Tensor,  # int64 [B]
        card_mask: Tensor,  # bool [B, M_nb]
    ) -> tuple[Tensor, Tensor]:
        """Stage 1 forward -> `(masked_card_logits [B, M_nb], stop_logit [B])`."""
        zeros_basic = torch.zeros_like(in_deck_nb)
        deck_h, card_h = self._run_set_transformer(
            nb_vecs, nb_valid, in_deck_nb, rem_nb, zeros_basic, nb_sizes, stage_id=0
        )
        raw_card_logits = self.card_logit(card_h).squeeze(-1).float()
        masked_card_logits = raw_card_logits.masked_fill(~card_mask, -1e9)

        in_w = (in_deck_nb > 0).float() * nb_valid.float()
        in_mean = (card_h.float() * in_w.unsqueeze(-1)).sum(dim=1) / (
            in_w.sum(dim=1, keepdim=True).clamp(min=1.0)
        )
        stop_in = torch.cat((deck_h.float(), in_mean), dim=1)
        with torch.autocast(stop_in.device.type, enabled=False):
            stop_logit = self.stop_gate(stop_in).squeeze(-1)
        return masked_card_logits, stop_logit

    def forward_stage2_basics(
        self,
        basic_vecs: Tensor,  # [B, 5, card_input_dim]
        nb_vecs: Tensor,  # [B, M_nb, card_input_dim]
        nb_valid: Tensor,  # bool [B, M_nb]
        in_deck_nb: Tensor,  # int64 [B, M_nb]
        rem_nb: Tensor,  # int64 [B, M_nb]
        nb_sizes: Tensor,  # int64 [B]
    ) -> Tensor:
        """Stage 2 forward -> WUBRG basic-land logits `[B, 5]` attending to selected nonbasics."""
        b = basic_vecs.shape[0]
        dev = basic_vecs.device
        all_vecs = torch.cat((basic_vecs, nb_vecs), dim=1)
        b_valid = torch.ones((b, 5), device=dev, dtype=torch.bool)
        all_valid = torch.cat((b_valid, nb_valid), dim=1)
        b_in = torch.zeros((b, 5), device=dev, dtype=torch.int64)
        all_in = torch.cat((b_in, in_deck_nb), dim=1)
        b_rem = torch.full((b, 5), REM_BUCKETS - 1, device=dev, dtype=torch.int64)
        all_rem = torch.cat((b_rem, rem_nb.clamp(0, REM_BUCKETS - 2)), dim=1)
        is_basic = torch.cat(
            (
                torch.ones((b, 5), device=dev, dtype=torch.int64),
                torch.zeros_like(in_deck_nb),
            ),
            dim=1,
        )
        _, card_h = self._run_set_transformer(
            all_vecs, all_valid, all_in, all_rem, is_basic, nb_sizes, stage_id=1
        )
        return self.basic_logit(card_h[:, :5]).squeeze(-1).float()

    def encode_complete_deck(
        self,
        basic_vecs: Tensor,  # [B, 5, card_input_dim]
        basic_counts: Tensor,  # int64 [B, 5]
        nb_vecs: Tensor,  # [B, M_nb, card_input_dim]
        nb_valid: Tensor,  # bool [B, M_nb]
        in_deck_nb: Tensor,  # int64 [B, M_nb]
        rem_nb: Tensor,  # int64 [B, M_nb]
    ) -> tuple[Tensor, Tensor]:
        """Encode complete 40-card deck (basics + nonbasics + pool context) -> `(z_deck [B,W], v_deck [B])`."""
        b = basic_vecs.shape[0]
        dev = basic_vecs.device
        all_vecs = torch.cat((basic_vecs, nb_vecs), dim=1)
        b_valid = torch.ones((b, 5), device=dev, dtype=torch.bool)
        all_valid = torch.cat((b_valid, nb_valid), dim=1)
        all_in = torch.cat((basic_counts, in_deck_nb), dim=1)
        b_rem = torch.full((b, 5), REM_BUCKETS - 1, device=dev, dtype=torch.int64)
        all_rem = torch.cat((b_rem, rem_nb.clamp(0, REM_BUCKETS - 2)), dim=1)
        is_basic = torch.cat(
            (
                torch.ones((b, 5), device=dev, dtype=torch.int64),
                torch.zeros_like(in_deck_nb),
            ),
            dim=1,
        )
        deck_sizes = basic_counts.sum(dim=1) + in_deck_nb.sum(dim=1)
        deck_h, card_h = self._run_set_transformer(
            all_vecs, all_valid, all_in, all_rem, is_basic, deck_sizes, stage_id=2
        )
        in_w = all_in.float() * all_valid.float()
        in_mean = (card_h.float() * in_w.unsqueeze(-1)).sum(dim=1) / (
            in_w.sum(dim=1, keepdim=True).clamp(min=1.0)
        )
        pool_w = all_valid.float()
        pool_mean = (card_h.float() * pool_w.unsqueeze(-1)).sum(dim=1) / (
            pool_w.sum(dim=1, keepdim=True).clamp(min=1.0)
        )
        z_in = torch.cat((deck_h.float(), in_mean, pool_mean), dim=1)
        with torch.autocast(z_in.device.type, enabled=False):
            z_deck = self.deck_proj(z_in)
            v_deck = self.value_head(z_deck).squeeze(-1)
        return z_deck, v_deck

    def predict_jepa_board(
        self,
        z_deck_viewer: Tensor,  # [N, W]
        z_deck_opp: Tensor,  # [N, W]
        turn_bucket: Tensor,  # int64 [N] in {0, 1, 2} for T4, T6, T8
    ) -> Tensor:
        """Predict `EMA_BoardEncoder(game_state_t)` `[N, jepa_target_dim]` in FP32."""
        t_emb = self.jepa_turn_emb(turn_bucket.clamp(0, NUM_JEPA_TURNS - 1)).float()
        zv = z_deck_viewer.float()
        zo = z_deck_opp.float()
        feat = torch.cat((zv, zo, zv * zo, t_emb), dim=1)
        with torch.autocast(feat.device.type, enabled=False):
            return self.jepa_predictor(feat)


# ---------------------------------------------------------------------------
# Batched two-stage rollout (greedy & T=1.0, 100% legal & stop@40 = 100%)


@torch.no_grad()
def rollout_two_stage_builds(
    model: TwoStageCardSetModel,
    unique_card_vecs: Tensor,  # [U, D], indices 0..4 are WUBRG basics
    build_batch: TwoStageLimitedBuildBatch,
    *,
    temperature: float = 1.0,
    greedy: bool = False,
    generator: torch.Generator | None = None,
    verify: bool = True,
) -> tuple[list[DeckSpec], list[Any]]:
    """Build exact 40-card Limited decks via Stage 1 nonbasic selection + Stage 2 basic allocation."""
    dev = unique_card_vecs.device
    b_size = build_batch.batch_size
    cand_unique_idx = from_numpy(build_batch.cand_unique_idx, dev)
    nb_valid = from_numpy(build_batch.cand_valid, dev)
    nb_vecs = unique_card_vecs[cand_unique_idx]
    basic_vecs = unique_card_vecs[:5].unsqueeze(0).expand(b_size, 5, -1)

    # Stage 1: pick nonbasics until Bernoulli stop gate fires (or max_nonbasics reached).
    max_steps = build_batch.max_nonbasics + 1
    for _ in range(max_steps):
        if bool(np.all(build_batch.stage1_done)):
            break
        cand_rem, card_mask_np, can_stop_np, must_stop_np = (
            build_batch.stage1_legal_state()
        )
        in_nb_t = from_numpy(build_batch.in_deck_nb.astype(np.int64), dev)
        rem_nb_t = from_numpy(
            np.clip(cand_rem, 0, REM_BUCKETS - 2).astype(np.int64), dev
        )
        size_t = from_numpy(build_batch.nb_sizes.astype(np.int64), dev)
        mask_t = from_numpy(card_mask_np, dev)

        card_logits, stop_logit = model.forward_stage1(
            nb_vecs, nb_valid, in_nb_t, rem_nb_t, size_t, mask_t
        )
        temp = max(temperature, 1e-4)
        scaled_cards = card_logits if temp == 1.0 else (card_logits / temp)
        scaled_cards = scaled_cards.masked_fill(~mask_t, -1e9)
        scaled_stop = stop_logit if temp == 1.0 else (stop_logit / temp)

        if greedy:
            choose_stop_np = to_numpy(scaled_stop >= 0.0)
            chosen_card_np = to_numpy(scaled_cards.argmax(dim=-1))
        else:
            p_stop = torch.sigmoid(scaled_stop)
            u = torch.rand(p_stop.shape, device=dev, generator=generator)
            choose_stop_np = to_numpy(u < p_stop)
            # Rows with all-masked cards (must_stop or done) need safe dummy probs for multinomial.
            has_card = mask_t.any(dim=-1)
            safe_logits = torch.where(
                has_card[:, None], scaled_cards, torch.zeros_like(scaled_cards)
            )
            probs = F.softmax(safe_logits, dim=-1)
            chosen_card_np = to_numpy(
                torch.multinomial(probs, num_samples=1, generator=generator).squeeze(-1)
            )

        stop_flags = must_stop_np | (can_stop_np & choose_stop_np)
        build_batch.step_stage1(stop_flags, chosen_card_np)

    # Stage 2: allocate exact K_basics = 40 - nb_sizes across WUBRG in ONE forward pass.
    cand_rem_final = np.where(
        build_batch.cand_valid, build_batch.cand_caps - build_batch.in_deck_nb, 0
    )
    in_nb_t = from_numpy(build_batch.in_deck_nb.astype(np.int64), dev)
    rem_nb_t = from_numpy(
        np.clip(cand_rem_final, 0, REM_BUCKETS - 2).astype(np.int64), dev
    )
    size_t = from_numpy(build_batch.nb_sizes.astype(np.int64), dev)
    basic_logits = model.forward_stage2_basics(
        basic_vecs, nb_vecs, nb_valid, in_nb_t, rem_nb_t, size_t
    )
    temp = max(temperature, 1e-4)
    scaled_b = basic_logits if temp == 1.0 else (basic_logits / temp)
    basic_probs = to_numpy(F.softmax(scaled_b, dim=-1))

    basic_counts = np.zeros((b_size, 5), dtype=np.int32)
    for b in range(b_size):
        k_bas = build_batch.target_deck_size - int(build_batch.nb_sizes[b])
        if greedy:
            basic_counts[b] = allocate_basics_largest_remainder(basic_probs[b], k_bas)
        else:
            probs_t = from_numpy(basic_probs[b], dev)
            draws = torch.multinomial(
                probs_t, num_samples=k_bas, replacement=True, generator=generator
            )
            binc = torch.bincount(draws, minlength=5)
            basic_counts[b] = to_numpy(binc).astype(np.int32)

    build_batch.apply_stage2_basics(basic_counts)
    specs = build_batch.to_specs()
    decks = build_batch.to_decks(verify=verify)
    return specs, decks


# ---------------------------------------------------------------------------
# Batched encoding of arbitrary `(PoolBuildInfo, DeckSpec)` collections


@dataclass(frozen=True)
class PackedDeckBatch:
    """Dense tensor pack of `(PoolBuildInfo, DeckSpec)` pairs for `V_deck` & JEPA."""

    unique_def_ids: tuple[int, ...]  # 5 basics at 0..4, then pool nonbasics
    cand_unique_idx: np.ndarray  # int64 [B, M_nb]
    nb_valid: np.ndarray  # bool [B, M_nb]
    in_deck_nb: np.ndarray  # int64 [B, M_nb]
    rem_nb: np.ndarray  # int64 [B, M_nb]
    basic_counts: np.ndarray  # int64 [B, 5]


def pack_deck_specs(
    pairs: Sequence[tuple[PoolBuildInfo, DeckSpec]],
) -> PackedDeckBatch:
    """Pack a list of `(PoolBuildInfo, DeckSpec)` pairs into dense host arrays."""
    basics = basic_land_def_ids()
    unique_map: dict[int, int] = {cid: i for i, cid in enumerate(basics)}
    for info, _ in pairs:
        for cid in info.nonbasic_def_ids:
            unique_map.setdefault(cid, len(unique_map))

    b_size = len(pairs)
    max_nb = max(1, max(len(info.nonbasic_def_ids) for info, _ in pairs))
    cand_unique_idx = np.zeros((b_size, max_nb), dtype=np.int64)
    nb_valid = np.zeros((b_size, max_nb), dtype=bool)
    in_deck_nb = np.zeros((b_size, max_nb), dtype=np.int64)
    rem_nb = np.zeros((b_size, max_nb), dtype=np.int64)
    basic_counts = np.zeros((b_size, 5), dtype=np.int64)

    for b, (info, spec) in enumerate(pairs):
        for m, (cid, cap, cnt) in enumerate(
            zip(
                info.nonbasic_def_ids,
                info.nonbasic_caps,
                spec.nonbasic_counts,
                strict=True,
            )
        ):
            cand_unique_idx[b, m] = unique_map[cid]
            nb_valid[b, m] = True
            in_deck_nb[b, m] = cnt
            rem_nb[b, m] = max(0, cap - cnt)
        basic_counts[b] = np.asarray(spec.basic_counts, dtype=np.int64)

    return PackedDeckBatch(
        unique_def_ids=tuple(unique_map.keys()),
        cand_unique_idx=cand_unique_idx,
        nb_valid=nb_valid,
        in_deck_nb=in_deck_nb,
        rem_nb=rem_nb,
        basic_counts=basic_counts,
    )


def encode_packed_decks(
    model: TwoStageCardSetModel,
    unique_card_vecs: Tensor,  # [U, D], 0..4 are basics
    packed: PackedDeckBatch,
) -> tuple[Tensor, Tensor]:
    """Encode all packed decks -> `(z_deck [B, W], v_deck [B])`."""
    dev = unique_card_vecs.device
    b_size = packed.nb_valid.shape[0]
    basic_vecs = unique_card_vecs[:5].unsqueeze(0).expand(b_size, 5, -1)
    nb_vecs = unique_card_vecs[from_numpy(packed.cand_unique_idx, dev)]
    return model.encode_complete_deck(
        basic_vecs,
        from_numpy(packed.basic_counts, dev),
        nb_vecs,
        from_numpy(packed.nb_valid, dev),
        from_numpy(packed.in_deck_nb, dev),
        from_numpy(packed.rem_nb, dev),
    )


# ---------------------------------------------------------------------------
# Losses: Rao-Blackwellized Two-Stage Distillation/BC, V_deck Rank+MSE, JEPA


def two_stage_distillation_loss(
    model: TwoStageCardSetModel,
    unique_card_vecs: Tensor,  # [U, D], 0..4 are basics
    pairs: Sequence[tuple[PoolBuildInfo, DeckSpec]],
    *,
    rng: np.random.Generator,
    weights: Sequence[float] | None = None,
    prefixes_per_deck: int = 4,
    perm_id: int = 0,
    inv_perm: np.ndarray | None = None,
) -> tuple[Tensor, dict[str, float]]:
    """Rao-Blackwellized Stage 1 multi-label CE + Bernoulli Stop BCE + Stage 2 Basic CE.

    When `perm_id != 0`, `unique_card_vecs` was encoded under WUBRG permutation `perm_id`,
    where basic slot `c` (e.g. Plains) now represents color `perm[c]`. The target basic
    counts stay indexed by the same slots `0..4` because slot `c`'s `CatalogTokens` were
    permuted consistently with all nonbasics' `ManaCost` tokens — exact WUBRG equivariance!
    """
    del (
        perm_id,
        inv_perm,
    )  # slot indices 0..4 are already WUBRG-aligned with unique_card_vecs[:5]
    dev = unique_card_vecs.device
    cfg = model.config
    if not pairs:
        zero = unique_card_vecs.sum() * 0.0
        return zero, {
            "distill/stage1_ce": 0.0,
            "distill/stop_bce": 0.0,
            "distill/stage2_basic_ce": 0.0,
            "distill/total": 0.0,
        }

    packed = pack_deck_specs(pairs)
    b_size, max_nb = packed.nb_valid.shape
    w_arr = (
        np.ones(b_size, dtype=np.float32)
        if weights is None
        else np.asarray(weights, dtype=np.float32)
    )
    w_arr = w_arr / max(float(w_arr.mean()), 1e-6)

    # Build Stage 1 random prefixes: `prefixes_per_deck` non-terminal + 1 terminal stop prefix per deck.
    total_s1 = b_size * (prefixes_per_deck + 1)
    s1_pool_idx = np.zeros(total_s1, dtype=np.int64)
    s1_in_nb = np.zeros((total_s1, max_nb), dtype=np.int64)
    s1_rem_nb = np.zeros((total_s1, max_nb), dtype=np.int64)
    s1_sizes = np.zeros(total_s1, dtype=np.int64)
    s1_card_mask = np.zeros((total_s1, max_nb), dtype=bool)
    s1_target_dist = np.zeros((total_s1, max_nb), dtype=np.float32)
    s1_has_card_target = np.zeros(total_s1, dtype=bool)
    s1_stop_target = np.zeros(total_s1, dtype=np.float32)
    s1_has_stop_target = np.zeros(total_s1, dtype=bool)
    s1_row_weight = np.zeros(total_s1, dtype=np.float32)

    row = 0
    for b, (info, spec) in enumerate(pairs):
        m = len(info.nonbasic_def_ids)
        caps = np.asarray(info.nonbasic_caps, dtype=np.int64)
        target_nb = np.asarray(spec.nonbasic_counts, dtype=np.int64)
        expanded = np.repeat(np.arange(m, dtype=np.int64), target_nb)
        n_nb = len(expanded)
        eff_max = min(cfg.max_nonbasics, info.total_nonbasics)

        # `prefixes_per_deck` intermediate prefixes `k in [0, n_nb)`
        for _ in range(prefixes_per_deck):
            rng.shuffle(expanded)
            k = int(rng.integers(0, max(1, n_nb)))
            pref = np.bincount(expanded[:k], minlength=m)
            rem_target = target_nb - pref
            rem_pool = caps - pref
            s1_pool_idx[row] = b
            s1_in_nb[row, :m] = pref
            s1_rem_nb[row, :m] = np.clip(rem_pool, 0, REM_BUCKETS - 2)
            s1_sizes[row] = k
            s1_card_mask[row, :m] = rem_pool > 0
            rem_sum = int(rem_target.sum())
            if rem_sum > 0:
                s1_target_dist[row, :m] = rem_target.astype(np.float32) / float(rem_sum)
                s1_has_card_target[row] = True
            if k >= cfg.min_nonbasics and k < eff_max and bool(np.any(rem_pool > 0)):
                s1_stop_target[row] = 0.0
                s1_has_stop_target[row] = True
            s1_row_weight[row] = w_arr[b]
            row += 1

        # 1 terminal prefix `k == n_nb` teaching STOP_NONBASICS = 1.0
        rem_pool_end = caps - target_nb
        s1_pool_idx[row] = b
        s1_in_nb[row, :m] = target_nb
        s1_rem_nb[row, :m] = np.clip(rem_pool_end, 0, REM_BUCKETS - 2)
        s1_sizes[row] = n_nb
        s1_card_mask[row, :m] = rem_pool_end > 0
        if (
            n_nb >= cfg.min_nonbasics
            and n_nb < eff_max
            and bool(np.any(rem_pool_end > 0))
        ):
            s1_stop_target[row] = 1.0
            s1_has_stop_target[row] = True
        s1_row_weight[row] = w_arr[b]
        row += 1

    # Stage 1 forward pass (vectorized across all prefixes in one batch).
    pool_idx_t = from_numpy(s1_pool_idx, dev)
    cand_idx_base = from_numpy(packed.cand_unique_idx, dev)
    nb_valid_base = from_numpy(packed.nb_valid, dev)
    nb_vecs_s1 = unique_card_vecs[cand_idx_base[pool_idx_t]]
    nb_valid_s1 = nb_valid_base[pool_idx_t]
    mask_t = from_numpy(s1_card_mask, dev)

    card_logits, stop_logit = model.forward_stage1(
        nb_vecs_s1,
        nb_valid_s1,
        from_numpy(s1_in_nb, dev),
        from_numpy(s1_rem_nb, dev),
        from_numpy(s1_sizes, dev),
        mask_t,
    )
    row_w_t = from_numpy(s1_row_weight, dev)
    has_card_t = from_numpy(s1_has_card_target, dev)
    if bool(has_card_t.any().item()):
        log_p = F.log_softmax(card_logits[has_card_t], dim=-1)
        tgt = from_numpy(s1_target_dist[s1_has_card_target], dev)
        per_row_ce = -(tgt * log_p.clamp(min=-30.0)).sum(dim=-1)
        w_c = row_w_t[has_card_t]
        stage1_ce = (per_row_ce * w_c).sum() / w_c.sum().clamp(min=1e-6)
    else:
        stage1_ce = unique_card_vecs.sum() * 0.0

    has_stop_t = from_numpy(s1_has_stop_target, dev)
    if bool(has_stop_t.any().item()):
        stop_tgt = from_numpy(s1_stop_target[s1_has_stop_target], dev)
        per_row_bce = F.binary_cross_entropy_with_logits(
            stop_logit[has_stop_t], stop_tgt, reduction="none"
        )
        w_s = row_w_t[has_stop_t]
        stop_bce = (per_row_bce * w_s).sum() / w_s.sum().clamp(min=1e-6)
    else:
        stop_bce = unique_card_vecs.sum() * 0.0

    # Stage 2 basic-land proportion cross-entropy.
    basic_vecs = unique_card_vecs[:5].unsqueeze(0).expand(b_size, 5, -1)
    nb_vecs_s2 = unique_card_vecs[cand_idx_base]
    nb_sizes_s2 = from_numpy(packed.in_deck_nb.sum(axis=1), dev)
    basic_logits = model.forward_stage2_basics(
        basic_vecs,
        nb_vecs_s2,
        nb_valid_base,
        from_numpy(packed.in_deck_nb, dev),
        from_numpy(packed.rem_nb, dev),
        nb_sizes_s2,
    )
    bas_np = packed.basic_counts.astype(np.float32)
    bas_sum = np.maximum(bas_np.sum(axis=1, keepdims=True), 1.0)
    bas_tgt = from_numpy(bas_np / bas_sum, dev)
    bas_log_p = F.log_softmax(basic_logits, dim=-1)
    per_deck_bas_ce = -(bas_tgt * bas_log_p.clamp(min=-30.0)).sum(dim=-1)
    w_deck_t = from_numpy(w_arr, dev)
    stage2_ce = (per_deck_bas_ce * w_deck_t).sum() / w_deck_t.sum().clamp(min=1e-6)

    total = (
        stage1_ce + cfg.stop_loss_weight * stop_bce + cfg.basic_loss_weight * stage2_ce
    )
    return total, {
        "distill/stage1_ce": float(stage1_ce.detach().item()),
        "distill/stop_bce": float(stop_bce.detach().item()),
        "distill/stage2_basic_ce": float(stage2_ce.detach().item()),
        "distill/total": float(total.detach().item()),
    }


def v_deck_loss(
    model: TwoStageCardSetModel,
    unique_card_vecs: Tensor,
    packed: PackedDeckBatch,
    outcomes: Tensor,  # float32 [B] in [-1, +1]
    pool_group_ids: np.ndarray,  # int64 [B], decks sharing an ID came from the same pool
    *,
    rank_margin_min: float = 0.15,
) -> tuple[Tensor, dict[str, float]]:
    """Combined MSE + within-pool pairwise Bradley-Terry ranking loss for `V_deck`."""
    cfg = model.config
    _, pred_v = encode_packed_decks(model, unique_card_vecs, packed)
    mse = F.mse_loss(pred_v, outcomes)

    # Pairwise ranking within each pool on decisive outcome gaps.
    hi_idx: list[int] = []
    lo_idx: list[int] = []
    out_np = to_numpy(outcomes)
    by_pool: dict[int, list[int]] = {}
    for i, gid in enumerate(pool_group_ids.tolist()):
        by_pool.setdefault(gid, []).append(i)
    for members in by_pool.values():
        if len(members) < 2:
            continue
        for a_i in range(len(members)):
            ia = members[a_i]
            for b_i in range(a_i + 1, len(members)):
                ib = members[b_i]
                diff = float(out_np[ia] - out_np[ib])
                if diff >= rank_margin_min:
                    hi_idx.append(ia)
                    lo_idx.append(ib)
                elif diff <= -rank_margin_min:
                    hi_idx.append(ib)
                    lo_idx.append(ia)

    if hi_idx:
        hi_t = from_numpy(np.asarray(hi_idx, dtype=np.int64), pred_v.device)
        lo_t = from_numpy(np.asarray(lo_idx, dtype=np.int64), pred_v.device)
        diff_v = pred_v[hi_t] - pred_v[lo_t]
        rank_loss = F.softplus(-2.0 * diff_v).mean()
        pair_acc = float((diff_v > 0.0).float().mean().detach().item())
    else:
        rank_loss = pred_v.sum() * 0.0
        pair_acc = 0.5

    total = cfg.value_weight * mse + cfg.rank_weight * rank_loss
    return total, {
        "v_deck/mse": float(mse.detach().item()),
        "v_deck/rank_loss": float(rank_loss.detach().item()),
        "v_deck/pair_acc": pair_acc,
    }


def deck_to_board_jepa_loss(
    model: TwoStageCardSetModel,
    z_decks: Tensor,  # [N_decks, W] encoded at perm_id=0
    viewer_deck_idx: Tensor,  # int64 [N_samples]
    opp_deck_idx: Tensor,  # int64 [N_samples]
    turn_buckets: Tensor,  # int64 [N_samples] in {0, 1, 2}
    target_boards: Tensor,  # float32 [N_samples, jepa_target_dim] (stop_grad EMA_BoardEncoder)
) -> tuple[Tensor, dict[str, float]]:
    """Matchup-conditioned Deck-to-Board JEPA loss (smooth L1 + cosine distance)."""
    if viewer_deck_idx.numel() == 0:
        zero = z_decks.sum() * 0.0
        return zero, {"jepa/loss": 0.0, "jepa/cos_sim": 0.0, "jepa/samples": 0.0}
    pred = model.predict_jepa_board(
        z_decks[viewer_deck_idx], z_decks[opp_deck_idx], turn_buckets
    )
    target = target_boards.detach().float()
    l1 = F.smooth_l1_loss(pred, target)
    cos = F.cosine_similarity(pred, target, dim=-1).mean()
    loss = l1 + (1.0 - cos)
    return loss, {
        "jepa/loss": float(loss.detach().item()),
        "jepa/cos_sim": float(cos.detach().item()),
        "jepa/samples": float(viewer_deck_idx.numel()),
    }


# ---------------------------------------------------------------------------
# Fast test-time V_deck-guided local-swap search (`search-time` vs `policy-only`)


@torch.no_grad()
def search_time_refine_decks(
    model: TwoStageCardSetModel,
    card_encoder: CardRulesEncoder,
    pool_infos: Sequence[PoolBuildInfo],
    initial_specs: Sequence[DeckSpec],
    *,
    rounds: int = 3,
    neighbors_per_round: int = 16,
    seed: int = 0,
) -> tuple[list[DeckSpec], list[Any]]:
    """Hill-climb from `initial_specs` using `V_deck` over local spell-swap & mana mutations."""
    rng = np.random.default_rng(seed)
    model.eval()
    card_encoder.eval()

    # Pre-encode all unique cards across all pools once.
    basics = basic_land_def_ids()
    unique_map: dict[int, int] = {cid: i for i, cid in enumerate(basics)}
    for info in pool_infos:
        for cid in info.nonbasic_def_ids:
            unique_map.setdefault(cid, len(unique_map))
    unique_defs = tuple(unique_map.keys())
    unique_vecs = card_encoder.encode_definitions(unique_defs, perm_id=0)

    best_specs = list(initial_specs)
    cfg = model.config

    for _ in range(rounds):
        cand_pairs: list[tuple[PoolBuildInfo, DeckSpec]] = []
        slices: list[tuple[int, int]] = []
        for info, cur in zip(pool_infos, best_specs, strict=True):
            start = len(cand_pairs)
            cand_pairs.append((info, cur))
            for j in range(neighbors_per_round):
                if j % 2 == 0:
                    mut = mutate_spell_swap(info, cur, rng, min_swaps=1, max_swaps=3)
                else:
                    mut = mutate_mana_and_curve(
                        info,
                        cur,
                        rng,
                        min_nonbasics=cfg.min_nonbasics,
                        max_nonbasics=cfg.max_nonbasics,
                    )
                cand_pairs.append((info, mut))
            slices.append((start, len(cand_pairs)))

        packed = pack_deck_specs(cand_pairs)
        # Re-index `packed.cand_unique_idx` into our pre-encoded `unique_defs` table.
        remap = np.asarray(
            [unique_map[cid] for cid in packed.unique_def_ids], dtype=np.int64
        )
        remapped_idx = remap[packed.cand_unique_idx]
        remapped = PackedDeckBatch(
            unique_def_ids=unique_defs,
            cand_unique_idx=remapped_idx,
            nb_valid=packed.nb_valid,
            in_deck_nb=packed.in_deck_nb,
            rem_nb=packed.rem_nb,
            basic_counts=packed.basic_counts,
        )
        # Score in chunks to keep memory tiny on M4 Max / CPU.
        scores_list: list[np.ndarray] = []
        chunk = 128
        for s in range(0, len(cand_pairs), chunk):
            e = min(s + chunk, len(cand_pairs))
            sub = PackedDeckBatch(
                unique_def_ids=unique_defs,
                cand_unique_idx=remapped.cand_unique_idx[s:e],
                nb_valid=remapped.nb_valid[s:e],
                in_deck_nb=remapped.in_deck_nb[s:e],
                rem_nb=remapped.rem_nb[s:e],
                basic_counts=remapped.basic_counts[s:e],
            )
            _, v = encode_packed_decks(model, unique_vecs, sub)
            scores_list.append(to_numpy(v))
        all_scores = np.concatenate(scores_list, axis=0)
        for p_idx, (start, end) in enumerate(slices):
            best_local = int(np.argmax(all_scores[start:end]))
            best_specs[p_idx] = cand_pairs[start + best_local][1]

    decks = [
        deck_spec_to_deck(info, spec, verify=True)
        for info, spec in zip(pool_infos, best_specs, strict=True)
    ]
    return best_specs, decks


# ---------------------------------------------------------------------------
# Checkpoint persistence


def save_two_stage_builder(
    path: Path,
    builder: TwoStageCardSetModel,
    *,
    card_encoder: CardRulesEncoder,
    policy_config: PolicyConfig,
    extra_meta: Mapping[str, str] | None = None,
) -> None:
    arrays: dict[str, np.ndarray] = {
        f"builder/{k}": v.detach().cpu().float().numpy()
        for k, v in builder.state_dict().items()
    }
    for k, v in card_encoder.state_dict().items():
        arrays[f"encoder/{k}"] = v.detach().cpu().float().numpy()
    metadata: dict[str, str] = {
        "format": TWO_STAGE_BUILDER_FORMAT,
        "builder_config": builder.config.model_dump_json(),
        "card_input_dim": str(builder.card_input_dim),
        "policy_config": json.dumps(asdict(policy_config)),
    }
    if extra_meta:
        metadata.update({str(k): str(v) for k, v in extra_meta.items()})
    path.parent.mkdir(parents=True, exist_ok=True)
    with atomic_output(path) as output:
        output.write(encode_safetensors(arrays, metadata))


def load_two_stage_builder(
    path: Path,
    *,
    device: str | torch.device = "cpu",
) -> tuple[TwoStageCardSetModel, CardRulesEncoder, dict[str, str]]:
    arrays, meta = read_safetensors(path)
    if meta.get("format") != TWO_STAGE_BUILDER_FORMAT:
        raise ValueError(
            f"unsupported two-stage deck builder format: {meta.get('format')!r}"
        )
    cfg = TwoStageDeckBuilderConfig.model_validate_json(meta["builder_config"])
    card_input_dim = int(meta["card_input_dim"])
    p_cfg = PolicyConfig(**json.loads(meta["policy_config"]))
    dev = torch.device(device)

    builder = TwoStageCardSetModel(cfg, card_input_dim=card_input_dim).to(dev)
    builder.load_state_dict(
        {
            k.removeprefix("builder/"): torch.from_numpy(v.copy())
            for k, v in arrays.items()
            if k.startswith("builder/")
        }
    )
    encoder = CardRulesEncoder(p_cfg).to(dev)
    encoder.load_state_dict(
        {
            k.removeprefix("encoder/"): torch.from_numpy(v.copy())
            for k, v in arrays.items()
            if k.startswith("encoder/")
        }
    )
    return builder, encoder, dict(meta)


# ---------------------------------------------------------------------------
# Check 3 Representation Probes: Zero-shot unseen DFT E0 & Role Clustering


@torch.no_grad()
def extract_card_rule_embeddings(
    encoder: CardRulesEncoder | BoardEncoder,
    definitions: Sequence[int],
    *,
    batch_size: int = 256,
) -> np.ndarray:
    if not definitions:
        return np.zeros((0, 0), dtype=np.float32)
    encoder.eval()
    chunks: list[np.ndarray] = []
    defs = [int(d) for d in definitions]
    for start in range(0, len(defs), batch_size):
        slice_defs = tuple(defs[start : start + batch_size])
        if isinstance(encoder, CardRulesEncoder):
            emb = encoder.encode_definitions(slice_defs, perm_id=0)
        else:
            emb = encoder.encode_card_rules(slice_defs)
        chunks.append(to_numpy(emb.float()))
    return np.concatenate(chunks, axis=0)


class ExternalEmbeddingDeckHypothesizer(OpponentDeckHypothesizer):
    """Plug a frozen external card representation table into `OpponentDeckHypothesizer`."""

    def __init__(
        self,
        fmt: Format,
        external_embeddings: np.ndarray,
        *,
        members: Sequence[MemberFormat] = (),
        archetypes: ArchetypeSettings | None = None,
        sem_dim: int = 64,
        card_dim: int = 128,
        hidden_dim: int = 512,
        context_dim: int = 64,
        dropout: float = 0.1,
        card_dropout: float = 0.15,
        context_dropout: float = 0.25,
    ) -> None:
        super().__init__(
            fmt,
            members=members,
            archetypes=archetypes,
            sem_dim=sem_dim,
            card_dim=card_dim,
            hidden_dim=hidden_dim,
            context_dim=context_dim,
            dropout=dropout,
            card_dropout=card_dropout,
            context_dropout=context_dropout,
        )
        ext = np.asarray(external_embeddings, dtype=np.float32)
        if ext.ndim != 2 or ext.shape[0] != len(self.keys):
            raise ValueError(
                f"external_embeddings must have shape [{len(self.keys)}, D], got {ext.shape}"
            )
        self.ext_dim = int(ext.shape[1])
        self.register_buffer("external_table", torch.from_numpy(ext.copy()))
        self.ext_norm = nn.LayerNorm(self.ext_dim)
        self.ext_proj = nn.Linear(self.ext_dim, self.sem_dim)

    def semantic_embeddings(self) -> Tensor:
        return self.ext_proj(self.ext_norm(self.external_table))


def create_external_e0_trainer(
    fmt: Format,
    external_embeddings: np.ndarray,
    *,
    config: DeckBeliefTraining = DeckBeliefTraining(),
    members: Sequence[MemberFormat] = (),
    archetypes: ArchetypeSettings | None = None,
    device: str | torch.device = "cpu",
    seed: int = 0,
) -> DeckHypothesisTrainer:
    torch_device = torch.device(device)
    cards = format_cards(fmt)
    private_seed = int(seed + config.seed_offset)
    rng = np.random.default_rng(private_seed)
    torch.manual_seed(private_seed)
    model = ExternalEmbeddingDeckHypothesizer(
        fmt,
        external_embeddings,
        members=members,
        archetypes=archetypes,
        sem_dim=config.sem_dim,
        card_dim=config.card_dim,
        hidden_dim=config.hidden_dim,
        context_dim=config.context_dim,
        dropout=config.dropout,
        card_dropout=config.card_dropout,
        context_dropout=config.context_dropout,
    ).to(torch_device)
    optimizer = torch.optim.AdamW(
        model.parameters(),
        lr=config.learning_rate,
        weight_decay=config.weight_decay,
    )
    return DeckHypothesisTrainer(
        config=config,
        fmt=fmt,
        cards=cards,
        model=model,
        optimizer=optimizer,
        buffer=DeckHypothesisBuffer(
            max_games=config.max_games_buffer,
            member_names=tuple(m.name for m in members),
        ),
        cursor=JournalCursor(),
        rng=rng,
        seed=private_seed,
        device=torch_device,
    )
