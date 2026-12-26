"""Purely-learned CatalogTokens deckbuilder (`CardSetModel` + `V_deck`) and WUBRG encoder.

Internal module (off `PUBLIC_MODULES`):
- `CardRulesEncoder` wraps either a live `BoardEncoder` (shared weights with the
  RL pilot in Closed-Loop / Cold Global Loop) or an independent copy initialized
  from a frozen pilot (Sequential arm), and encodes `CatalogTokens` batches with
  exact `5! = 120` WUBRG color-permutation symmetry.
- `CardSetModel` is a permutation-invariant Set Transformer over candidate cards
  in a Limited pool (zero card-ID embeddings, zero `deck_stats` features in the
  CatalogTokens arms), outputting per-card selection logits + `STOP` logit
  (masked by `managym.format.Limited.available` / `can_stop`), scalar `V_deck`,
  and a masked-deck / opponent-deck prediction projection over the legal card
  file.
- `evaluate_e0_with_card_encoder` plugs any arm's `CatalogTokens` encoder into
  the exact 4-fold E0 zero-shot cross-set deck belief benchmark.
"""

from __future__ import annotations

from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from math import sqrt
from pathlib import Path
from typing import Any, Literal

import numpy as np
import torch
from torch import Tensor, nn
from torch.nn import functional as F

from manabot.backends.torch.arrays import from_numpy, to_numpy
from manabot.backends.torch.deck_hypothesis import OpponentDeckHypothesizer
from manabot.backends.torch.deck_hypothesis_fit import (
    DeckHypothesisTrainer,
)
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
from manabot.training.built_decks import (
    LimitedBuildBatch,
    WubrgTokenSymmetry,
    catalog_card_features_21d,
    wubrg_token_symmetry,
)

DECK_BUILDER_FORMAT = "stage2-deck-builder/v1"
IN_DECK_BUCKETS = 19  # 0..18+ copies in deck
REM_BUCKETS = 7  # 0..5 remaining in pool, 6 = 6+ / unlimited basic
MAX_DECK_SIZE_TOKEN = 45


class DeckBuilderConfig(StrictModel):
    """Architecture and objective settings for `CardSetModel` deckbuilding."""

    width: int = 256
    heads: int = 4
    set_depth: int = 4
    mlp_mult: int = 4
    backbone: Backbone = "rmsnorm_swiglu"
    max_cards: int = 42
    card_encoder_mode: Literal["shared_catalog_tokens", "yardstick_21d"] = (
        "shared_catalog_tokens"
    )
    wubrg_symmetry: bool = True
    aux_weight: float = 0.25
    value_weight: float = 0.50
    entropy_weight: float = 0.015
    clip_eps: float = 0.20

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
        """Return a `CardBatch` with exact WUBRG color permutation `perm_id`."""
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
# CardRulesEncoder: shared or independent CatalogTokens program encoder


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
    """Encode `CatalogTokens` via `BoardEncoder`'s exact rotary Transformer stack.

    When constructed with `shared_board=...`, references the pilot's live
    `words`, `number`, `transformer`, `program_norm`, and `rope_frequencies`
    parameters directly so Play RL, Build RL, and Masked-Deck aux train one
    shared `CatalogTokens` representation.
    """

    def __init__(
        self,
        policy_config: PolicyConfig,
        *,
        shared_board: BoardEncoder | None = None,
        catalog: ProgramCatalog | None = None,
    ) -> None:
        super().__init__()
        self.policy_config = policy_config
        self.width = policy_config.width
        self.is_shared = shared_board is not None
        if shared_board is not None:
            self.catalog = shared_board.vocabulary.catalog
            self.words = shared_board.words
            self.number = shared_board.number
            self.transformer = shared_board.transformer
            self.program_norm = shared_board.program_norm
            self.rope_frequencies = shared_board.rope_frequencies
        else:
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
        """Create an independent trainable copy initialized from `board`."""
        enc = cls(board.config, shared_board=None, catalog=board.vocabulary.catalog)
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
        """Encode distinct card definitions in `card_batch` -> `[N_cards, width]`."""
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
# Permutation-invariant Set Transformer Deckbuilder (`CardSetModel` + `V_deck`)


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

    def __init__(self, config: DeckBuilderConfig) -> None:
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
        """Self-attend over `[B, S, D]` with boolean `valid_mask` `[B, S]`."""
        b, s, d = x.shape
        qkv = self.qkv(self.attn_norm(x)).view(b, s, 3, self.heads, self.head_dim)
        q, k, v = qkv.unbind(dim=2)
        q, k = qk_rms_norm(q, k, 1.3)
        q = q.transpose(1, 2)
        k = k.transpose(1, 2)
        v = v.transpose(1, 2)
        attn_mask = valid_mask[:, None, None, :]  # [B, 1, 1, S]
        attn = F.scaled_dot_product_attention(q, k, v, attn_mask=attn_mask)
        x = x + self.out_proj(attn.transpose(1, 2).reshape(b, s, d))
        return x + self.mlp(self.mlp_norm(x))


