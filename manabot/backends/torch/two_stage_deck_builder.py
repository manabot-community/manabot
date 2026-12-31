"""Stage 2.2 purely-learned `CatalogTokens` Limited deckbuilder: Color-Plan + AR/MDLM + Fixed Stage 2 Basics + JEPA.

Internal module (off `PUBLIC_MODULES`):
- `CardRulesEncoder` wraps `BoardEncoder`'s exact rotary Transformer stack over
  `CatalogTokens` (unpermuted by default when fine-tuning from pretrained `geo-fast u2500`).
- `Stage2BasicAllocator` fixes Stage 2.1's `ln(5)` uniform-basic saddle point:
  strictly masks attention to selected nonbasics (`in_deck_nb > 0`, mathematically
  invariant to sideboard cards), computes copy-weighted multi-head bilinear pip-matching
  + selected-only cross-attention + 5-basic self-attention, and uses standard `gain=1.0`
  head initialization with `basic_loss_weight >= 5.0`. Shared identically by all 3 arms.
- `ColorPlanHead` commits Stage 1 (both autoregressive and MDLM) to a learned canonical
  WUBRG color plan (26 subsets: 5 mono, 10 pairs, 10 triples/2c+splash, 1 4+/5c)
  and injects learned per-card on-plan / off-plan bilinear affinity features purely from
  `CatalogTokens` embeddings (zero hand-crafted features, zero card IDs at inference).
- `TwoStageCardSetModel` supports:
  1. `decoder_mode="autoregressive"`: Color-Plan -> sequential Stage 1 nonbasics +
     factored Bernoulli `STOP_NONBASICS` -> `Stage2BasicAllocator` (`plan-bc-exit`,
     `plan-exit-jepa-zero-human`).
  2. `decoder_mode="mdlm"`: Color-Plan + predicted `target_n_nb` -> order-invariant
     Masked-Set Diffusion over pool card copies (`{SIDEBOARD, IN_DECK, MASK}`, parallel
     iterative unmasking + multi-card re-masking refinement guided by `V_deck`/confidence)
     -> `Stage2BasicAllocator` (`mdlm-bc-exit`).
- Complete-deck encoder `(z_deck, V_deck)` and optional matchup-conditioned Deck-to-Board
  JEPA predictor `predictor(z_deck_viewer, z_deck_opp, turn_t) -> stop_grad(EMA_BoardEncoder)`.
"""

from __future__ import annotations

from collections.abc import Mapping, Sequence
from dataclasses import asdict, dataclass
import json
from math import sqrt
from pathlib import Path
from typing import Any, Literal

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
    COLOR_PLAN_MASKS,
    COLOR_PLAN_SIZES,
    DEFAULT_MAX_NONBASICS,
    DEFAULT_MIN_NONBASICS,
    NUM_COLOR_PLANS,
    TARGET_DECK_SIZE,
    DeckSpec,
    PoolBuildInfo,
    TwoStageLimitedBuildBatch,
    WubrgTokenSymmetry,
    allocate_basics_largest_remainder,
    basic_land_def_ids,
    deck_spec_to_deck,
    infer_deck_color_plan,
    mutate_mana_and_curve,
    mutate_spell_swap,
    wubrg_token_symmetry,
)

TWO_STAGE_BUILDER_FORMAT = "stage2-2-deck-builder/v1"
IN_DECK_BUCKETS = 25  # 0..24+ copies in deck
REM_BUCKETS = 7  # 0..5 remaining copies in pool, 6 = unlimited basic
MAX_DECK_SIZE_TOKEN = 45
MAX_COPY_RANK = 8
MDLM_STATE_SIDEBOARD = 0
MDLM_STATE_IN_DECK = 1
MDLM_STATE_MASK = 2
JEPA_TURNS: tuple[int, ...] = (4, 6, 8)
NUM_JEPA_TURNS = len(JEPA_TURNS)

DecoderMode = Literal["autoregressive", "mdlm"]


class TwoStageDeckBuilderConfig(StrictModel):
    """Architecture and objective settings for `TwoStageCardSetModel`."""

    width: int = 256
    heads: int = 4
    set_depth: int = 4
    mlp_mult: int = 4
    syntax_dim: int = 64
    backbone: Backbone = "rmsnorm_swiglu"
    decoder_mode: DecoderMode = "autoregressive"
    min_nonbasics: int = DEFAULT_MIN_NONBASICS
    max_nonbasics: int = DEFAULT_MAX_NONBASICS
    target_deck_size: int = TARGET_DECK_SIZE
    # Disabled by default when fine-tuning from unpermuted `geo-fast u2500`.
    wubrg_symmetry: bool = False
    jepa_enabled: bool = False
    jepa_target_dim: int = 768  # 2 * pilot.width (pooled_board + viewer_node)
    jepa_weight: float = 0.50
    value_weight: float = 0.50
    rank_weight: float = 0.25
    plan_loss_weight: float = 2.0
    basic_loss_weight: float = 5.0
    stop_loss_weight: float = 1.0
    nb_count_loss_weight: float = 2.0
    mdlm_steps: int = 8

    def validate_heads(self) -> None:
        validate_training_head_width(self.width, self.heads)

    @property
    def num_nb_count_classes(self) -> int:
        return self.max_nonbasics - self.min_nonbasics + 1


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


MAX_PROGRAM_POS = 256
TOKEN_PREFIX_LEN = 16