class CardSetModel(nn.Module):
    """Purely-learned Limited whole-deck builder, `V_deck`, and masked-deck aux head.

    Never reads card IDs. In `shared_catalog_tokens` mode, every card enters
    strictly through `card_embeddings` produced by `BoardEncoder.encode_card_rules`.
    In `yardstick_21d` mode (diagnostic control only), cards enter through the
    21D `deck_stats + colored_sources` vector.
    """

    def __init__(
        self,
        config: DeckBuilderConfig,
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
        self.can_stop_emb = nn.Embedding(2, w)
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
        # Builder policy heads (card selection + STOP).
        self.card_logit = layer_init(nn.Linear(w, 1), gain=0.01)
        self.stop_logit = layer_init(nn.Linear(w, 1), gain=0.01)
        # V_deck(pool, deck) scalar value head kept in FP32.
        self.value_head = nn.Sequential(
            layer_init(nn.Linear(3 * w, w)),
            nn.SiLU(),
            layer_init(nn.Linear(w, 1), gain=0.1),
        )
        # Auxiliary masked-deck / opponent-deck query projection onto legal card file.
        self.aux_query = layer_init(nn.Linear(w, card_input_dim))
        self.aux_card_norm = nn.LayerNorm(card_input_dim)

    def encode_state(
        self,
        card_vecs: Tensor,  # [B, M, card_input_dim]
        cand_valid: Tensor,  # bool [B, M]
        in_deck: Tensor,  # int64 [B, M]
        rem_buckets: Tensor,  # int64 [B, M]
        deck_sizes: Tensor,  # int64 [B]
        can_stop: Tensor,  # bool [B]
    ) -> tuple[Tensor, Tensor]:
        """Run the permutation-invariant Set Transformer -> `(deck_h [B,W], card_h [B,M,W])`."""
        b = card_vecs.shape[0]
        c_tok = (
            self.card_in_proj(self.card_in_norm(card_vecs))
            + self.in_deck_emb(in_deck.clamp(0, IN_DECK_BUCKETS - 1))
            + self.rem_emb(rem_buckets.clamp(0, REM_BUCKETS - 1))
        )
        cls_tok = (
            self.deck_cls.expand(b, 1, -1)
            + self.deck_size_emb(deck_sizes.clamp(0, MAX_DECK_SIZE_TOKEN)).unsqueeze(1)
            + self.can_stop_emb(can_stop.long()).unsqueeze(1)
        )
        tokens = torch.cat((cls_tok, c_tok), dim=1)  # [B, 1 + M, W]
        valid = torch.cat(
            (torch.ones((b, 1), device=card_vecs.device, dtype=torch.bool), cand_valid),
            dim=1,
        )
        for block in self.blocks:
            tokens = block(tokens, valid)
        tokens = self.trunk_norm(tokens)
        return tokens[:, 0], tokens[:, 1:]

    def forward_build_step(
        self,
        card_vecs: Tensor,
        cand_valid: Tensor,
        in_deck: Tensor,
        rem_buckets: Tensor,
        deck_sizes: Tensor,
        can_stop: Tensor,
        action_mask: Tensor,  # bool [B, M + 1]
    ) -> tuple[Tensor, Tensor]:
        """Return `(masked_logits [B, M+1], v_deck [B])` for one deckbuilding step."""
        deck_h, card_h = self.encode_state(
            card_vecs, cand_valid, in_deck, rem_buckets, deck_sizes, can_stop
        )
        card_logits = self.card_logit(card_h).squeeze(-1)  # [B, M]
        stop_l = self.stop_logit(deck_h)  # [B, 1]
        raw_logits = torch.cat((card_logits, stop_l), dim=1).float()
        masked_logits = raw_logits.masked_fill(~action_mask, -1e9)

        # V_deck reads [deck_cls, mean(in_deck cards), mean(pool cards)] in FP32.
        in_deck_w = (in_deck > 0).float() * cand_valid.float()
        in_deck_mean = (card_h.float() * in_deck_w.unsqueeze(-1)).sum(dim=1) / (
            in_deck_w.sum(dim=1, keepdim=True).clamp(min=1.0)
        )
        pool_w = cand_valid.float()
        pool_mean = (card_h.float() * pool_w.unsqueeze(-1)).sum(dim=1) / (
            pool_w.sum(dim=1, keepdim=True).clamp(min=1.0)
        )
        v_in = torch.cat((deck_h.float(), in_deck_mean, pool_mean), dim=1)
        with torch.autocast(v_in.device.type, enabled=False):
            v_deck = self.value_head(v_in).squeeze(-1)
        return masked_logits, v_deck

    def forward_masked_deck_logits(
        self,
        revealed_vecs: Tensor,  # [B, K, card_input_dim]
        revealed_valid: Tensor,  # bool [B, K]
        revealed_counts: Tensor,  # int64 [B, K]
        revealed_total: Tensor,  # int64 [B]
        legal_file_vecs: Tensor,  # [F, card_input_dim]
    ) -> Tensor:
        """Predict unrevealed deck card logits `[B, F]` over the set's legal card file."""
        rem_zeros = torch.zeros_like(revealed_counts)
        can_stop_false = torch.zeros_like(revealed_total, dtype=torch.bool)
        deck_h, _ = self.encode_state(
            revealed_vecs,
            revealed_valid,
            revealed_counts,
            rem_zeros,
            revealed_total,
            can_stop_false,
        )
        q = self.aux_query(deck_h).float()  # [B, card_input_dim]
        keys = self.aux_card_norm(legal_file_vecs).float()  # [F, card_input_dim]
        scale = 1.0 / sqrt(float(self.card_input_dim))
        return (q @ keys.transpose(0, 1)) * scale


# ---------------------------------------------------------------------------
# Batched whole-deck rollout + PPO & masked-deck auxiliary losses


@dataclass
class BuildTrajectoryBatch:
    """Complete whole-deck build trajectories over one batch of pools."""

    build_batch: LimitedBuildBatch
    decks: list[Any]  # list[managym.Deck]
    # Step tensors `[T, B, ...]`
    in_deck: Tensor  # int64 [T, B, M]
    rem_buckets: Tensor  # int64 [T, B, M]
    deck_sizes: Tensor  # int64 [T, B]
    can_stop: Tensor  # bool [T, B]
    action_masks: Tensor  # bool [T, B, M + 1]
    actions: Tensor  # int64 [T, B]
    log_probs: Tensor  # float32 [T, B]
    values: Tensor  # float32 [T, B]
    active: Tensor  # bool [T, B] (True before row chose STOP)


@torch.no_grad()
def rollout_deck_builds(
    model: CardSetModel,
    unique_card_vecs: Tensor,  # [U, card_input_dim]
    build_batch: LimitedBuildBatch,
    *,
    temperature: float = 1.0,
    greedy: bool = False,
    generator: torch.Generator | None = None,
    verify: bool = True,
) -> BuildTrajectoryBatch:
    """Build complete legal Limited decks autoregressively using `Limited.available`/`can_stop`."""
    device = unique_card_vecs.device
    cand_unique_idx = from_numpy(build_batch.cand_unique_idx, device)
    cand_valid = from_numpy(build_batch.cand_valid, device)
    card_vecs = unique_card_vecs[cand_unique_idx]  # [B, M, D]

    in_deck_steps: list[Tensor] = []
    rem_steps: list[Tensor] = []
    size_steps: list[Tensor] = []
    stop_steps: list[Tensor] = []
    mask_steps: list[Tensor] = []
    act_steps: list[Tensor] = []
    lp_steps: list[Tensor] = []
    val_steps: list[Tensor] = []
    active_steps: list[Tensor] = []

    max_steps = build_batch.max_cards + 1
    for _ in range(max_steps):
        if bool(np.all(build_batch.done)):
            break
        active_np = ~build_batch.done
        cand_rem, can_stop_np, mask_np = build_batch.legal_state()
        rem_bucket_np = np.where(
            build_batch.cand_is_basic,
            REM_BUCKETS - 1,
            np.clip(cand_rem, 0, REM_BUCKETS - 2),
        )

        in_deck_t = from_numpy(build_batch.in_deck.astype(np.int64), device)
        rem_t = from_numpy(rem_bucket_np.astype(np.int64), device)
        size_t = from_numpy(build_batch.deck_sizes.astype(np.int64), device)
        stop_t = from_numpy(can_stop_np, device)
        mask_t = from_numpy(mask_np, device)
        active_t = from_numpy(active_np, device)

        logits, values = model.forward_build_step(
            card_vecs, cand_valid, in_deck_t, rem_t, size_t, stop_t, mask_t
        )
        scaled = logits if temperature == 1.0 else (logits / max(temperature, 1e-4))
        scaled = scaled.masked_fill(~mask_t, -1e9)
        log_probs_all = F.log_softmax(scaled, dim=-1)
        if greedy:
            actions_t = scaled.argmax(dim=-1)
        else:
            probs = log_probs_all.exp()
            actions_t = torch.multinomial(
                probs, num_samples=1, generator=generator
            ).squeeze(-1)
        chosen_lp = log_probs_all.gather(1, actions_t[:, None]).squeeze(-1)

        in_deck_steps.append(in_deck_t)
        rem_steps.append(rem_t)
        size_steps.append(size_t)
        stop_steps.append(stop_t)
        mask_steps.append(mask_t)
        act_steps.append(actions_t)
        lp_steps.append(chosen_lp)
        val_steps.append(values)
        active_steps.append(active_t)

        build_batch.step(to_numpy(actions_t))

    decks = build_batch.to_decks(verify=verify)
    return BuildTrajectoryBatch(
        build_batch=build_batch,
        decks=decks,
        in_deck=torch.stack(in_deck_steps, dim=0),
        rem_buckets=torch.stack(rem_steps, dim=0),
        deck_sizes=torch.stack(size_steps, dim=0),
        can_stop=torch.stack(stop_steps, dim=0),
        action_masks=torch.stack(mask_steps, dim=0),
        actions=torch.stack(act_steps, dim=0),
        log_probs=torch.stack(lp_steps, dim=0),
        values=torch.stack(val_steps, dim=0),
        active=torch.stack(active_steps, dim=0),
    )


def deck_builder_rl_loss(
    model: CardSetModel,
    unique_card_vecs: Tensor,
    trajectories: BuildTrajectoryBatch,
    outcomes: Tensor,  # float32 [B] in [-1, +1]
    *,
    builds_per_pool: int = 2,
    step_subsample: int | None = None,
    rng: np.random.Generator | None = None,
) -> tuple[Tensor, dict[str, float]]:
    """Compute clipped policy-gradient + `V_deck` MSE + entropy loss on whole-deck outcomes.

    Combines within-pool CRN sibling contrast `(r_{i,k} - mean_k r_{i,k})` with
    critic-baseline advantage `(r_{i,k} - V_deck)` so both relative pool choices
    and absolute deck strength drive learning cleanly.
    """
    cfg = model.config
    device = unique_card_vecs.device
    t_len, b_size = trajectories.actions.shape
    cand_unique_idx = from_numpy(trajectories.build_batch.cand_unique_idx, device)
    cand_valid = from_numpy(trajectories.build_batch.cand_valid, device)
    card_vecs = unique_card_vecs[cand_unique_idx]  # [B, M, D]

    if step_subsample is not None and step_subsample < t_len:
        gen = np.random.default_rng(0) if rng is None else rng
        chosen_steps = sorted(
            gen.choice(t_len, size=step_subsample, replace=False).tolist()
        )
    else:
        chosen_steps = list(range(t_len))

    # Within-pool relative outcome contrast cancels pool & opponent strength noise.
    if builds_per_pool > 1 and b_size % builds_per_pool == 0:
        grouped = outcomes.view(-1, builds_per_pool)
        rel_adv = (grouped - grouped.mean(dim=1, keepdim=True)).reshape(b_size)
    else:
        rel_adv = outcomes - outcomes.mean()

    policy_losses: list[Tensor] = []
    value_losses: list[Tensor] = []
    entropies: list[Tensor] = []
    clip_fracs: list[Tensor] = []

    for t in chosen_steps:
        active = trajectories.active[t]
        if not bool(active.any().item()):
            continue
        logits, pred_v = model.forward_build_step(
            card_vecs,
            cand_valid,
            trajectories.in_deck[t],
            trajectories.rem_buckets[t],
            trajectories.deck_sizes[t],
            trajectories.can_stop[t],
            trajectories.action_masks[t],
        )
        log_probs_all = F.log_softmax(logits, dim=-1)
        probs_all = log_probs_all.exp()
        act = trajectories.actions[t]
        new_lp = log_probs_all.gather(1, act[:, None]).squeeze(-1)
        old_lp = trajectories.log_probs[t].detach()

        critic_adv = outcomes - pred_v.detach()
        adv = 0.5 * rel_adv + 0.5 * critic_adv
        active_f = active.float()
        denom = active_f.sum().clamp(min=1.0)
        # Standardize advantage across active rows in the batch.
        adv_mean = (adv * active_f).sum() / denom
        adv_var = (((adv - adv_mean) ** 2) * active_f).sum() / denom
        adv_norm = (adv - adv_mean) / (adv_var.sqrt() + 1e-6)

        ratio = (new_lp - old_lp).clamp(-10.0, 10.0).exp()
        surr1 = ratio * adv_norm
        surr2 = ratio.clamp(1.0 - cfg.clip_eps, 1.0 + cfg.clip_eps) * adv_norm
        p_loss = -(torch.minimum(surr1, surr2) * active_f).sum() / denom

        v_loss = (((pred_v - outcomes) ** 2) * active_f).sum() / denom
        ent = (
            -(probs_all * log_probs_all.clamp(min=-20.0)).sum(dim=-1) * active_f
        ).sum() / denom
        clipped = ((ratio - 1.0).abs() > cfg.clip_eps).float()
        clip_frac = (clipped * active_f).sum() / denom

        policy_losses.append(p_loss)
        value_losses.append(v_loss)
        entropies.append(ent)
        clip_fracs.append(clip_frac)

    if not policy_losses:
        zero = unique_card_vecs.sum() * 0.0
        return zero, {
            "build/policy_loss": 0.0,
            "build/v_deck_mse": 0.0,
            "build/entropy": 0.0,
            "build/clip_frac": 0.0,
        }

    p_mean = torch.stack(policy_losses).mean()
    v_mean = torch.stack(value_losses).mean()
    e_mean = torch.stack(entropies).mean()
    c_mean = torch.stack(clip_fracs).mean()
    total = p_mean + cfg.value_weight * v_mean - cfg.entropy_weight * e_mean
    return total, {
        "build/policy_loss": float(p_mean.detach().item()),
        "build/v_deck_mse": float(v_mean.detach().item()),
        "build/entropy": float(e_mean.detach().item()),
        "build/clip_frac": float(c_mean.detach().item()),
    }


def masked_deck_aux_loss(
    model: CardSetModel,
    legal_file_vecs: Tensor,  # [F, card_input_dim]
    deck_counts: np.ndarray,  # int32 [B, F] real decks aligned to legal file
    *,
    rng: np.random.Generator,
) -> tuple[Tensor, float]:
    """Masked-deck / opponent-deck CE loss over the set's legal card file.

    Samples a random subset of revealed cards (`k in [4, 24]`) from each deck,
    encodes the revealed multiset with `CardSetModel`, and predicts the
    remaining unrevealed cards over the entire legal card file `legal_file_vecs`.
    """
    device = legal_file_vecs.device
    b_size, num_cards = deck_counts.shape
    max_k = 24
    rev_idx = np.zeros((b_size, max_k), dtype=np.int64)
    rev_cnt = np.zeros((b_size, max_k), dtype=np.int64)
    rev_valid = np.zeros((b_size, max_k), dtype=bool)
    rev_total = np.zeros(b_size, dtype=np.int64)
    targets = np.zeros((b_size, num_cards), dtype=np.float32)

    for b in range(b_size):
        row = deck_counts[b]
        # Expand multiset of cards, shuffle, split into revealed + target.
        cards_expanded = np.repeat(np.arange(num_cards, dtype=np.int64), row)
        total = len(cards_expanded)
        if total < 6:
            continue
        rng.shuffle(cards_expanded)
        k = int(rng.integers(4, min(max_k, total - 2) + 1))
        rev_cards = cards_expanded[:k]
        rem_cards = cards_expanded[k:]
        uniq, cnts = np.unique(rev_cards, return_counts=True)
        m = min(len(uniq), max_k)
        rev_idx[b, :m] = uniq[:m]
        rev_cnt[b, :m] = cnts[:m]
        rev_valid[b, :m] = True
        rev_total[b] = k
        rem_uniq, rem_cnts = np.unique(rem_cards, return_counts=True)
        targets[b, rem_uniq] = rem_cnts.astype(np.float32) / float(len(rem_cards))

    has_target = targets.sum(axis=1) > 0
    if not np.any(has_target):
        zero = legal_file_vecs.sum() * 0.0
        return zero, 0.0

    rev_idx_t = from_numpy(rev_idx[has_target], device)
    rev_cnt_t = from_numpy(rev_cnt[has_target], device)
    rev_valid_t = from_numpy(rev_valid[has_target], device)
    rev_total_t = from_numpy(rev_total[has_target], device)
    target_t = from_numpy(targets[has_target], device)

    rev_vecs = legal_file_vecs[rev_idx_t]
    logits = model.forward_masked_deck_logits(
        rev_vecs, rev_valid_t, rev_cnt_t, rev_total_t, legal_file_vecs
    )
    log_probs = F.log_softmax(logits, dim=-1)
    loss = -(target_t * log_probs).sum(dim=-1).mean()
    return loss, float(loss.detach().item())


# ---------------------------------------------------------------------------
# Checkpoint persistence (builder + optional standalone CardRulesEncoder)


def save_deck_builder(
    path: Path,
    builder: CardSetModel,
    *,
    card_encoder: CardRulesEncoder | None = None,
    policy_config: PolicyConfig | None = None,
    extra_meta: Mapping[str, str] | None = None,
) -> None:
    """Write `CardSetModel` (and optionally its `CardRulesEncoder`) to safetensors."""
    arrays: dict[str, np.ndarray] = {
        f"builder/{k}": v.detach().cpu().float().numpy()
        for k, v in builder.state_dict().items()
    }
    has_encoder = card_encoder is not None
    if card_encoder is not None:
        for k, v in card_encoder.state_dict().items():
            arrays[f"encoder/{k}"] = v.detach().cpu().float().numpy()
    metadata: dict[str, str] = {
        "format": DECK_BUILDER_FORMAT,
        "builder_config": builder.config.model_dump_json(),
        "card_input_dim": str(builder.card_input_dim),
        "has_encoder": "true" if has_encoder else "false",
    }
    if policy_config is not None:
        from dataclasses import asdict
        import json

        metadata["policy_config"] = json.dumps(asdict(policy_config))
    if extra_meta:
        metadata.update({str(k): str(v) for k, v in extra_meta.items()})
    path.parent.mkdir(parents=True, exist_ok=True)
    with atomic_output(path) as output:
        output.write(encode_safetensors(arrays, metadata))


def load_deck_builder(
    path: Path,
    *,
    device: str | torch.device = "cpu",
    shared_board: BoardEncoder | None = None,
) -> tuple[CardSetModel, CardRulesEncoder | None, dict[str, str]]:
    """Restore `CardSetModel` (and optional `CardRulesEncoder`) from safetensors."""
    import json

    arrays, meta = read_safetensors(path)
    if meta.get("format") != DECK_BUILDER_FORMAT:
        raise ValueError(
            f"unsupported deck builder checkpoint format: {meta.get('format')!r}"
        )
    cfg = DeckBuilderConfig.model_validate_json(meta["builder_config"])
    card_input_dim = int(meta["card_input_dim"])
    dev = torch.device(device)
    builder = CardSetModel(cfg, card_input_dim=card_input_dim).to(dev)
    builder_state = {
        k.removeprefix("builder/"): torch.from_numpy(v.copy())
        for k, v in arrays.items()
        if k.startswith("builder/")
    }
    builder.load_state_dict(builder_state)

    encoder: CardRulesEncoder | None = None
    if shared_board is not None:
        encoder = CardRulesEncoder(shared_board.config, shared_board=shared_board)
    elif meta.get("has_encoder") == "true" and "policy_config" in meta:
        p_cfg = PolicyConfig(**json.loads(meta["policy_config"]))
        encoder = CardRulesEncoder(p_cfg, shared_board=None).to(dev)
        enc_state = {
            k.removeprefix("encoder/"): torch.from_numpy(v.copy())
            for k, v in arrays.items()
            if k.startswith("encoder/")
        }
        encoder.load_state_dict(enc_state)
    return builder, encoder, dict(meta)


# ---------------------------------------------------------------------------
# Check 4 Representation Probes: E0 Cross-Set Deck Belief & Role Clustering


@torch.no_grad()
def extract_card_rule_embeddings(
    encoder: CardRulesEncoder | BoardEncoder,
    definitions: Sequence[int],
    *,
    batch_size: int = 256,
) -> np.ndarray:
    """Extract L2-unnormalized card embeddings `[N, width]` from `CatalogTokens`."""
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
    """Create a `DeckHypothesisTrainer` backed by frozen `external_embeddings`."""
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


def build_yardstick_21d_vectors(
    definitions: Sequence[int], device: torch.device
) -> Tensor:
    """Return 21D `deck_stats + colored_sources` tensor `[N, 21]` (diagnostic yardstick ONLY)."""
    table = catalog_card_features_21d()
    return from_numpy(table[np.asarray(definitions, dtype=np.int64)], device)