class CatalogTokenConvAttn(nn.Module):
    """Purely-learned prefix-window + dilated 1D-Conv + multi-query attention over `CatalogTokens`.

    Combines a generic 16-token positional prefix window with dilated 1D convolutions
    (receptive field +-9) and 8-query attention pooling over each sub-program's
    `CatalogTokens`, generalizing zero-shot to unseen sets with zero hand-crafted features.
    """

    def __init__(
        self,
        vocab_size: int,
        out_width: int = 64,
        *,
        branch_dim: int = 64,
        num_queries: int = 8,
        prefix_len: int = TOKEN_PREFIX_LEN,
        kernel_size: int = 7,
    ) -> None:
        super().__init__()
        self.branch_dim = branch_dim
        self.num_queries = num_queries
        self.prefix_len = prefix_len
        self.out_width = out_width
        pad1 = kernel_size // 2
        pad2 = (kernel_size // 2) * 2
        self.words = nn.Embedding(vocab_size, branch_dim)
        nn.init.normal_(self.words.weight, std=0.1)
        self.pos_emb = nn.Embedding(MAX_PROGRAM_POS, branch_dim)
        nn.init.normal_(self.pos_emb.weight, std=0.1)
        self.number = layer_init(nn.Linear(2, branch_dim, bias=False), gain=1.0)
        self.conv1 = nn.Conv1d(branch_dim, branch_dim, kernel_size, padding=pad1)
        self.norm1 = nn.LayerNorm(branch_dim)
        self.conv2 = nn.Conv1d(
            branch_dim, branch_dim, kernel_size, padding=pad2, dilation=2
        )
        self.norm2 = nn.LayerNorm(branch_dim)
        self.pool_queries = nn.Parameter(
            torch.randn(num_queries, branch_dim) * (1.0 / sqrt(float(branch_dim)))
        )
        self.prefix_proj = layer_init(nn.Linear(branch_dim, 16))
        total_in = num_queries * branch_dim + prefix_len * 16
        self.out_norm = nn.LayerNorm(total_in)
        self.out_proj = layer_init(nn.Linear(total_in, out_width))

    def forward(self, card_batch: CardBatch[Tensor]) -> Tensor:
        table = card_batch.programs
        dev = self.words.weight.device
        num_cards = (
            int(card_batch.card_slots.max().item()) + 1
            if card_batch.card_slots.numel()
            else 0
        )
        if num_cards == 0:
            return self.words.weight.new_zeros((0, self.out_width))

        offsets = table.pool_offsets
        lengths = offsets[1:] - offsets[:-1]
        n_prog = int(lengths.numel())
        max_len = max(self.prefix_len, int(lengths.max().item()) if n_prog > 0 else 0)
        if n_prog == 0 or max_len == 0:
            return self.words.weight.new_zeros((num_cards, self.out_width))

        raw_num = table.numbers.to(self.number.weight.dtype)
        num_feat = torch.stack(
            (raw_num * 10.0, (raw_num > 0).to(raw_num.dtype)), dim=-1
        )
        flat_tok = self.words(table.words) + self.number(num_feat)
        occ = flat_tok[table.pool_tokens]

        prog_ids = torch.repeat_interleave(
            torch.arange(n_prog, device=dev, dtype=torch.int64), lengths
        )
        pos_in_prog = (
            torch.arange(occ.shape[0], device=dev, dtype=torch.int64)
            - offsets[prog_ids]
        )
        occ = occ + self.pos_emb(pos_in_prog.clamp(0, MAX_PROGRAM_POS - 1))

        padded = occ.new_zeros((n_prog, max_len, self.branch_dim))
        valid = torch.zeros((n_prog, max_len), device=dev, dtype=torch.bool)
        padded[prog_ids, pos_in_prog] = occ
        valid[prog_ids, pos_in_prog] = True
        mask_f = valid.unsqueeze(-1).to(padded.dtype)

        h = padded * mask_f
        h = h + F.silu(self.norm1(self.conv1(h.transpose(1, 2)).transpose(1, 2)))
        h = h * mask_f
        h = h + F.silu(self.norm2(self.conv2(h.transpose(1, 2)).transpose(1, 2)))
        h = h * mask_f

        scores = torch.einsum(
            "nld,qd->nql", h.float(), self.pool_queries.float()
        ) / sqrt(float(self.branch_dim))
        scores = scores.float().masked_fill(~valid[:, None, :], -1e9)
        attn = torch.softmax(scores, dim=-1) * valid[:, None, :].float()
        q_pooled = torch.einsum("nql,nld->nqd", attn, h.float()).reshape(
            n_prog, self.num_queries * self.branch_dim
        )

        pref = self.prefix_proj(h[:, : self.prefix_len, :]) * mask_f[
            :, : self.prefix_len, :
        ]
        pref_flat = pref.float().reshape(n_prog, self.prefix_len * 16)

        joined = torch.cat((q_pooled, pref_flat), dim=-1).to(self.out_proj.weight.dtype)
        prog_out = self.out_proj(self.out_norm(joined))
        cards = prog_out.new_zeros((num_cards, self.out_width))
        return cards.index_add(
            0, card_batch.card_slots, prog_out[card_batch.program_rows]
        )


class CardRulesEncoder(nn.Module):
    """Encode `CatalogTokens` via `BoardEncoder` rotary Transformer concatenated with `CatalogTokenConvAttn`."""

    def __init__(
        self,
        policy_config: PolicyConfig,
        *,
        syntax_dim: int = 64,
        catalog: ProgramCatalog | None = None,
    ) -> None:
        super().__init__()
        self.policy_config = policy_config
        self.base_width = policy_config.width
        self.syntax_dim = syntax_dim
        self.width = policy_config.width + syntax_dim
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
        self.token_branch = CatalogTokenConvAttn(
            len(self.catalog.words),
            out_width=syntax_dim,
            branch_dim=min(64, max(32, syntax_dim)),
            num_queries=8,
            prefix_len=TOKEN_PREFIX_LEN,
            kernel_size=7,
        )
        head_width = policy_config.width // policy_config.heads
        self.register_buffer(
            "rope_frequencies",
            10000.0
            ** (-torch.arange(0, head_width, 2, dtype=torch.float32) / head_width),
            persistent=False,
        )

    @classmethod
    def copy_from_board(
        cls, board: BoardEncoder, *, syntax_dim: int = 64
    ) -> "CardRulesEncoder":
        enc = cls(board.config, syntax_dim=syntax_dim, catalog=board.vocabulary.catalog)
        enc.words.load_state_dict(board.words.state_dict())
        enc.number.load_state_dict(board.number.state_dict())
        enc.transformer.load_state_dict(board.transformer.state_dict())
        assert board.program_norm is not None and enc.program_norm is not None
        enc.program_norm.load_state_dict(board.program_norm.state_dict())
        return enc

    @property
    def device(self) -> torch.device:
        return self.words.weight.device

    def base_parameters(self) -> list[nn.Parameter]:
        """Pretrained `geo-fast` 6-layer rotary Transformer parameters (trained at `encoder_lr`)."""
        return [
            *self.words.parameters(),
            *self.number.parameters(),
            *self.transformer.parameters(),
            *self.program_norm.parameters(),
        ]

    def branch_parameters(self) -> list[nn.Parameter]:
        """Lightweight `CatalogTokenConvAttn` parameters (trained at `builder_lr`)."""
        return list(self.token_branch.parameters())

    def encode_base_batch(self, card_batch: CardBatch[Tensor]) -> Tensor:
        """Run only the pretrained 6-layer `BoardEncoder` rotary Transformer -> `[U, base_width]`."""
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
                if (
                    self.training
                    and hidden.requires_grad
                    and hidden.device.type == "cuda"
                ):
                    hidden = torch.utils.checkpoint.checkpoint(
                        layer,
                        hidden,
                        schedule.offsets,
                        max_len,
                        mps_lengths,
                        cos_a,
                        sin_a,
                        use_reentrant=False,
                    )
                else:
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
        cards = pooled.new_zeros((num_cards, self.base_width))
        return cards.index_add(
            0, card_batch.card_slots, pooled[card_batch.program_rows]
        )

    def encode_card_batch(self, card_batch: CardBatch[Tensor]) -> Tensor:
        """Return concatenated `[base_vecs, syntax_vecs]` of shape `[U, base_width + syntax_dim]`."""
        base = self.encode_base_batch(card_batch)
        syntax = self.token_branch(card_batch)
        return torch.cat((base, syntax), dim=-1)

    def encode_wubrg(self, wubrg_batch: WubrgCardBatch, perm_id: int = 0) -> Tensor:
        return self.encode_card_batch(wubrg_batch.permuted(perm_id))

    def encode_definitions(
        self, definitions: Sequence[int], *, perm_id: int = 0
    ) -> Tensor:
        if not definitions:
            return self.words.weight.new_zeros((0, self.width))
        if perm_id == 0:
            dev_batch = prepare_card_batch(
                tuple(int(d) for d in definitions),
                self.catalog,
                lambda arr: from_numpy(arr, self.device),
                "transformer",
            )
            return self.encode_card_batch(dev_batch)
        wb = WubrgCardBatch.prepare(definitions, self.catalog, self.device)
        return self.encode_wubrg(wb, perm_id=perm_id)


# ---------------------------------------------------------------------------
# Building blocks: SwiGLU, SetTransformerBlock, BilinearCrossAttentionBlock


class _SwiGLU(nn.Module):
    def __init__(self, width: int, hidden: int, output_gain: float) -> None:
        super().__init__()
        self.w_gate = layer_init(nn.Linear(width, hidden, bias=False))
        self.w_up = layer_init(nn.Linear(width, hidden, bias=False))
        self.w_down = layer_init(nn.Linear(hidden, width, bias=False), gain=output_gain)

    def forward(self, x: Tensor) -> Tensor:
        return self.w_down(F.silu(self.w_gate(x)) * self.w_up(x))


def _make_norm(backbone: Backbone, width: int) -> nn.Module:
    return (
        nn.RMSNorm(width, eps=1e-5)
        if backbone == "rmsnorm_swiglu"
        else nn.LayerNorm(width)
    )


def _make_mlp(
    backbone: Backbone, width: int, mlp_mult: int, output_gain: float
) -> nn.Module:
    relu_dim = mlp_mult * width
    if backbone == "rmsnorm_swiglu":
        hidden = max(64, ((2 * relu_dim // 3 + 32) // 64) * 64)
        return _SwiGLU(width, hidden, output_gain)
    return nn.Sequential(
        layer_init(nn.Linear(width, relu_dim)),
        nn.ReLU(),
        layer_init(nn.Linear(relu_dim, width), gain=output_gain),
    )


class SetTransformerBlock(nn.Module):
    """Permutation-invariant pre-norm QK-RMSNorm self-attention + SwiGLU block."""

    def __init__(self, config: TwoStageDeckBuilderConfig) -> None:
        super().__init__()
        config.validate_heads()
        width = config.width
        self.heads = config.heads
        self.head_dim = width // config.heads
        gain = 1.0 / sqrt(2.0 * max(config.set_depth, 1))
        self.attn_norm = _make_norm(config.backbone, width)
        self.qkv = nn.Linear(width, 3 * width)
        nn.init.xavier_uniform_(self.qkv.weight)
        nn.init.zeros_(self.qkv.bias)
        self.out_proj = layer_init(nn.Linear(width, width), gain=gain)
        self.mlp_norm = _make_norm(config.backbone, width)
        self.mlp = _make_mlp(config.backbone, width, config.mlp_mult, gain)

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


# ---------------------------------------------------------------------------
# Shared purely-learned Color Syntax Head + Fixed Stage 2 Basic Allocator + ColorPlanHead


class CardColorSyntaxHead(nn.Module):
    """Purely-learned per-card WUBRG demand & supply projection from `CatalogTokenConvAttn`.

    Reads ONLY the clean `syntax_dim` slice of `card_vecs` (never memorizing set-specific
    gameplay features), giving exact O(1) 1st-order gradients into `CatalogTokenConvAttn`.
    """

    def __init__(self, syntax_dim: int) -> None:
        super().__init__()
        self.syntax_dim = syntax_dim
        self.demand_mlp = nn.Sequential(
            nn.LayerNorm(syntax_dim),
            layer_init(nn.Linear(syntax_dim, 64), gain=sqrt(2.0)),
            nn.SiLU(),
            layer_init(nn.Linear(64, 5), gain=1.0),
        )
        self.supply_mlp = nn.Sequential(
            nn.LayerNorm(syntax_dim),
            layer_init(nn.Linear(syntax_dim, 64), gain=sqrt(2.0)),
            nn.SiLU(),
            layer_init(nn.Linear(64, 5), gain=1.0),
        )

    def forward(self, card_vecs: Tensor) -> tuple[Tensor, Tensor]:
        """Return positive FP32 per-card `(demand [..., 5], supply [..., 5])`."""
        syn = card_vecs[..., -self.syntax_dim :].float()
        with torch.autocast(syn.device.type, enabled=False):
            dem = F.softplus(self.demand_mlp(syn), beta=2.0)
            sup = F.softplus(self.supply_mlp(syn), beta=2.0)
        return dem, sup


class Stage2BasicAllocator(nn.Module):
    """Allocate WUBRG basic lands strictly from selected nonbasics (`in_deck_nb > 0`).

    Zero sideboard leakage: sums purely-learned per-card demand and supply strictly over
    selected nonbasics (`in_deck_nb > 0`) and maps via log-linear pip proportionality.
    """

    def __init__(self, color_syntax: CardColorSyntaxHead) -> None:
        super().__init__()
        self.color_syntax = color_syntax
        self.alpha = nn.Parameter(torch.tensor(1.0))
        self.beta = nn.Parameter(torch.tensor(0.4))

    def forward(
        self,
        basic_vecs: Tensor,  # [B, 5, D] (unused when unpermuted; kept for API clarity)
        nb_vecs: Tensor,  # [B, M_nb, D]
        nb_valid: Tensor,  # bool [B, M_nb]
        in_deck_nb: Tensor,  # int64 [B, M_nb]
    ) -> Tensor:
        """Return FP32 WUBRG basic logits `[B, 5]` strictly from selected nonbasics."""
        del basic_vecs
        sel_mask = nb_valid & (in_deck_nb > 0)
        sel_counts = torch.where(
            sel_mask,
            in_deck_nb.float(),
            torch.zeros_like(in_deck_nb, dtype=torch.float32),
        )
        dem, sup = self.color_syntax(nb_vecs)
        # Strictly zero unselected (sideboard / padded) slots before summation.
        w = sel_counts.unsqueeze(-1)
        deck_dem = (dem * w).sum(dim=1)
        deck_sup = (sup * w).sum(dim=1)
        with torch.autocast(deck_dem.device.type, enabled=False):
            return self.alpha * torch.log(deck_dem.clamp(min=1e-4)) - self.beta * torch.log1p(
                deck_sup
            )


class ColorPlanHead(nn.Module):
    """Predict a canonical 26-way WUBRG color plan and condition Stage 1/MDLM cards purely via `CatalogTokens`."""

    def __init__(
        self, config: TwoStageDeckBuilderConfig, color_syntax: CardColorSyntaxHead
    ) -> None:
        super().__init__()
        w = config.width
        self.color_syntax = color_syntax
        self.register_buffer("plan_masks", torch.from_numpy(COLOR_PLAN_MASKS.copy()))
        self.register_buffer("plan_sizes", torch.from_numpy(COLOR_PLAN_SIZES.copy()))

        self.plan_mlp = nn.Sequential(
            layer_init(nn.Linear(15, 64), gain=sqrt(2.0)),
            nn.SiLU(),
            layer_init(nn.Linear(64, 1), gain=1.0),
        )
        # Per-card on-plan/off-plan conditioning embedding + direct residual logit bias.
        self.card_cond_mlp = nn.Sequential(
            layer_init(nn.Linear(6, w), gain=sqrt(2.0)),
            nn.SiLU(),
            layer_init(nn.Linear(w, w)),
        )
        self.card_plan_bias = nn.Sequential(
            layer_init(nn.Linear(6, 32), gain=sqrt(2.0)),
            nn.SiLU(),
            layer_init(nn.Linear(32, 1), gain=1.0),
        )
        self.plan_mask_proj = layer_init(nn.Linear(6, w))

    def forward_plan(
        self,
        basic_vecs: Tensor,  # [B, 5, D]
        nb_vecs: Tensor,  # [B, M_nb, D]
        nb_valid: Tensor,  # bool [B, M_nb]
        pool_caps: Tensor,  # int64 [B, M_nb]
    ) -> Tensor:
        """Predict FP32 26-way color-plan logits `[B, 26]` from pool-level learned color depth."""
        del basic_vecs
        pool_cnt = torch.where(
            nb_valid, pool_caps.float(), torch.zeros_like(pool_caps, dtype=torch.float32)
        )
        dem, sup = self.color_syntax(nb_vecs)
        pool_dem = (dem * pool_cnt.unsqueeze(-1)).sum(dim=1) / 10.0  # [B, 5]
        pool_sup = (sup * pool_cnt.unsqueeze(-1)).sum(dim=1) / 5.0  # [B, 5]

        b = pool_dem.shape[0]
        pm = self.plan_masks.float()[None, :, :].expand(b, NUM_COLOR_PLANS, 5)
        pd = pool_dem[:, None, :].expand(b, NUM_COLOR_PLANS, 5)
        ps = pool_sup[:, None, :].expand(b, NUM_COLOR_PLANS, 5)
        sz = pm.sum(dim=-1, keepdim=True).clamp(min=1.0)
        act_sum = (pd * pm).sum(dim=-1, keepdim=True)
        act_mean = act_sum / sz
        act_min = pd.masked_fill(pm < 0.5, 1e4).min(dim=-1, keepdim=True).values
        act_max = pd.masked_fill(pm < 0.5, -1e4).max(dim=-1, keepdim=True).values
        inact_sum = (pd * (1.0 - pm)).sum(dim=-1, keepdim=True)
        inact_max = pd.masked_fill(pm > 0.5, -1e4).max(dim=-1, keepdim=True).values
        inact_max = torch.where(sz < 4.5, inact_max, torch.zeros_like(inact_max))
        sup_act = (ps * pm).sum(dim=-1, keepdim=True)
        sz_oh = F.one_hot(sz.squeeze(-1).long().clamp(0, 5), num_classes=6).float()
        feat = torch.cat(
            (
                act_sum,
                act_mean,
                act_min,
                act_max,
                inact_sum,
                inact_max,
                sup_act,
                sz,
                act_min / (act_max + 0.1),
                sz_oh,
            ),
            dim=-1,
        )
        with torch.autocast(feat.device.type, enabled=False):
            return self.plan_mlp(feat).squeeze(-1)

    def condition_cards(
        self,
        basic_vecs: Tensor,  # [B, 5, D]
        nb_vecs: Tensor,  # [B, S, D]
        plan_mask: Tensor,  # float32 [B, 5] in {0, 1}
    ) -> tuple[Tensor, Tensor, Tensor]:
        """Compute `(z_plan [B, W], card_plan_emb [B, S, W], card_plan_bias [B, S])` purely from `CatalogTokens`."""
        del basic_vecs
        dem, sup = self.color_syntax(nb_vecs)  # [B, S, 5]
        pm = plan_mask.float()  # [B, 5]
        on_m = pm[:, None, :]
        off_m = 1.0 - on_m

        on_dem = (dem * on_m).sum(dim=-1)
        off_dem = (dem * off_m).sum(dim=-1)
        on_sup = (sup * on_m).sum(dim=-1)
        off_sup = (sup * off_m).sum(dim=-1)
        card_feat = torch.stack(
            (
                on_dem,
                off_dem,
                on_sup,
                off_sup,
                torch.log1p(on_dem),
                torch.log1p(off_dem),
            ),
            dim=-1,
        )
        card_plan_emb = self.card_cond_mlp(card_feat.to(nb_vecs.dtype))
        with torch.autocast(card_feat.device.type, enabled=False):
            card_bias = self.card_plan_bias(card_feat).squeeze(-1)

        g_feat = torch.cat((pm, pm.sum(dim=-1, keepdim=True) / 5.0), dim=-1).to(
            nb_vecs.dtype
        )
        z_plan = self.plan_mask_proj(g_feat)
        return z_plan, card_plan_emb, card_bias


# ---------------------------------------------------------------------------
# Unified TwoStageCardSetModel (Autoregressive OR Masked-Set Diffusion + Fixed Stage 2)


class TwoStageCardSetModel(nn.Module):
    """Unified purely-learned `CatalogTokens` Limited deckbuilder, `V_deck`, and Deck-to-Board JEPA.

    Supports both `decoder_mode="autoregressive"` (`plan-bc-exit`, `plan-exit-jepa-zero-human`)
    and `decoder_mode="mdlm"` (`mdlm-bc-exit`), sharing the exact same `ColorPlanHead`,
    `SetTransformerBlock` stack, `Stage2BasicAllocator`, `(z_deck, V_deck)`, and JEPA predictor.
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

        # Shared Color-Syntax Head + Step-0 Color-Plan Head + Fixed Stage 2 Basic Allocator
        eff_syntax_dim = min(config.syntax_dim, card_input_dim)
        self.color_syntax = CardColorSyntaxHead(eff_syntax_dim)
        self.color_plan_head = ColorPlanHead(config, self.color_syntax)
        self.stage2_allocator = Stage2BasicAllocator(self.color_syntax)

        # Shared Set Transformer trunk (used by Stage 1 AR/MDLM and Complete-Deck V_deck)
        self.card_in_norm = nn.LayerNorm(card_input_dim)
        self.card_in_proj = layer_init(nn.Linear(card_input_dim, w))
        self.in_deck_emb = nn.Embedding(IN_DECK_BUCKETS, w)
        self.rem_emb = nn.Embedding(REM_BUCKETS, w)
        self.deck_size_emb = nn.Embedding(MAX_DECK_SIZE_TOKEN + 1, w)
        self.stage_emb = nn.Embedding(4, w)  # 0=AR-S1, 1=unused/legacy, 2=V_deck, 3=MDLM-S1
        self.is_basic_slot_emb = nn.Embedding(2, w)
        self.deck_cls = nn.Parameter(torch.zeros(1, 1, w))
        nn.init.normal_(self.deck_cls, std=0.02)

        self.blocks = nn.ModuleList(
            SetTransformerBlock(config) for _ in range(config.set_depth)
        )
        self.trunk_norm = _make_norm(config.backbone, w)

        # Stage 1 Autoregressive heads
        self.card_logit = layer_init(nn.Linear(w, 1), gain=0.1)
        self.stop_gate = nn.Sequential(
            layer_init(nn.Linear(2 * w, w)),
            nn.SiLU(),
            layer_init(nn.Linear(w, 1), gain=0.1),
        )

        # Stage 1 MDLM heads (order-invariant masked-set denoiser over pool copy slots)
        self.mdlm_state_emb = nn.Embedding(3, w)  # {SIDEBOARD=0, IN_DECK=1, MASK=2}
        self.mdlm_copy_rank_emb = nn.Embedding(MAX_COPY_RANK, w)
        self.mdlm_time_mlp = nn.Sequential(
            layer_init(nn.Linear(2, w)),
            nn.SiLU(),
            layer_init(nn.Linear(w, w)),
        )
        self.mdlm_slot_logit = nn.Sequential(
            layer_init(nn.Linear(2 * w, w)),
            nn.SiLU(),
            layer_init(nn.Linear(w, 1), gain=1.0),
        )
        self.nb_count_head = nn.Sequential(
            layer_init(nn.Linear(3 * w, w)),
            nn.SiLU(),
            layer_init(nn.Linear(w, config.num_nb_count_classes), gain=1.0),
        )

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

        # Arm 3: matchup-conditioned Deck-to-Board JEPA predictor (`T4, T6, T8`).
        self.jepa_turn_emb = nn.Embedding(NUM_JEPA_TURNS, w)
        self.jepa_predictor = nn.Sequential(
            layer_init(nn.Linear(4 * w, 2 * w)),
            nn.LayerNorm(2 * w),
            nn.SiLU(),
            layer_init(nn.Linear(2 * w, config.jepa_target_dim), gain=0.1),
        )

    def _run_trunk(
        self,
        cls_tok: Tensor,  # [B, 1, W]
        card_tok: Tensor,  # [B, S, W]
        cand_valid: Tensor,  # bool [B, S]
    ) -> tuple[Tensor, Tensor]:
        b = cls_tok.shape[0]
        tokens = torch.cat((cls_tok, card_tok), dim=1)
        valid = torch.cat(
            (torch.ones((b, 1), device=cls_tok.device, dtype=torch.bool), cand_valid),
            dim=1,
        )
        for block in self.blocks:
            tokens = block(tokens, valid)
        tokens = self.trunk_norm(tokens)
        return tokens[:, 0], tokens[:, 1:]

    def forward_color_plan(
        self,
        basic_vecs: Tensor,  # [B, 5, D]
        nb_vecs: Tensor,  # [B, M_nb, D]
        nb_valid: Tensor,  # bool [B, M_nb]
        pool_caps: Tensor,  # int64 [B, M_nb]
    ) -> Tensor:
        """Predict 26-way color-plan logits `[B, 26]` from the pool."""
        return self.color_plan_head.forward_plan(basic_vecs, nb_vecs, nb_valid, pool_caps)

    def forward_stage1(
        self,
        basic_vecs: Tensor,  # [B, 5, D]
        nb_vecs: Tensor,  # [B, M_nb, D]
        nb_valid: Tensor,  # bool [B, M_nb]
        in_deck_nb: Tensor,  # int64 [B, M_nb]
        rem_nb: Tensor,  # int64 [B, M_nb]
        nb_sizes: Tensor,  # int64 [B]
        card_mask: Tensor,  # bool [B, M_nb]
        plan_mask: Tensor,  # float32 [B, 5]
    ) -> tuple[Tensor, Tensor]:
        """Autoregressive Stage 1 -> `(masked_card_logits [B, M_nb], stop_logit [B])`."""
        b = nb_vecs.shape[0]
        z_plan, card_plan_emb, card_plan_bias = self.color_plan_head.condition_cards(
            basic_vecs, nb_vecs, plan_mask
        )
        zeros_basic = torch.zeros_like(in_deck_nb)
        c_tok = (
            self.card_in_proj(self.card_in_norm(nb_vecs))
            + self.in_deck_emb(in_deck_nb.clamp(0, IN_DECK_BUCKETS - 1))
            + self.rem_emb(rem_nb.clamp(0, REM_BUCKETS - 1))
            + self.is_basic_slot_emb(zeros_basic)
            + card_plan_emb
        )
        stage_t = torch.zeros((b,), device=nb_vecs.device, dtype=torch.int64)
        cls_tok = (
            self.deck_cls.expand(b, 1, -1)
            + self.deck_size_emb(nb_sizes.clamp(0, MAX_DECK_SIZE_TOKEN)).unsqueeze(1)
            + self.stage_emb(stage_t).unsqueeze(1)
            + z_plan.unsqueeze(1)
        )
        deck_h, card_h = self._run_trunk(cls_tok, c_tok, nb_valid)
        raw_card_logits = self.card_logit(card_h).squeeze(-1).float() + card_plan_bias
        masked_card_logits = raw_card_logits.float().masked_fill(~card_mask, -1e9)

        in_w = (in_deck_nb > 0).float() * nb_valid.float()
        in_mean = (card_h.float() * in_w.unsqueeze(-1)).sum(dim=1) / (
            in_w.sum(dim=1, keepdim=True).clamp(min=1.0)
        )
        stop_in = torch.cat((deck_h.float(), in_mean), dim=1)
        with torch.autocast(stop_in.device.type, enabled=False):
            stop_logit = self.stop_gate(stop_in).squeeze(-1)
        return masked_card_logits, stop_logit

    def forward_mdlm_nb_count(
        self,
        basic_vecs: Tensor,  # [B, 5, D]
        nb_vecs: Tensor,  # [B, M_nb, D]
        nb_valid: Tensor,  # bool [B, M_nb]
        pool_caps: Tensor,  # int64 [B, M_nb]
        plan_mask: Tensor,  # float32 [B, 5]
    ) -> Tensor:
        """Predict target nonbasic count logits `[B, num_nb_count_classes]` for MDLM."""
        b = nb_vecs.shape[0]
        z_plan, card_plan_emb, _ = self.color_plan_head.condition_cards(
            basic_vecs, nb_vecs, plan_mask
        )
        c_tok = (
            self.card_in_proj(self.card_in_norm(nb_vecs))
            + self.rem_emb(pool_caps.clamp(0, REM_BUCKETS - 1))
            + card_plan_emb
        )
        stage_t = torch.full((b,), 3, device=nb_vecs.device, dtype=torch.int64)
        cls_tok = (
            self.deck_cls.expand(b, 1, -1)
            + self.stage_emb(stage_t).unsqueeze(1)
            + z_plan.unsqueeze(1)
        )
        deck_h, card_h = self._run_trunk(cls_tok, c_tok, nb_valid)
        w_valid = nb_valid.float()
        pool_mean = (card_h.float() * w_valid.unsqueeze(-1)).sum(dim=1) / w_valid.sum(
            dim=1, keepdim=True
        ).clamp(min=1.0)
        pool_sum = (card_h.float() * (w_valid * pool_caps.float()).unsqueeze(-1)).sum(
            dim=1
        ) / 40.0
        feat = torch.cat((deck_h.float(), pool_mean, pool_sum), dim=-1)
        with torch.autocast(feat.device.type, enabled=False):
            return self.nb_count_head(feat)

    def forward_mdlm_denoise(
        self,
        basic_vecs: Tensor,  # [B, 5, D]
        slot_vecs: Tensor,  # [B, L, D]
        slot_valid: Tensor,  # bool [B, L]
        slot_states: Tensor,  # int64 [B, L] in {0=SIDEBOARD, 1=IN_DECK, 2=MASK}
        slot_copy_ranks: Tensor,  # int64 [B, L]
        target_nb_sizes: Tensor,  # int64 [B]
        mask_rates: Tensor,  # float32 [B] in [0, 1]
        plan_mask: Tensor,  # float32 [B, 5]
    ) -> Tensor:
        """Order-invariant MDLM denoiser -> per-slot FP32 inclusion logits `[B, L]`."""
        b, l_len, _ = slot_vecs.shape
        z_plan, card_plan_emb, card_plan_bias = self.color_plan_head.condition_cards(
            basic_vecs, slot_vecs, plan_mask
        )
        t_feat = torch.stack((mask_rates.float(), 1.0 - mask_rates.float()), dim=-1).to(
            slot_vecs.dtype
        )
        t_emb = self.mdlm_time_mlp(t_feat)

        c_tok = (
            self.card_in_proj(self.card_in_norm(slot_vecs))
            + self.mdlm_state_emb(slot_states.clamp(0, 2))
            + self.mdlm_copy_rank_emb(slot_copy_ranks.clamp(0, MAX_COPY_RANK - 1))
            + card_plan_emb
        )
        stage_t = torch.full((b,), 3, device=slot_vecs.device, dtype=torch.int64)
        cls_tok = (
            self.deck_cls.expand(b, 1, -1)
            + self.deck_size_emb(target_nb_sizes.clamp(0, MAX_DECK_SIZE_TOKEN)).unsqueeze(1)
            + self.stage_emb(stage_t).unsqueeze(1)
            + z_plan.unsqueeze(1)
            + t_emb.unsqueeze(1)
        )
        deck_h, slot_h = self._run_trunk(cls_tok, c_tok, slot_valid)
        feat = torch.cat(
            (slot_h.float(), deck_h.float().unsqueeze(1).expand(b, l_len, -1)), dim=-1
        )
        with torch.autocast(feat.device.type, enabled=False):
            return self.mdlm_slot_logit(feat).squeeze(-1) + card_plan_bias

    def forward_stage2_basics(
        self,
        basic_vecs: Tensor,  # [B, 5, D]
        nb_vecs: Tensor,  # [B, M_nb, D]
        nb_valid: Tensor,  # bool [B, M_nb]
        in_deck_nb: Tensor,  # int64 [B, M_nb]
        rem_nb: Tensor | None = None,  # unused (kept for signature clarity)
        nb_sizes: Tensor | None = None,  # unused
    ) -> Tensor:
        """Shared Fixed Stage 2 -> WUBRG basic-land logits `[B, 5]` strictly from selected nonbasics."""
        del rem_nb, nb_sizes
        return self.stage2_allocator(basic_vecs, nb_vecs, nb_valid, in_deck_nb)

    def encode_complete_deck(
        self,
        basic_vecs: Tensor,  # [B, 5, D]
        basic_counts: Tensor,  # int64 [B, 5]
        nb_vecs: Tensor,  # [B, M_nb, D]
        nb_valid: Tensor,  # bool [B, M_nb]
        in_deck_nb: Tensor,  # int64 [B, M_nb]
        rem_nb: Tensor,  # int64 [B, M_nb]
    ) -> tuple[Tensor, Tensor]:
        """Encode complete 40-card deck -> `(z_deck [B, W], v_deck [B])`."""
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
        c_tok = (
            self.card_in_proj(self.card_in_norm(all_vecs))
            + self.in_deck_emb(all_in.clamp(0, IN_DECK_BUCKETS - 1))
            + self.rem_emb(all_rem.clamp(0, REM_BUCKETS - 1))
            + self.is_basic_slot_emb(is_basic.clamp(0, 1))
        )
        stage_t = torch.full((b,), 2, device=dev, dtype=torch.int64)
        cls_tok = (
            self.deck_cls.expand(b, 1, -1)
            + self.deck_size_emb(deck_sizes.clamp(0, MAX_DECK_SIZE_TOKEN)).unsqueeze(1)
            + self.stage_emb(stage_t).unsqueeze(1)
        )
        deck_h, card_h = self._run_trunk(cls_tok, c_tok, all_valid)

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
# Copy-slot packing helpers for order-invariant MDLM


@dataclass(frozen=True)
class PackedMdlmSlots:
    """Expanded per-copy slot representation `[B, L]` for MDLM denoising."""

    slot_unique_idx: np.ndarray  # int64 [B, L] into unique_def_ids
    slot_nb_idx: np.ndarray  # int64 [B, L] into pool's distinct nonbasic index 0..M_nb-1
    slot_copy_rank: np.ndarray  # int64 [B, L] copy index 0..cap-1
    slot_valid: np.ndarray  # bool [B, L]
    slot_in_deck: np.ndarray  # int64 [B, L] in {0, 1} (zeros when no target spec)


def pack_mdlm_slots(
    infos: Sequence[PoolBuildInfo],
    cand_unique_idx: np.ndarray,  # [B, M_nb]
    specs: Sequence[DeckSpec] | None = None,
) -> PackedMdlmSlots:
    b_size = len(infos)
    max_slots = max(1, max(info.total_nonbasics for info in infos))
    slot_unique_idx = np.zeros((b_size, max_slots), dtype=np.int64)
    slot_nb_idx = np.zeros((b_size, max_slots), dtype=np.int64)
    slot_copy_rank = np.zeros((b_size, max_slots), dtype=np.int64)
    slot_valid = np.zeros((b_size, max_slots), dtype=bool)
    slot_in_deck = np.zeros((b_size, max_slots), dtype=np.int64)

    for b, info in enumerate(infos):
        nb_cnts = specs[b].nonbasic_counts if specs is not None else None
        cursor = 0
        for m, cap in enumerate(info.nonbasic_caps):
            u_idx = int(cand_unique_idx[b, m])
            in_c = int(nb_cnts[m]) if nb_cnts is not None else 0
            for r in range(cap):
                slot_unique_idx[b, cursor] = u_idx
                slot_nb_idx[b, cursor] = m
                slot_copy_rank[b, cursor] = min(r, MAX_COPY_RANK - 1)
                slot_valid[b, cursor] = True
                slot_in_deck[b, cursor] = 1 if r < in_c else 0
                cursor += 1
    return PackedMdlmSlots(
        slot_unique_idx=slot_unique_idx,
        slot_nb_idx=slot_nb_idx,
        slot_copy_rank=slot_copy_rank,
        slot_valid=slot_valid,
        slot_in_deck=slot_in_deck,
    )


def slots_to_nonbasic_counts(
    slot_in_deck: np.ndarray,  # [B, L] in {0, 1}
    slots: PackedMdlmSlots,
    max_nb: int,
) -> np.ndarray:
    b_size = slot_in_deck.shape[0]
    out = np.zeros((b_size, max_nb), dtype=np.int32)
    for b in range(b_size):
        valid_pos = np.flatnonzero(slots.slot_valid[b])
        for pos in valid_pos.tolist():
            if int(slot_in_deck[b, pos]) == 1:
                out[b, int(slots.slot_nb_idx[b, pos])] += 1
    return out


# ---------------------------------------------------------------------------
# Batched rollouts (Autoregressive AND MDLM, both sharing fixed Stage 2 basics)


def _select_plan_masks(
    model: TwoStageCardSetModel,
    basic_vecs: Tensor,
    nb_vecs: Tensor,
    nb_valid: Tensor,
    pool_caps: Tensor,
    *,
    greedy: bool,
    temperature: float,
    generator: torch.Generator | None,
) -> tuple[Tensor, np.ndarray]:
    plan_logits = model.forward_color_plan(basic_vecs, nb_vecs, nb_valid, pool_caps)
    temp = max(temperature, 1e-4)
    scaled = plan_logits if temp == 1.0 else (plan_logits / temp)
    if greedy:
        plan_ids = scaled.argmax(dim=-1)
    else:
        probs = F.softmax(scaled, dim=-1)
        plan_ids = torch.multinomial(probs, num_samples=1, generator=generator).squeeze(-1)
    plan_mask = model.color_plan_head.plan_masks[plan_ids]
    return plan_mask, to_numpy(plan_ids)


def _run_stage2_basic_rollout(
    model: TwoStageCardSetModel,
    basic_vecs: Tensor,
    nb_vecs: Tensor,
    nb_valid: Tensor,
    build_batch: TwoStageLimitedBuildBatch,
    *,
    greedy: bool,
    temperature: float,
    generator: torch.Generator | None,
) -> np.ndarray:
    dev = basic_vecs.device
    b_size = build_batch.batch_size
    in_nb_t = from_numpy(build_batch.in_deck_nb.astype(np.int64), dev)
    basic_logits = model.forward_stage2_basics(basic_vecs, nb_vecs, nb_valid, in_nb_t)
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
    return basic_counts


def _mdlm_parallel_unmask(
    model: TwoStageCardSetModel,
    basic_vecs: Tensor,  # [B, 5, D]
    slot_vecs: Tensor,  # [B, L, D]
    slot_valid_t: Tensor,  # bool [B, L]
    slot_copy_ranks_t: Tensor,  # int64 [B, L]
    init_states: np.ndarray,  # int64 [B, L] in {0, 1, 2}
    slot_valid_np: np.ndarray,  # bool [B, L]
    target_nb_np: np.ndarray,  # int64 [B]
    plan_mask: Tensor,  # float32 [B, 5]
    *,
    steps: int,
    greedy: bool,
    temperature: float,
    generator: torch.Generator | None,
) -> tuple[np.ndarray, np.ndarray]:
    """Iteratively unmask `init_states` to exact `target_nb_np` IN_DECK slots.

    Returns `(final_in_deck [B, L] in {0, 1}, last_probs [B, L] float32)`.
    """
    dev = basic_vecs.device
    b_size, l_len = init_states.shape
    states = init_states.copy()
    target_t = from_numpy(target_nb_np.astype(np.int64), dev)
    last_probs = np.full((b_size, l_len), 0.5, dtype=np.float32)
    n_steps = max(1, int(steps))
    temp = max(temperature, 1e-4)

    for step in range(n_steps):
        masked_now = (states == MDLM_STATE_MASK) & slot_valid_np
        if not bool(np.any(masked_now)):
            break
        valid_counts = np.maximum(slot_valid_np.sum(axis=1), 1)
        mask_rates_np = (masked_now.sum(axis=1) / valid_counts).astype(np.float32)
        logits = model.forward_mdlm_denoise(
            basic_vecs,
            slot_vecs,
            slot_valid_t,
            from_numpy(states, dev),
            slot_copy_ranks_t,
            target_t,
            from_numpy(mask_rates_np, dev),
            plan_mask,
        )
        probs_t = torch.sigmoid(logits)
        probs_np = to_numpy(probs_t)
        if not greedy:
            # Logistic noise for stochastic parallel unmasking.
            u = torch.rand(logits.shape, device=dev, generator=generator).clamp(
                1e-5, 1.0 - 1e-5
            )
            noise = torch.log(u) - torch.log(1.0 - u)
            score_np = to_numpy(logits + temp * noise)
        else:
            score_np = to_numpy(logits)

        last_probs = np.where(masked_now, probs_np, last_probs)
        remaining_rounds = n_steps - step

        for b in range(b_size):
            m_pos = np.flatnonzero(masked_now[b])
            if len(m_pos) == 0:
                continue
            cur_in = int(np.sum((states[b] == MDLM_STATE_IN_DECK) & slot_valid_np[b]))
            cur_out = int(np.sum((states[b] == MDLM_STATE_SIDEBOARD) & slot_valid_np[b]))
            total_v = int(np.sum(slot_valid_np[b]))
            need_in = max(0, min(int(target_nb_np[b]) - cur_in, len(m_pos)))
            need_out = max(0, min((total_v - int(target_nb_np[b])) - cur_out, len(m_pos) - need_in))

            order_desc = m_pos[np.argsort(-score_np[b, m_pos], kind="stable")]
            if remaining_rounds <= 1:
                states[b, order_desc[:need_in]] = MDLM_STATE_IN_DECK
                states[b, order_desc[need_in:]] = MDLM_STATE_SIDEBOARD
            else:
                k_commit = max(1, int(round(len(m_pos) / float(remaining_rounds))))
                # Confidence of each masked slot: |score| (distance from 0 logit).
                conf_order = m_pos[
                    np.argsort(-np.abs(score_np[b, m_pos]), kind="stable")
                ]
                committed_in = 0
                committed_out = 0
                for pos in conf_order[:k_commit].tolist():
                    if score_np[b, pos] >= 0.0 and committed_in < need_in:
                        states[b, pos] = MDLM_STATE_IN_DECK
                        committed_in += 1
                    elif score_np[b, pos] < 0.0 and committed_out < need_out:
                        states[b, pos] = MDLM_STATE_SIDEBOARD
                        committed_out += 1
                    elif committed_in < need_in:
                        states[b, pos] = MDLM_STATE_IN_DECK
                        committed_in += 1
                    elif committed_out < need_out:
                        states[b, pos] = MDLM_STATE_SIDEBOARD
                        committed_out += 1

    final_in = (states == MDLM_STATE_IN_DECK).astype(np.int64) * slot_valid_np.astype(
        np.int64
    )
    return final_in, last_probs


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
    """Build exact 40-card Limited decks via Color-Plan + (AR or MDLM) Stage 1 + Fixed Stage 2 basics."""
    dev = unique_card_vecs.device
    b_size = build_batch.batch_size
    cand_unique_idx = from_numpy(build_batch.cand_unique_idx, dev)
    nb_valid = from_numpy(build_batch.cand_valid, dev)
    pool_caps = from_numpy(build_batch.cand_caps.astype(np.int64), dev)
    nb_vecs = unique_card_vecs[cand_unique_idx]
    basic_vecs = unique_card_vecs[:5].unsqueeze(0).expand(b_size, 5, -1)

    # Step 0: Commit to a learned WUBRG color plan.
    plan_mask, _ = _select_plan_masks(
        model,
        basic_vecs,
        nb_vecs,
        nb_valid,
        pool_caps,
        greedy=greedy,
        temperature=temperature,
        generator=generator,
    )

    if model.config.decoder_mode == "mdlm":
        # Step 1 (MDLM): Predict target nonbasic count, then run parallel iterative unmasking.
        nb_count_logits = model.forward_mdlm_nb_count(
            basic_vecs, nb_vecs, nb_valid, pool_caps, plan_mask
        )
        temp = max(temperature, 1e-4)
        scaled_c = nb_count_logits if temp == 1.0 else (nb_count_logits / temp)
        if greedy:
            probs_c = F.softmax(scaled_c, dim=-1)
            offsets_c = torch.arange(
                probs_c.shape[-1], device=dev, dtype=probs_c.dtype
            )
            cls_idx = to_numpy((probs_c * offsets_c[None, :]).sum(dim=-1).round().long())
        else:
            cls_idx = to_numpy(
                torch.multinomial(
                    F.softmax(scaled_c, dim=-1), num_samples=1, generator=generator
                ).squeeze(-1)
            )
        target_nb = np.array(
            [
                int(
                    np.clip(
                        model.config.min_nonbasics + int(cls_idx[b]),
                        min(
                            model.config.min_nonbasics,
                            build_batch.pool_infos[b].total_nonbasics,
                        ),
                        min(
                            model.config.max_nonbasics,
                            build_batch.pool_infos[b].total_nonbasics,
                        ),
                    )
                )
                for b in range(b_size)
            ],
            dtype=np.int64,
        )
        slots = pack_mdlm_slots(build_batch.pool_infos, build_batch.cand_unique_idx)
        slot_vecs = unique_card_vecs[from_numpy(slots.slot_unique_idx, dev)]
        slot_valid_t = from_numpy(slots.slot_valid, dev)
        slot_ranks_t = from_numpy(slots.slot_copy_rank, dev)
        init_states = np.where(slots.slot_valid, MDLM_STATE_MASK, MDLM_STATE_SIDEBOARD).astype(
            np.int64
        )
        final_in, _ = _mdlm_parallel_unmask(
            model,
            basic_vecs,
            slot_vecs,
            slot_valid_t,
            slot_ranks_t,
            init_states,
            slots.slot_valid,
            target_nb,
            plan_mask,
            steps=model.config.mdlm_steps,
            greedy=greedy,
            temperature=temperature,
            generator=generator,
        )
        in_deck_nb = slots_to_nonbasic_counts(
            final_in, slots, build_batch.max_candidates
        )
        build_batch.set_stage1_nonbasics(in_deck_nb)
    else:
        # Step 1 (Autoregressive): Sequential nonbasic selection conditioned on plan_mask.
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
                basic_vecs,
                nb_vecs,
                nb_valid,
                in_nb_t,
                rem_nb_t,
                size_t,
                mask_t,
                plan_mask,
            )
            temp = max(temperature, 1e-4)
            scaled_cards = card_logits if temp == 1.0 else (card_logits / temp)
            scaled_cards = scaled_cards.float().masked_fill(~mask_t, -1e9)
            scaled_stop = stop_logit if temp == 1.0 else (stop_logit / temp)

            if greedy:
                choose_stop_np = to_numpy(scaled_stop >= 0.0)
                chosen_card_np = to_numpy(scaled_cards.argmax(dim=-1))
            else:
                p_stop = torch.sigmoid(scaled_stop)
                u = torch.rand(p_stop.shape, device=dev, generator=generator)
                choose_stop_np = to_numpy(u < p_stop)
                has_card = mask_t.any(dim=-1)
                safe_logits = torch.where(
                    has_card[:, None], scaled_cards, torch.zeros_like(scaled_cards)
                )
                probs = F.softmax(safe_logits, dim=-1)
                chosen_card_np = to_numpy(
                    torch.multinomial(probs, num_samples=1, generator=generator).squeeze(
                        -1
                    )
                )

            stop_flags = must_stop_np | (can_stop_np & choose_stop_np)
            build_batch.step_stage1(stop_flags, chosen_card_np)

    # Step 2 (Shared Fixed Stage 2): Allocate exact K_basics = 40 - nb_sizes strictly from selected nonbasics.
    basic_counts = _run_stage2_basic_rollout(
        model,
        basic_vecs,
        nb_vecs,
        nb_valid,
        build_batch,
        greedy=greedy,
        temperature=temperature,
        generator=generator,
    )
    build_batch.apply_stage2_basics(basic_counts)
    specs = build_batch.to_specs()
    decks = build_batch.to_decks(verify=verify)
    return specs, decks


@torch.no_grad()
def reallocate_basics_with_model(
    model: TwoStageCardSetModel,
    card_encoder: CardRulesEncoder,
    pairs: Sequence[tuple[PoolBuildInfo, DeckSpec]],
) -> list[DeckSpec]:
    """Re-run `model.stage2_allocator` on each spec's nonbasics (purely CatalogTokens)."""
    if not pairs:
        return []
    was_m = model.training
    was_e = card_encoder.training
    model.eval()
    card_encoder.eval()
    try:
        packed = pack_deck_specs(pairs)
        dev = card_encoder.device
        u_vecs = card_encoder.encode_definitions(packed.unique_def_ids, perm_id=0)
        b_size = len(pairs)
        basic_vecs = u_vecs[:5].unsqueeze(0).expand(b_size, 5, -1)
        nb_vecs = u_vecs[from_numpy(packed.cand_unique_idx, dev)]
        basic_logits = model.forward_stage2_basics(
            basic_vecs,
            nb_vecs,
            from_numpy(packed.nb_valid, dev),
            from_numpy(packed.in_deck_nb, dev),
        )
        probs = to_numpy(F.softmax(basic_logits, dim=-1))
        out: list[DeckSpec] = []
        for b, (_, spec) in enumerate(pairs):
            k_bas = model.config.target_deck_size - spec.num_nonbasics
            cnts = allocate_basics_largest_remainder(probs[b], k_bas)
            out.append(
                DeckSpec(
                    nonbasic_counts=spec.nonbasic_counts,
                    basic_counts=(
                        int(cnts[0]),
                        int(cnts[1]),
                        int(cnts[2]),
                        int(cnts[3]),
                        int(cnts[4]),
                    ),
                )
            )
        return out
    finally:
        if was_m:
            model.train()
        if was_e:
            card_encoder.train()


# ---------------------------------------------------------------------------
# Batched encoding of arbitrary `(PoolBuildInfo, DeckSpec)` collections


@dataclass(frozen=True)
class PackedDeckBatch:
    """Dense tensor pack of `(PoolBuildInfo, DeckSpec)` pairs for Stage 1/2, `V_deck`, & JEPA."""

    unique_def_ids: tuple[int, ...]  # 5 basics at 0..4, then pool nonbasics
    cand_unique_idx: np.ndarray  # int64 [B, M_nb]
    nb_valid: np.ndarray  # bool [B, M_nb]
    pool_caps: np.ndarray  # int64 [B, M_nb]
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
    pool_caps = np.zeros((b_size, max_nb), dtype=np.int64)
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
            pool_caps[b, m] = cap
            in_deck_nb[b, m] = cnt
            rem_nb[b, m] = max(0, cap - cnt)
        basic_counts[b] = np.asarray(spec.basic_counts, dtype=np.int64)

    return PackedDeckBatch(
        unique_def_ids=tuple(unique_map.keys()),
        cand_unique_idx=cand_unique_idx,
        nb_valid=nb_valid,
        pool_caps=pool_caps,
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
# Losses: Color-Plan + (AR or MDLM) Stage 1 + Fixed Stage 2 Basics, V_deck, JEPA


def _shared_plan_and_stage2_losses(
    model: TwoStageCardSetModel,
    unique_card_vecs: Tensor,
    packed: PackedDeckBatch,
    pairs: Sequence[tuple[PoolBuildInfo, DeckSpec]],
    w_arr: np.ndarray,
) -> tuple[Tensor, Tensor, Tensor, Tensor, Tensor, float]:
    """Compute `(plan_ce, stage2_ce, plan_mask [B,5], basic_vecs, nb_vecs, plan_acc)`."""
    dev = unique_card_vecs.device
    b_size = len(pairs)
    cand_idx_base = from_numpy(packed.cand_unique_idx, dev)
    nb_valid_base = from_numpy(packed.nb_valid, dev)
    pool_caps_base = from_numpy(packed.pool_caps, dev)
    basic_vecs = unique_card_vecs[:5].unsqueeze(0).expand(b_size, 5, -1)
    nb_vecs = unique_card_vecs[cand_idx_base]
    w_deck_t = from_numpy(w_arr, dev)

    # Step 0: Color-Plan CE
    target_plans = np.asarray(
        [infer_deck_color_plan(info, spec) for info, spec in pairs], dtype=np.int64
    )
    target_plans_t = from_numpy(target_plans, dev)
    plan_logits = model.forward_color_plan(
        basic_vecs, nb_vecs, nb_valid_base, pool_caps_base
    )
    per_deck_plan_ce = F.cross_entropy(plan_logits, target_plans_t, reduction="none")
    plan_ce = (per_deck_plan_ce * w_deck_t).sum() / w_deck_t.sum().clamp(min=1e-6)
    plan_acc = float((plan_logits.argmax(dim=-1) == target_plans_t).float().mean().item())
    plan_mask = model.color_plan_head.plan_masks[target_plans_t]

    # Step 2: Shared Fixed Stage 2 basic-land CE (strictly masked to selected nonbasics)
    basic_logits = model.forward_stage2_basics(
        basic_vecs, nb_vecs, nb_valid_base, from_numpy(packed.in_deck_nb, dev)
    )
    bas_np = packed.basic_counts.astype(np.float32)
    bas_sum = np.maximum(bas_np.sum(axis=1, keepdims=True), 1.0)
    bas_tgt = from_numpy(bas_np / bas_sum, dev)
    bas_log_p = F.log_softmax(basic_logits, dim=-1)
    per_deck_bas_ce = -(bas_tgt * bas_log_p.clamp(min=-30.0)).sum(dim=-1)
    stage2_ce = (per_deck_bas_ce * w_deck_t).sum() / w_deck_t.sum().clamp(min=1e-6)

    return plan_ce, stage2_ce, plan_mask, basic_vecs, nb_vecs, plan_acc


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
    """Color-Plan + (Autoregressive OR MDLM) Stage 1 + Shared Fixed Stage 2 Basic CE."""
    del perm_id, inv_perm
    dev = unique_card_vecs.device
    cfg = model.config
    if not pairs:
        zero = unique_card_vecs.sum() * 0.0
        return zero, {
            "distill/plan_ce": 0.0,
            "distill/plan_acc": 0.0,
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

    plan_ce, stage2_ce, plan_mask, basic_vecs, nb_vecs, plan_acc = (
        _shared_plan_and_stage2_losses(model, unique_card_vecs, packed, pairs, w_arr)
    )

    if cfg.decoder_mode == "mdlm":
        # MDLM: target nonbasic-count CE + Rao-Blackwellized absorbing masked-set diffusion BCE.
        nb_valid_base = from_numpy(packed.nb_valid, dev)
        pool_caps_base = from_numpy(packed.pool_caps, dev)
        w_deck_t = from_numpy(w_arr, dev)

        nb_count_logits = model.forward_mdlm_nb_count(
            basic_vecs, nb_vecs, nb_valid_base, pool_caps_base, plan_mask
        )
        nb_targets = np.asarray(
            [
                int(
                    np.clip(
                        spec.num_nonbasics - cfg.min_nonbasics,
                        0,
                        cfg.num_nb_count_classes - 1,
                    )
                )
                for _, spec in pairs
            ],
            dtype=np.int64,
        )
        per_deck_cnt_ce = F.cross_entropy(
            nb_count_logits, from_numpy(nb_targets, dev), reduction="none"
        )
        nb_count_ce = (per_deck_cnt_ce * w_deck_t).sum() / w_deck_t.sum().clamp(min=1e-6)

        # Sample `prefixes_per_deck` independent continuous masking rates t ~ U(0.05, 1.0) per deck.
        infos = [info for info, _ in pairs]
        specs = [spec for _, spec in pairs]
        slots = pack_mdlm_slots(infos, packed.cand_unique_idx, specs=specs)
        l_len = slots.slot_valid.shape[1]
        total_m = b_size * prefixes_per_deck
        m_pool_idx = np.zeros(total_m, dtype=np.int64)
        m_states = np.zeros((total_m, l_len), dtype=np.int64)
        m_targets = np.zeros((total_m, l_len), dtype=np.float32)
        m_masked = np.zeros((total_m, l_len), dtype=bool)
        m_target_sizes = np.zeros(total_m, dtype=np.int64)
        m_rates = np.zeros(total_m, dtype=np.float32)
        m_row_w = np.zeros(total_m, dtype=np.float32)

        row = 0
        for b in range(b_size):
            valid_pos = np.flatnonzero(slots.slot_valid[b])
            n_val = len(valid_pos)
            n_nb = specs[b].num_nonbasics
            for k_rep in range(prefixes_per_deck):
                # Cover full-mask (t=1.0) on first sample and uniform partial masks on the rest.
                t_rate = (
                    1.0
                    if k_rep == 0
                    else float(rng.uniform(0.08, 1.0))
                )
                mask_draw = rng.random(n_val) < t_rate
                if not bool(np.any(mask_draw)) and n_val > 0:
                    mask_draw[int(rng.integers(0, n_val))] = True
                st = np.where(slots.slot_valid[b], slots.slot_in_deck[b], MDLM_STATE_SIDEBOARD)
                masked_pos = valid_pos[mask_draw]
                st[masked_pos] = MDLM_STATE_MASK
                m_pool_idx[row] = b
                m_states[row] = st
                m_targets[row] = slots.slot_in_deck[b].astype(np.float32)
                m_masked[row, masked_pos] = True
                m_target_sizes[row] = n_nb
                m_rates[row] = float(len(masked_pos) / max(n_val, 1))
                # MDLM absorbing-diffusion weighting 1 / max(t, 0.25)
                m_row_w[row] = float(w_arr[b] / max(m_rates[row], 0.25))
                row += 1

        pool_idx_t = from_numpy(m_pool_idx, dev)
        slot_u_t = from_numpy(slots.slot_unique_idx, dev)[pool_idx_t]
        slot_vecs_m = unique_card_vecs[slot_u_t]
        slot_valid_m = from_numpy(slots.slot_valid, dev)[pool_idx_t]
        slot_ranks_m = from_numpy(slots.slot_copy_rank, dev)[pool_idx_t]
        plan_mask_m = plan_mask[pool_idx_t]
        basic_vecs_m = unique_card_vecs[:5].unsqueeze(0).expand(total_m, 5, -1)

        logits_m = model.forward_mdlm_denoise(
            basic_vecs_m,
            slot_vecs_m,
            slot_valid_m,
            from_numpy(m_states, dev),
            slot_ranks_m,
            from_numpy(m_target_sizes, dev),
            from_numpy(m_rates, dev),
            plan_mask_m,
        )
        bce_all = F.binary_cross_entropy_with_logits(
            logits_m, from_numpy(m_targets, dev), reduction="none"
        )
        masked_f = from_numpy(m_masked, dev).float()
        per_row_bce = (bce_all * masked_f).sum(dim=-1) / masked_f.sum(dim=-1).clamp(
            min=1.0
        )
        row_w_t = from_numpy(m_row_w, dev)
        mdlm_bce = (per_row_bce * row_w_t).sum() / row_w_t.sum().clamp(min=1e-6)

        total = (
            mdlm_bce
            + cfg.nb_count_loss_weight * nb_count_ce
            + cfg.plan_loss_weight * plan_ce
            + cfg.basic_loss_weight * stage2_ce
        )
        return total, {
            "distill/plan_ce": float(plan_ce.detach().item()),
            "distill/plan_acc": plan_acc,
            "distill/stage1_ce": float(mdlm_bce.detach().item()),
            "distill/stop_bce": float(nb_count_ce.detach().item()),
            "distill/stage2_basic_ce": float(stage2_ce.detach().item()),
            "distill/total": float(total.detach().item()),
        }

    # Autoregressive Stage 1: `prefixes_per_deck` non-terminal + 1 terminal stop prefix per deck.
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

        for p_rep in range(prefixes_per_deck):
            rng.shuffle(expanded)
            # Sample one near-terminal prefix in [min_nonbasics, n_nb) when available
            # so `stop=0` and `stop=1` are balanced at the exact stopping boundary.
            if p_rep == 0 and n_nb > cfg.min_nonbasics:
                k = int(rng.integers(cfg.min_nonbasics, n_nb))
            else:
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

    pool_idx_t = from_numpy(s1_pool_idx, dev)
    cand_idx_base = from_numpy(packed.cand_unique_idx, dev)
    nb_valid_base = from_numpy(packed.nb_valid, dev)
    nb_vecs_s1 = unique_card_vecs[cand_idx_base[pool_idx_t]]
    nb_valid_s1 = nb_valid_base[pool_idx_t]
    basic_vecs_s1 = unique_card_vecs[:5].unsqueeze(0).expand(total_s1, 5, -1)
    plan_mask_s1 = plan_mask[pool_idx_t]
    mask_t = from_numpy(s1_card_mask, dev)

    card_logits, stop_logit = model.forward_stage1(
        basic_vecs_s1,
        nb_vecs_s1,
        nb_valid_s1,
        from_numpy(s1_in_nb, dev),
        from_numpy(s1_rem_nb, dev),
        from_numpy(s1_sizes, dev),
        mask_t,
        plan_mask_s1,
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

    total = (
        stage1_ce
        + cfg.stop_loss_weight * stop_bce
        + cfg.plan_loss_weight * plan_ce
        + cfg.basic_loss_weight * stage2_ce
    )
    return total, {
        "distill/plan_ce": float(plan_ce.detach().item()),
        "distill/plan_acc": plan_acc,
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
    pool_group_ids: np.ndarray,  # int64 [B]
    *,
    rank_margin_min: float = 0.15,
) -> tuple[Tensor, dict[str, float]]:
    """Combined MSE + within-pool pairwise Bradley-Terry ranking loss for `V_deck`."""
    cfg = model.config
    _, pred_v = encode_packed_decks(model, unique_card_vecs, packed)
    mse = F.mse_loss(pred_v, outcomes)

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
    z_decks: Tensor,  # [N_decks, W]
    viewer_deck_idx: Tensor,  # int64 [N_samples]
    opp_deck_idx: Tensor,  # int64 [N_samples]
    turn_buckets: Tensor,  # int64 [N_samples] in {0, 1, 2}
    target_boards: Tensor,  # float32 [N_samples, jepa_target_dim]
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
# Test-time refinement: AR local-swap search & MDLM multi-card re-masking


@torch.no_grad()
def mdlm_remask_proposals(
    model: TwoStageCardSetModel,
    unique_vecs: Tensor,
    unique_map: Mapping[int, int],
    info: PoolBuildInfo,
    current_spec: DeckSpec,
    *,
    num_proposals: int,
    rng: np.random.Generator,
    generator: torch.Generator,
    temperature: float = 0.85,
) -> list[DeckSpec]:
    """Generate `num_proposals` multi-card re-masked edits guided by MDLM uncertainty."""
    dev = unique_vecs.device
    cfg = model.config
    m_nb = len(info.nonbasic_def_ids)
    cand_idx = np.asarray([[unique_map[cid] for cid in info.nonbasic_def_ids]], dtype=np.int64)
    nb_valid = np.ones((1, m_nb), dtype=bool)
    pool_caps = np.asarray([info.nonbasic_caps], dtype=np.int64)
    basic_vecs_1 = unique_vecs[:5].unsqueeze(0)
    nb_vecs_1 = unique_vecs[from_numpy(cand_idx, dev)]

    plan_mask_1, _ = _select_plan_masks(
        model,
        basic_vecs_1,
        nb_vecs_1,
        from_numpy(nb_valid, dev),
        from_numpy(pool_caps, dev),
        greedy=True,
        temperature=1.0,
        generator=generator,
    )
    slots = pack_mdlm_slots([info], cand_idx, specs=[current_spec])
    l_len = slots.slot_valid.shape[1]
    valid_pos = np.flatnonzero(slots.slot_valid[0])
    n_val = len(valid_pos)
    if n_val <= 2:
        return [current_spec] * num_proposals

    # Evaluate slot confidence at low noise (t=0.15) to find the most borderline cards.
    slot_vecs_1 = unique_vecs[from_numpy(slots.slot_unique_idx, dev)]
    slot_valid_1 = from_numpy(slots.slot_valid, dev)
    slot_ranks_1 = from_numpy(slots.slot_copy_rank, dev)
    cur_states_1 = np.where(
        slots.slot_valid[0], slots.slot_in_deck[0], MDLM_STATE_SIDEBOARD
    ).astype(np.int64)[None, :]
    logits_1 = model.forward_mdlm_denoise(
        basic_vecs_1,
        slot_vecs_1,
        slot_valid_1,
        from_numpy(cur_states_1, dev),
        slot_ranks_1,
        from_numpy(np.asarray([current_spec.num_nonbasics], dtype=np.int64), dev),
        from_numpy(np.asarray([0.15], dtype=np.float32), dev),
        plan_mask_1,
    )
    probs_1 = to_numpy(torch.sigmoid(logits_1))[0]
    # Borderline score: highest near p = 0.5, plus slight boost to cards disagreeing with current state.
    disagree = np.abs(probs_1 - slots.slot_in_deck[0].astype(np.float32))
    borderline = (1.0 - 2.0 * np.abs(probs_1 - 0.5)) + 0.5 * disagree
    weights = np.maximum(borderline[valid_pos], 0.05)
    weights = weights / weights.sum()

    # Build batched re-masked initial states for all `num_proposals` in one parallel call!
    init_states = np.repeat(cur_states_1, num_proposals, axis=0)
    target_nb = np.full(num_proposals, current_spec.num_nonbasics, dtype=np.int64)
    eff_max = min(cfg.max_nonbasics, info.total_nonbasics, cfg.target_deck_size - 1)
    eff_min = min(cfg.min_nonbasics, eff_max)

    for p in range(num_proposals):
        k_remask = int(rng.choice([4, 6, 8, 10]))
        k_remask = min(k_remask, n_val)
        if p % 3 == 0:
            # Uniform random multi-card re-masking for broader package exploration.
            chosen = rng.choice(valid_pos, size=k_remask, replace=False)
        else:
            # Confidence-guided re-masking targeting borderline IN_DECK & SIDEBOARD slots.
            chosen = rng.choice(valid_pos, size=k_remask, replace=False, p=weights)
        init_states[p, chosen] = MDLM_STATE_MASK
        # Explore +-1 land-count tweaks on a third of proposals.
        if p % 3 == 1:
            delta = int(rng.choice([-1, 0, 1]))
            target_nb[p] = int(np.clip(current_spec.num_nonbasics + delta, eff_min, eff_max))

    slot_vecs_b = slot_vecs_1.expand(num_proposals, l_len, -1)
    slot_valid_b = slot_valid_1.expand(num_proposals, l_len)
    slot_ranks_b = slot_ranks_1.expand(num_proposals, l_len)
    basic_vecs_b = basic_vecs_1.expand(num_proposals, 5, -1)
    plan_mask_b = plan_mask_1.expand(num_proposals, 5)
    slot_valid_np_b = np.repeat(slots.slot_valid, num_proposals, axis=0)

    final_in, _ = _mdlm_parallel_unmask(
        model,
        basic_vecs_b,
        slot_vecs_b,
        slot_valid_b,
        slot_ranks_b,
        init_states,
        slot_valid_np_b,
        target_nb,
        plan_mask_b,
        steps=2,
        greedy=False,
        temperature=temperature,
        generator=generator,
    )
    in_nb_mat = np.zeros((num_proposals, m_nb), dtype=np.int64)
    for p in range(num_proposals):
        for pos in valid_pos.tolist():
            if int(final_in[p, pos]) == 1:
                in_nb_mat[p, int(slots.slot_nb_idx[0, pos])] += 1

    # Allocate basics via the shared fixed Stage 2 basic allocator!
    nb_vecs_b = nb_vecs_1.expand(num_proposals, m_nb, -1)
    nb_valid_b = from_numpy(np.repeat(nb_valid, num_proposals, axis=0), dev)
    basic_logits = model.forward_stage2_basics(
        basic_vecs_b, nb_vecs_b, nb_valid_b, from_numpy(in_nb_mat, dev)
    )
    basic_probs = to_numpy(F.softmax(basic_logits, dim=-1))

    proposals: list[DeckSpec] = []
    for p in range(num_proposals):
        nb_t = tuple(int(x) for x in in_nb_mat[p].tolist())
        k_bas = cfg.target_deck_size - sum(nb_t)
        bc = allocate_basics_largest_remainder(basic_probs[p], k_bas)
        proposals.append(
            DeckSpec(
                nonbasic_counts=nb_t,
                basic_counts=(int(bc[0]), int(bc[1]), int(bc[2]), int(bc[3]), int(bc[4])),
            )
        )
    return proposals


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
    """Refine `initial_specs` via `V_deck`: MDLM uses multi-card re-masking; AR uses local swaps + Stage 2 basics."""
    rng = np.random.default_rng(seed)
    dev = card_encoder.device
    gen = torch.Generator(device=dev)
    gen.manual_seed(seed + 17)
    model.eval()
    card_encoder.eval()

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
        if cfg.decoder_mode == "mdlm":
            for info, cur in zip(pool_infos, best_specs, strict=True):
                start = len(cand_pairs)
                cand_pairs.append((info, cur))
                props = mdlm_remask_proposals(
                    model,
                    unique_vecs,
                    unique_map,
                    info,
                    cur,
                    num_proposals=neighbors_per_round,
                    rng=rng,
                    generator=gen,
                )
                for prop in props:
                    cand_pairs.append((info, prop))
                slices.append((start, len(cand_pairs)))
        else:
            raw_muts: list[tuple[PoolBuildInfo, DeckSpec]] = []
            mut_slices: list[tuple[int, int]] = []
            for info, cur in zip(pool_infos, best_specs, strict=True):
                start = len(raw_muts)
                for j in range(neighbors_per_round):
                    if j % 2 == 0:
                        mut = mutate_spell_swap(
                            info, cur, rng, min_swaps=1, max_swaps=3
                        )
                    else:
                        mut = mutate_mana_and_curve(
                            info,
                            cur,
                            rng,
                            min_nonbasics=cfg.min_nonbasics,
                            max_nonbasics=cfg.max_nonbasics,
                        )
                    raw_muts.append((info, mut))
                mut_slices.append((start, len(raw_muts)))
            # Re-run the model's Stage 2 basic allocator on every mutated nonbasic set!
            reallocated = reallocate_basics_with_model(model, card_encoder, raw_muts)
            for (info, cur), (ms, me) in zip(
                zip(pool_infos, best_specs, strict=True), mut_slices, strict=True
            ):
                start = len(cand_pairs)
                cand_pairs.append((info, cur))
                for sp in reallocated[ms:me]:
                    cand_pairs.append((info, sp))
                slices.append((start, len(cand_pairs)))

        packed = pack_deck_specs(cand_pairs)
        remap = np.asarray(
            [unique_map[cid] for cid in packed.unique_def_ids], dtype=np.int64
        )
        remapped_idx = remap[packed.cand_unique_idx]
        scores_list: list[np.ndarray] = []
        chunk = 128
        for s in range(0, len(cand_pairs), chunk):
            e = min(s + chunk, len(cand_pairs))
            sub = PackedDeckBatch(
                unique_def_ids=unique_defs,
                cand_unique_idx=remapped_idx[s:e],
                nb_valid=packed.nb_valid[s:e],
                pool_caps=packed.pool_caps[s:e],
                in_deck_nb=packed.in_deck_nb[s:e],
                rem_nb=packed.rem_nb[s:e],
                basic_counts=packed.basic_counts[s:e],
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
    encoder = CardRulesEncoder(p_cfg, syntax_dim=cfg.syntax_dim).to(dev)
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
