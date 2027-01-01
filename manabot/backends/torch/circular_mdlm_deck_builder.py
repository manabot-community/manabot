"""Stage 2.3 Circular Plan <-> Spells <-> Live Mana & Bitter-Lesson MDLM Deckbuilder.

Internal module (off `PUBLIC_MODULES`). All 4 ladder rungs share the exact same
`CatalogTokens`-only backbone (`CardRulesEncoder` = pretrained 6-layer rotary
`BoardEncoder` + `CatalogTokenConvAttn` 64d side-branch, zero hand-crafted features,
zero card IDs at inference) and strictly masked `Stage2BasicAllocator` (`0.0` sideboard
leakage, `stop@40 = 100%`):

- Rung 0 (`plan_mode="26way"`): Stage 2.2 baseline — one-way `26-way ColorPlanHead ->
  MDLM -> Stage2BasicAllocator`.
- Rung 1 (`plan_mode="circular_profile"`): Circular `Profile <-> Spells <-> Live Mana` —
  14D continuous macro-profile (5D WUBRG share + land count + 5D MV curve + 3D types)
  revised at every denoising step alongside 5 live mana-base tokens computed by
  `Stage2BasicAllocator` on currently probable/unmasked nonbasics.
- Rung 2 (`plan_mode="circular_latent_z"`): Bitter-Lesson learned latent plan
  `z_deck in R^16` (ZERO hand-defined WUBRG/curve/type labels!) via permutation-invariant
  posterior `q(z | pool, deck)` + 4-component MoG pool prior `p(z | pool)` with per-dim
  free-bits KL + circular `z_deck <-> Spells <-> Live Mana` revision and multi-`z` search.
- Rung 3 (`plan_mode="circular_no_plan"`): Purest Bitter-Lesson — zero plan head and zero
  plan loss; pure circular `MDLM <-> Live Stage2BasicAllocator` with 1-by-1 symmetry-breaking
  early unmasking (first 4 steps unmask 1 card/step, updating live mana immediately) followed
  by parallel unmasking and multi-card re-mask refinement.
"""

from __future__ import annotations

from collections.abc import Mapping, Sequence
from dataclasses import asdict, dataclass
from itertools import combinations
import json
from math import log, pi, sqrt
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
    MACRO_PROFILE_DIM,
    NUM_COLOR_PLANS,
    PROFILE_COLOR_SLICE,
    PROFILE_CURVE_SLICE,
    PROFILE_LAND_IDX,
    PROFILE_TYPE_SLICE,
    TARGET_DECK_SIZE,
    DeckSpec,
    PoolBuildInfo,
    TwoStageLimitedBuildBatch,
    WubrgTokenSymmetry,
    allocate_basics_largest_remainder,
    basic_land_def_ids,
    deck_spec_to_deck,
    infer_deck_color_plan,
    infer_deck_macro_profile,
    linear_probe_latent_z,
    wubrg_token_symmetry,
)

CIRCULAR_BUILDER_FORMAT = "stage2-3-circular-mdlm/v1"
IN_DECK_BUCKETS = 25
REM_BUCKETS = 7
MAX_DECK_SIZE_TOKEN = 45
MAX_COPY_RANK = 8
MDLM_STATE_SIDEBOARD = 0
MDLM_STATE_IN_DECK = 1
MDLM_STATE_MASK = 2
JEPA_TURNS: tuple[int, ...] = (4, 6, 8)
NUM_JEPA_TURNS = len(JEPA_TURNS)
MAX_PROGRAM_POS = 256
TOKEN_PREFIX_LEN = 16

PlanMode = Literal[
    "26way",
    "circular_profile",
    "circular_latent_z",
    "circular_no_plan",
]

RUNG_TO_PLAN_MODE: dict[str, PlanMode] = {
    "mdlm-26way-plan": "26way",
    "mdlm-circular-profile": "circular_profile",
    "mdlm-circular-latent-z": "circular_latent_z",
    "mdlm-circular-no-plan": "circular_no_plan",
}


class CircularMdlmConfig(StrictModel):
    """Architecture and loss settings for `CircularMdlmDeckBuilder`."""

    width: int = 256
    heads: int = 4
    set_depth: int = 4
    mlp_mult: int = 4
    syntax_dim: int = 64
    backbone: Backbone = "rmsnorm_swiglu"
    plan_mode: PlanMode = "26way"
    min_nonbasics: int = DEFAULT_MIN_NONBASICS
    max_nonbasics: int = DEFAULT_MAX_NONBASICS
    target_deck_size: int = TARGET_DECK_SIZE
    wubrg_symmetry: bool = False

    # MDLM decoding & circularity settings
    mdlm_steps: int = 8
    early_one_by_one_steps: int = 4  # Rung 3 symmetry-breaking early unmasking
    self_cond_prob: float = 0.50

    # Rung 2 CVAE latent-plan settings
    latent_dim: int = 16
    prior_modes: int = 4
    prior_balance_weight: float = 0.0
    prior_repulsion_weight: float = 0.0
    prior_repulsion_margin: float = 0.0
    latent_free_bits: float = 0.25
    latent_kl_beta: float = 0.02
    latent_prior_nll_weight: float = 0.25
    latent_revise_weight: float = 0.25
    latent_prior_cond_prob: float = 0.20

    # Shared & optional Phase B ExIt / JEPA weights
    jepa_enabled: bool = False
    jepa_target_dim: int = 768
    jepa_weight: float = 0.50
    value_weight: float = 0.50
    rank_weight: float = 0.25
    plan_loss_weight: float = 2.0
    basic_loss_weight: float = 5.0
    nb_count_loss_weight: float = 2.0

    def validate_heads(self) -> None:
        validate_training_head_width(self.width, self.heads)

    @property
    def uses_live_mana(self) -> bool:
        return self.plan_mode != "26way"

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
    array_starts: Tensor
    word_remap: Tensor
    inv_perms: Tensor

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
# CardRulesEncoder: rotary Transformer + CatalogTokenConvAttn side-branch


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


class CatalogTokenConvAttn(nn.Module):
    """Purely-learned prefix-window + dilated 1D-Conv + 8-query attention over `CatalogTokens`."""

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
    """Encode `CatalogTokens` via `BoardEncoder` rotary Transformer + `CatalogTokenConvAttn`."""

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
        return [
            *self.words.parameters(),
            *self.number.parameters(),
            *self.transformer.parameters(),
            *self.program_norm.parameters(),
        ]

    def branch_parameters(self) -> list[nn.Parameter]:
        return list(self.token_branch.parameters())

    def encode_base_batch(self, card_batch: CardBatch[Tensor]) -> Tensor:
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
# Building blocks: SwiGLU & SetTransformerBlock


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

    def __init__(
        self,
        width: int,
        heads: int,
        depth_for_gain: int,
        *,
        mlp_mult: int = 4,
        backbone: Backbone = "rmsnorm_swiglu",
    ) -> None:
        super().__init__()
        validate_training_head_width(width, heads)
        self.heads = heads
        self.head_dim = width // heads
        gain = 1.0 / sqrt(2.0 * max(depth_for_gain, 1))
        self.attn_norm = _make_norm(backbone, width)
        self.qkv = nn.Linear(width, 3 * width)
        nn.init.xavier_uniform_(self.qkv.weight)
        nn.init.zeros_(self.qkv.bias)
        self.out_proj = layer_init(nn.Linear(width, width), gain=gain)
        self.mlp_norm = _make_norm(backbone, width)
        self.mlp = _make_mlp(backbone, width, mlp_mult, gain)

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
# Shared Color-Syntax Head + Strictly Masked Stage2BasicAllocator + LiveManaInjector


class CardColorSyntaxHead(nn.Module):
    """Purely-learned per-card WUBRG demand & supply projection from `CatalogTokenConvAttn`."""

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
    """Allocate WUBRG basics strictly from selected/weighted nonbasics (`0.0` sideboard leakage)."""

    def __init__(self, color_syntax: CardColorSyntaxHead) -> None:
        super().__init__()
        self.color_syntax = color_syntax
        self.alpha = nn.Parameter(torch.tensor(1.0))
        self.beta = nn.Parameter(torch.tensor(0.4))

    def forward_soft_detail(
        self,
        nb_vecs: Tensor,  # [B, S, D]
        nb_valid: Tensor,  # bool [B, S]
        slot_weights: Tensor,  # float32 [B, S] >= 0
    ) -> tuple[Tensor, Tensor, Tensor]:
        """Return `(logits [B, 5], deck_dem [B, 5], deck_sup [B, 5])` strictly masked to `nb_valid & (w > 0)`."""
        w = torch.where(
            nb_valid & (slot_weights > 0.0),
            slot_weights.float(),
            torch.zeros_like(slot_weights, dtype=torch.float32),
        )
        dem, sup = self.color_syntax(nb_vecs)
        deck_dem = (dem * w.unsqueeze(-1)).sum(dim=1)
        deck_sup = (sup * w.unsqueeze(-1)).sum(dim=1)
        with torch.autocast(deck_dem.device.type, enabled=False):
            logits = self.alpha * torch.log(
                deck_dem.clamp(min=1e-4)
            ) - self.beta * torch.log1p(deck_sup)
        return logits, deck_dem, deck_sup

    def forward_soft(
        self,
        nb_vecs: Tensor,
        nb_valid: Tensor,
        slot_weights: Tensor,
    ) -> Tensor:
        logits, _, _ = self.forward_soft_detail(nb_vecs, nb_valid, slot_weights)
        return logits

    def forward(
        self,
        basic_vecs: Tensor,  # [B, 5, D]
        nb_vecs: Tensor,  # [B, M_nb, D]
        nb_valid: Tensor,  # bool [B, M_nb]
        in_deck_nb: Tensor,  # int64 [B, M_nb]
    ) -> Tensor:
        """Return FP32 WUBRG basic logits `[B, 5]` strictly from `in_deck_nb > 0`."""
        del basic_vecs
        weights = torch.where(
            nb_valid & (in_deck_nb > 0),
            in_deck_nb.float(),
            torch.zeros_like(in_deck_nb, dtype=torch.float32),
        )
        return self.forward_soft(nb_vecs, nb_valid, weights)


class LiveManaInjector(nn.Module):
    """Compute live implied WUBRG basic-land tokens + per-card live-mana affinity at every MDLM step."""

    def __init__(
        self,
        width: int,
        card_input_dim: int,
        allocator: Stage2BasicAllocator,
    ) -> None:
        super().__init__()
        self.allocator = allocator
        self.basic_in_norm = nn.LayerNorm(card_input_dim)
        self.basic_in_proj = layer_init(nn.Linear(card_input_dim, width))
        # Per-color 7D live mana stats:
        # [live_prob, live_count/17, hard_prob, committed_frac, has_live, log1p(dem)/4, log1p(sup)/3]
        self.mana_stat_mlp = nn.Sequential(
            layer_init(nn.Linear(7, width), gain=sqrt(2.0)),
            nn.SiLU(),
            layer_init(nn.Linear(width, width)),
        )
        self.live_mana_role_emb = nn.Parameter(torch.zeros(1, 5, width))
        nn.init.normal_(self.live_mana_role_emb, std=0.02)

        # Per-card live-mana castability signal (purely from CardColorSyntaxHead vs live mana share).
        self.card_mana_mlp = nn.Sequential(
            layer_init(nn.Linear(7, width), gain=sqrt(2.0)),
            nn.SiLU(),
            layer_init(nn.Linear(width, width)),
        )
        self.card_mana_bias = nn.Sequential(
            layer_init(nn.Linear(7, 32), gain=sqrt(2.0)),
            nn.SiLU(),
            layer_init(nn.Linear(32, 1), gain=0.5),
        )

    def forward(
        self,
        basic_vecs: Tensor,  # [B, 5, D]
        slot_vecs: Tensor,  # [B, L, D]
        slot_valid: Tensor,  # bool [B, L]
        slot_states: Tensor,  # int64 [B, L] in {0=SIDEBOARD, 1=IN_DECK, 2=MASK}
        target_nb_sizes: Tensor,  # int64 [B]
        *,
        target_deck_size: int = TARGET_DECK_SIZE,
        prev_probs: Tensor | None = None,  # float32 [B, L] in [0, 1]
        fallback_color_share: Tensor | None = None,  # float32 [B, 5] (Rung 1 cold start only)
    ) -> tuple[Tensor, Tensor, Tensor, Tensor]:
        """Return `(live_mana_tokens [B, 5, W], card_mana_emb [B, L, W], card_mana_bias [B, L], live_probs [B, 5])`."""
        b = basic_vecs.shape[0]
        dev = basic_vecs.device
        dtype = slot_vecs.dtype

        hard_w = ((slot_states == MDLM_STATE_IN_DECK) & slot_valid).float()
        committed_cnt = hard_w.sum(dim=1)  # [B]
        target_nb_f = target_nb_sizes.float().clamp(min=1.0)
        committed_frac = (committed_cnt / target_nb_f).clamp(0.0, 1.0)  # [B]
        k_basics = (float(target_deck_size) - target_nb_f).clamp(min=1.0)  # [B]
        has_hard = (committed_cnt > 0.5).float()  # [B]

        if prev_probs is not None:
            masked_f = ((slot_states == MDLM_STATE_MASK) & slot_valid).float()
            need_in = (target_nb_f - committed_cnt).clamp(min=0.0)
            p_masked = prev_probs.detach().float().clamp(0.0, 1.0) * masked_f
            p_sum = p_masked.sum(dim=1, keepdim=True).clamp(min=1e-4)
            scale = (need_in.unsqueeze(-1) / p_sum).clamp(0.0, 5.0)
            soft_w = hard_w + (p_masked * scale).clamp(0.0, 1.0)
            has_live = ((committed_cnt > 0.5) | (p_masked.sum(dim=1) > 1e-3)).float()
        else:
            soft_w = hard_w
            has_live = has_hard

        # Detach allocator weights when producing live feedback so Stage 2 stays cleanly calibrated.
        with torch.no_grad():
            soft_logits, soft_dem, soft_sup = self.allocator.forward_soft_detail(
                slot_vecs, slot_valid, soft_w
            )
            hard_logits, _, _ = self.allocator.forward_soft_detail(
                slot_vecs, slot_valid, hard_w
            )
            uniform = torch.full((b, 5), 0.2, device=dev, dtype=torch.float32)
            soft_probs = F.softmax(soft_logits, dim=-1)
            hard_probs = torch.where(
                has_hard[:, None] > 0.5, F.softmax(hard_logits, dim=-1), uniform
            )
            cold_prior = (
                fallback_color_share.detach().float()
                if fallback_color_share is not None
                else uniform
            )
            live_probs = torch.where(has_live[:, None] > 0.5, soft_probs, cold_prior)
            live_counts = live_probs * k_basics[:, None]

        # Build the 5 live mana-base tokens `[B, 5, W]`.
        stat_feat = torch.stack(
            (
                live_probs,
                live_counts / 17.0,
                hard_probs,
                committed_frac[:, None].expand(b, 5),
                has_live[:, None].expand(b, 5),
                torch.log1p(soft_dem) / 4.0,
                torch.log1p(soft_sup) / 3.0,
            ),
            dim=-1,
        ).to(dtype)
        live_mana_tokens = (
            self.basic_in_proj(self.basic_in_norm(basic_vecs))
            + self.mana_stat_mlp(stat_feat)
            + self.live_mana_role_emb.to(dtype)
        )

        # Compute per-card live-mana castability signal from CardColorSyntaxHead.
        dem, sup = self.allocator.color_syntax(slot_vecs)  # [B, L, 5]
        # Coverage of each color under live mana base (3x share saturates at ~1.0 for 2c/3c decks).
        color_cov = (live_probs[:, None, :] * 3.0).clamp(0.0, 1.0)
        on_dem = (dem * color_cov).sum(dim=-1)
        off_dem = (dem * (1.0 - color_cov)).sum(dim=-1)
        on_sup = (sup * color_cov).sum(dim=-1)
        off_sup = (sup * (1.0 - color_cov)).sum(dim=-1)

        eff_gate = (
            torch.ones((b,), device=dev, dtype=torch.float32)
            if fallback_color_share is not None
            else has_live
        )
        gate_l = eff_gate[:, None]
        card_feat = torch.stack(
            (
                on_dem * gate_l,
                off_dem * gate_l,
                on_sup * gate_l,
                off_sup * gate_l,
                torch.log1p(on_dem) * gate_l,
                torch.log1p(off_dem) * gate_l,
                gate_l.expand_as(on_dem),
            ),
            dim=-1,
        )
        card_mana_emb = self.card_mana_mlp(card_feat.to(dtype)) * gate_l.unsqueeze(-1).to(
            dtype
        )
        with torch.autocast(card_feat.device.type, enabled=False):
            card_mana_bias = self.card_mana_bias(card_feat).squeeze(-1) * gate_l

        return live_mana_tokens, card_mana_emb, card_mana_bias, live_probs


# ---------------------------------------------------------------------------
# Rung 0: Stage 2.2 26-Way ColorPlanHead (exact baseline control)


class ColorPlanHead(nn.Module):
    """Rung 0 baseline: 26-way WUBRG color-plan head frozen at t=0."""

    def __init__(
        self, config: CircularMdlmConfig, color_syntax: CardColorSyntaxHead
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
        nb_vecs: Tensor,
        nb_valid: Tensor,
        pool_caps: Tensor,
    ) -> Tensor:
        pool_cnt = torch.where(
            nb_valid, pool_caps.float(), torch.zeros_like(pool_caps, dtype=torch.float32)
        )
        dem, sup = self.color_syntax(nb_vecs)
        pool_dem = (dem * pool_cnt.unsqueeze(-1)).sum(dim=1) / 10.0
        pool_sup = (sup * pool_cnt.unsqueeze(-1)).sum(dim=1) / 5.0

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
        self, nb_vecs: Tensor, plan_mask: Tensor
    ) -> tuple[Tensor, Tensor, Tensor]:
        dem, sup = self.color_syntax(nb_vecs)
        pm = plan_mask.float()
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
# Rung 1: Continuous 14D MacroProfileHead (Circular Revisable Profile)


class MacroProfileHead(nn.Module):
    """Rung 1: continuous 14D macro-profile predictor & revisable circular profile token."""

    def __init__(
        self,
        config: CircularMdlmConfig,
        card_input_dim: int,
        color_syntax: CardColorSyntaxHead,
    ) -> None:
        super().__init__()
        w = config.width
        self.color_syntax = color_syntax
        self.pool_in_norm = nn.LayerNorm(card_input_dim)
        self.pool_in_proj = layer_init(nn.Linear(card_input_dim, w))
        self.pool_cap_emb = nn.Embedding(REM_BUCKETS, w)
        self.pool_cls = nn.Parameter(torch.zeros(1, 1, w))
        nn.init.normal_(self.pool_cls, std=0.02)
        self.pool_blocks = nn.ModuleList(
            SetTransformerBlock(
                w, config.heads, 2, mlp_mult=2, backbone=config.backbone
            )
            for _ in range(2)
        )
        self.pool_norm = _make_norm(config.backbone, w)
        # Pool head takes [cls, pool_mean, pool_dem(5), pool_sup(5)] -> 14 raw logits.
        self.init_head = nn.Sequential(
            layer_init(nn.Linear(2 * w + 10, w)),
            nn.SiLU(),
            layer_init(nn.Linear(w, MACRO_PROFILE_DIM), gain=1.0),
        )
        # Step-wise profile revision head from denoiser deck CLS.
        self.revise_head = nn.Sequential(
            layer_init(nn.Linear(w + MACRO_PROFILE_DIM, w)),
            nn.SiLU(),
            layer_init(nn.Linear(w, MACRO_PROFILE_DIM), gain=1.0),
        )
        # Project 14D profile into a single revisable Set Transformer token + per-card bilinear affinity.
        self.profile_tok_proj = nn.Sequential(
            layer_init(nn.Linear(MACRO_PROFILE_DIM, w)),
            nn.SiLU(),
            layer_init(nn.Linear(w, w)),
        )
        self.card_prof_key = nn.Sequential(
            nn.LayerNorm(card_input_dim),
            layer_init(nn.Linear(card_input_dim, 64), gain=sqrt(2.0)),
            nn.SiLU(),
            layer_init(nn.Linear(64, 32), gain=1.0),
        )
        self.prof_query = nn.Sequential(
            layer_init(nn.Linear(MACRO_PROFILE_DIM, 64), gain=sqrt(2.0)),
            nn.SiLU(),
            layer_init(nn.Linear(64, 32), gain=1.0),
        )
        self.card_prof_emb = layer_init(nn.Linear(32, w))
        self.card_prof_bias = layer_init(nn.Linear(32, 1), gain=0.5)

    @staticmethod
    def logits_to_profile(raw_logits: Tensor) -> Tensor:
        """Convert FP32 raw logits `[B, 14]` to normalized continuous profile `[B, 14]`."""
        raw = raw_logits.float()
        with torch.autocast(raw.device.type, enabled=False):
            colors = F.softmax(raw[:, PROFILE_COLOR_SLICE], dim=-1)
            land_f = torch.sigmoid(raw[:, PROFILE_LAND_IDX : PROFILE_LAND_IDX + 1])
            curve = F.softmax(raw[:, PROFILE_CURVE_SLICE], dim=-1)
            types = F.softmax(raw[:, PROFILE_TYPE_SLICE], dim=-1)
        return torch.cat((colors, land_f, curve, types), dim=-1)

    @staticmethod
    def profile_loss(
        raw_logits: Tensor, target_profile: Tensor, weights: Tensor
    ) -> tuple[Tensor, float]:
        """Structured loss over 5D color simplex + 1D land count + 5D curve + 3D types."""
        raw = raw_logits.float()
        tgt = target_profile.float()
        with torch.autocast(raw.device.type, enabled=False):
            c_ce = -(
                tgt[:, PROFILE_COLOR_SLICE]
                * F.log_softmax(raw[:, PROFILE_COLOR_SLICE], dim=-1).clamp(min=-30.0)
            ).sum(dim=-1)
            land_pred = torch.sigmoid(raw[:, PROFILE_LAND_IDX])
            l_err = F.smooth_l1_loss(
                land_pred, tgt[:, PROFILE_LAND_IDX], reduction="none"
            )
            cv_ce = -(
                tgt[:, PROFILE_CURVE_SLICE]
                * F.log_softmax(raw[:, PROFILE_CURVE_SLICE], dim=-1).clamp(min=-30.0)
            ).sum(dim=-1)
            ty_ce = -(
                tgt[:, PROFILE_TYPE_SLICE]
                * F.log_softmax(raw[:, PROFILE_TYPE_SLICE], dim=-1).clamp(min=-30.0)
            ).sum(dim=-1)
            per_deck = 1.5 * c_ce + 2.0 * l_err + 0.5 * cv_ce + 0.5 * ty_ce
            loss = (per_deck * weights).sum() / weights.sum().clamp(min=1e-6)
            pred_prof = MacroProfileHead.logits_to_profile(raw)
            l1_val = float((pred_prof - tgt).abs().mean().detach().item())
        return loss, l1_val

    def forward_pool_profile(
        self, nb_vecs: Tensor, nb_valid: Tensor, pool_caps: Tensor
    ) -> tuple[Tensor, Tensor]:
        """Return `(raw_logits [B, 14], profile_0 [B, 14])` strictly from pool `CatalogTokens`."""
        b = nb_vecs.shape[0]
        c_tok = self.pool_in_proj(self.pool_in_norm(nb_vecs)) + self.pool_cap_emb(
            pool_caps.clamp(0, REM_BUCKETS - 1)
        )
        tokens = torch.cat((self.pool_cls.expand(b, 1, -1), c_tok), dim=1)
        valid = torch.cat(
            (torch.ones((b, 1), device=nb_vecs.device, dtype=torch.bool), nb_valid),
            dim=1,
        )
        for blk in self.pool_blocks:
            tokens = blk(tokens, valid)
        tokens = self.pool_norm(tokens)
        cls_h = tokens[:, 0].float()
        w_v = nb_valid.float()
        pool_mean = (tokens[:, 1:].float() * w_v.unsqueeze(-1)).sum(dim=1) / w_v.sum(
            dim=1, keepdim=True
        ).clamp(min=1.0)

        dem, sup = self.color_syntax(nb_vecs)
        pool_cnt = torch.where(
            nb_valid, pool_caps.float(), torch.zeros_like(pool_caps, dtype=torch.float32)
        )
        pool_dem = (dem * pool_cnt.unsqueeze(-1)).sum(dim=1) / 10.0
        pool_sup = (sup * pool_cnt.unsqueeze(-1)).sum(dim=1) / 5.0
        feat = torch.cat((cls_h, pool_mean, pool_dem, pool_sup), dim=-1)
        with torch.autocast(feat.device.type, enabled=False):
            raw = self.init_head(feat)
        return raw, self.logits_to_profile(raw)

    def revise_profile(
        self, deck_h: Tensor, current_profile: Tensor
    ) -> tuple[Tensor, Tensor]:
        feat = torch.cat((deck_h.float(), current_profile.float()), dim=-1)
        with torch.autocast(feat.device.type, enabled=False):
            raw = self.revise_head(feat)
        return raw, self.logits_to_profile(raw)

    def profile_token(self, profile: Tensor, dtype: torch.dtype) -> Tensor:
        return self.profile_tok_proj(profile.to(dtype)).unsqueeze(1)

    def condition_cards(
        self, slot_vecs: Tensor, profile: Tensor
    ) -> tuple[Tensor, Tensor]:
        """Purely-learned bilinear `CatalogTokens` <-> 14D macro-profile card conditioning."""
        ck = self.card_prof_key(slot_vecs)  # [B, L, 32]
        pq = self.prof_query(profile.to(slot_vecs.dtype))[:, None, :]  # [B, 1, 32]
        inter = ck * pq
        card_emb = self.card_prof_emb(inter)
        with torch.autocast(inter.device.type, enabled=False):
            card_bias = self.card_prof_bias(inter.float()).squeeze(-1)
        return card_emb, card_bias


# ---------------------------------------------------------------------------
# Rung 2: Bitter-Lesson Learned Latent Plan z_deck in R^16 (CVAE + MoG Prior)


def _same_pool_mode_stats(
    targets: Sequence[tuple[PoolBuildInfo, DeckSpec]], mu_q: Tensor, assignments: Tensor
) -> dict[str, float]:
    """Count each distinct pair once, even when replay duplicates a target."""
    pools: dict[str, dict[DeckSpec, int]] = {}
    for i, (info, spec) in enumerate(targets):
        pools.setdefault(info.pool_id, {})[spec] = i
    edges = [edge for pool in pools.values() for edge in combinations(pool.values(), 2)]
    if not edges:
        return {}
    left, right = np.asarray(edges).T
    modes = to_numpy(assignments)
    means = to_numpy(mu_q.detach().float())
    distances = np.linalg.norm(means[left] - means[right], axis=1) / sqrt(means.shape[1])
    return {
        "distill/z_same_pool_pairs": float(len(edges)),
        "distill/z_same_pool_separation": float(np.mean(modes[left] != modes[right])),
        "distill/z_same_pool_median_dist": float(np.median(distances)),
    }


class LatentDeckPlanModule(nn.Module):
    """Rung 2: ZERO hand-defined WUBRG/curve/type labels! Learned `z_deck in R^16`.

    - Permutation-invariant posterior `q(z | pool, deck) -> (mu_q, logvar_q)`
    - 4-component Mixture-of-Gaussians pool prior `p(z | pool) -> (mix_logits, mu_p, logvar_p)`
    - Free-bits KL regularization (`0.25` nats/dim) + MoG NLL prior fit (zero collapse)
    - Circular step-wise revision `z_{t+1} = revise_z(deck_h, z_t)`
    """

    def __init__(self, config: CircularMdlmConfig, card_input_dim: int) -> None:
        super().__init__()
        w = config.width
        self.config = config
        self.latent_dim = config.latent_dim
        self.prior_modes = config.prior_modes
        self.syntax_dim = min(config.syntax_dim, card_input_dim)

        # Shared lightweight card projection for posterior & prior encoders
        # Normalize full card_vecs and the clean CatalogTokenConvAttn syntax slice separately
        # so 384d frozen gameplay dims never drown out 64d syntax signal.
        self.enc_in_norm = nn.LayerNorm(card_input_dim)
        self.enc_syn_norm = nn.LayerNorm(self.syntax_dim)
        self.enc_in_proj = layer_init(nn.Linear(card_input_dim + self.syntax_dim, w))
        self.cap_emb = nn.Embedding(REM_BUCKETS, w)
        self.in_deck_emb = nn.Embedding(IN_DECK_BUCKETS, w)
        self.is_basic_emb = nn.Embedding(2, w)

        # Posterior q(z | pool, deck)
        self.post_cls = nn.Parameter(torch.zeros(1, 1, w))
        nn.init.normal_(self.post_cls, std=0.02)
        self.post_blocks = nn.ModuleList(
            SetTransformerBlock(
                w, config.heads, 2, mlp_mult=2, backbone=config.backbone
            )
            for _ in range(2)
        )
        self.post_norm = _make_norm(config.backbone, w)
        self.post_head = nn.Sequential(
            nn.LayerNorm(3 * w),
            layer_init(nn.Linear(3 * w, w), gain=sqrt(2.0)),
            nn.SiLU(),
            layer_init(nn.Linear(w, 2 * self.latent_dim), gain=1.5),
        )
        # Crisp initial posterior std (~0.29) vs prior std (~0.47): high SNR, zero step-0 KL shock.
        with torch.no_grad():
            self.post_head[-1].bias[self.latent_dim :].fill_(-2.5)

        # Pool prior p(z | pool): K-component Mixture of Gaussians
        self.prior_cls = nn.Parameter(torch.zeros(1, 1, w))
        nn.init.normal_(self.prior_cls, std=0.02)
        self.prior_blocks = nn.ModuleList(
            SetTransformerBlock(
                w, config.heads, 2, mlp_mult=2, backbone=config.backbone
            )
            for _ in range(2)
        )
        self.prior_norm = _make_norm(config.backbone, w)
        self.prior_mix_head = nn.Sequential(
            layer_init(nn.Linear(2 * w, w)),
            nn.SiLU(),
            layer_init(nn.Linear(w, self.prior_modes), gain=0.5),
        )
        self.prior_params_head = nn.Sequential(
            layer_init(nn.Linear(2 * w, w)),
            nn.SiLU(),
            layer_init(
                nn.Linear(w, self.prior_modes * 2 * self.latent_dim), gain=0.5
            ),
        )
        with torch.no_grad():
            bias_view = self.prior_params_head[-1].bias.view(
                self.prior_modes, 2, self.latent_dim
            )
            bias_view[:, 1, :].fill_(-1.5)

        # Circular z token, O(1) bilinear card-to-z affinity, and revision head
        self.z_tok_proj = nn.Sequential(
            layer_init(nn.Linear(self.latent_dim, w)),
            nn.SiLU(),
            layer_init(nn.Linear(w, w)),
        )
        self.card_z_key = nn.Sequential(
            layer_init(nn.Linear(card_input_dim + self.syntax_dim, 64), gain=sqrt(2.0)),
            nn.SiLU(),
            layer_init(nn.Linear(64, 32), gain=1.0),
        )
        self.z_card_query = nn.Sequential(
            layer_init(nn.Linear(self.latent_dim, 64), gain=sqrt(2.0)),
            nn.SiLU(),
            layer_init(nn.Linear(64, 32), gain=1.0),
        )
        self.card_z_emb = layer_init(nn.Linear(32, w))
        self.card_z_bias = layer_init(nn.Linear(32, 1), gain=1.0)
        self.z_revise_head = nn.Sequential(
            layer_init(nn.Linear(w + self.latent_dim, w)),
            nn.SiLU(),
            layer_init(nn.Linear(w, self.latent_dim), gain=1.0),
        )

    def _encode_card_inputs(self, vecs: Tensor) -> Tensor:
        full = self.enc_in_norm(vecs)
        syn = self.enc_syn_norm(vecs[..., -self.syntax_dim :])
        return torch.cat((full, syn), dim=-1)

    def encode_posterior(
        self,
        basic_vecs: Tensor,  # [B, 5, D]
        basic_counts: Tensor,  # int64 [B, 5]
        nb_vecs: Tensor,  # [B, M, D]
        nb_valid: Tensor,  # bool [B, M]
        in_deck_nb: Tensor,  # int64 [B, M]
        pool_caps: Tensor,  # int64 [B, M]
    ) -> tuple[Tensor, Tensor]:
        """Return FP32 `(mu_q [B, Z], logvar_q [B, Z])`."""
        b = basic_vecs.shape[0]
        dev = basic_vecs.device
        all_vecs = torch.cat((basic_vecs, nb_vecs), dim=1)
        b_valid = torch.ones((b, 5), device=dev, dtype=torch.bool)
        all_valid = torch.cat((b_valid, nb_valid), dim=1)
        all_in = torch.cat((basic_counts, in_deck_nb), dim=1)
        b_caps = torch.full((b, 5), REM_BUCKETS - 1, device=dev, dtype=torch.int64)
        all_caps = torch.cat((b_caps, pool_caps.clamp(0, REM_BUCKETS - 2)), dim=1)
        is_bas = torch.cat(
            (
                torch.ones((b, 5), device=dev, dtype=torch.int64),
                torch.zeros_like(in_deck_nb),
            ),
            dim=1,
        )
        c_tok = (
            self.enc_in_proj(self._encode_card_inputs(all_vecs))
            + self.in_deck_emb(all_in.clamp(0, IN_DECK_BUCKETS - 1))
            + self.cap_emb(all_caps.clamp(0, REM_BUCKETS - 1))
            + self.is_basic_emb(is_bas)
        )
        tokens = torch.cat((self.post_cls.expand(b, 1, -1), c_tok), dim=1)
        valid = torch.cat(
            (torch.ones((b, 1), device=dev, dtype=torch.bool), all_valid), dim=1
        )
        for blk in self.post_blocks:
            tokens = blk(tokens, valid)
        tokens = self.post_norm(tokens)
        cls_h = tokens[:, 0].float()
        card_h = tokens[:, 1:].float()
        in_w = all_in.float() * all_valid.float()
        in_mean = (card_h * in_w.unsqueeze(-1)).sum(dim=1) / in_w.sum(
            dim=1, keepdim=True
        ).clamp(min=1.0)
        pool_w = all_valid.float()
        pool_mean = (card_h * pool_w.unsqueeze(-1)).sum(dim=1) / pool_w.sum(
            dim=1, keepdim=True
        ).clamp(min=1.0)
        # Contrast (in_mean - pool_mean) isolates chosen deck cards from the rest of the pool.
        feat = torch.cat((cls_h, in_mean, in_mean - pool_mean), dim=-1)
        with torch.autocast(feat.device.type, enabled=False):
            mu, logvar = self.post_head(feat).chunk(2, dim=-1)
            logvar = logvar.clamp(-4.0, 2.0)
        return mu, logvar

    def encode_prior(
        self,
        nb_vecs: Tensor,  # [B, M, D]
        nb_valid: Tensor,  # bool [B, M]
        pool_caps: Tensor,  # int64 [B, M]
    ) -> tuple[Tensor, Tensor, Tensor]:
        """Return FP32 `(mix_logits [B, K], mu_p [B, K, Z], logvar_p [B, K, Z])`."""
        b = nb_vecs.shape[0]
        dev = nb_vecs.device
        c_tok = self.enc_in_proj(self._encode_card_inputs(nb_vecs)) + self.cap_emb(
            pool_caps.clamp(0, REM_BUCKETS - 1)
        )
        tokens = torch.cat((self.prior_cls.expand(b, 1, -1), c_tok), dim=1)
        valid = torch.cat(
            (torch.ones((b, 1), device=dev, dtype=torch.bool), nb_valid), dim=1
        )
        for blk in self.prior_blocks:
            tokens = blk(tokens, valid)
        tokens = self.prior_norm(tokens)
        cls_h = tokens[:, 0].float()
        w_v = nb_valid.float()
        pool_mean = (tokens[:, 1:].float() * w_v.unsqueeze(-1)).sum(dim=1) / w_v.sum(
            dim=1, keepdim=True
        ).clamp(min=1.0)
        feat = torch.cat((cls_h, pool_mean), dim=-1)
        with torch.autocast(feat.device.type, enabled=False):
            mix_logits = self.prior_mix_head(feat)
            raw_p = self.prior_params_head(feat).view(
                b, self.prior_modes, 2, self.latent_dim
            )
            mu_p = raw_p[:, :, 0, :]
            logvar_p = raw_p[:, :, 1, :].clamp(-3.0, 2.0)
        return mix_logits, mu_p, logvar_p

    @staticmethod
    def sample_reparam(
        mu: Tensor, logvar: Tensor, *, generator: torch.Generator | None = None
    ) -> Tensor:
        std = torch.exp(0.5 * logvar)
        if generator is None:
            eps = torch.randn_like(mu)
        else:
            eps = torch.randn(mu.shape, device=mu.device, dtype=mu.dtype, generator=generator)
        return mu + std * eps

    def sample_prior(
        self,
        mix_logits: Tensor,  # [B, K]
        mu_p: Tensor,  # [B, K, Z]
        logvar_p: Tensor,  # [B, K, Z]
        *,
        greedy: bool,
        temperature: float = 1.0,
        generator: torch.Generator | None = None,
    ) -> Tensor:
        """Draw `z_0 [B, Z]` from the MoG pool prior."""
        b = mix_logits.shape[0]
        batch_idx = torch.arange(b, device=mix_logits.device)
        if greedy:
            k_idx = mix_logits.argmax(dim=-1)
            return mu_p[batch_idx, k_idx]
        temp = max(temperature, 1e-4)
        probs = F.softmax(mix_logits / temp, dim=-1)
        k_idx = torch.multinomial(probs, num_samples=1, generator=generator).squeeze(-1)
        mu_sel = mu_p[batch_idx, k_idx]
        lv_sel = logvar_p[batch_idx, k_idx]
        std_sel = torch.exp(0.5 * lv_sel) * temp
        eps = (
            torch.randn(mu_sel.shape, device=mu_sel.device, dtype=mu_sel.dtype, generator=generator)
            if generator is not None
            else torch.randn_like(mu_sel)
        )
        return mu_sel + std_sel * eps

    def _log_joint(
        self, z: Tensor, log_pi: Tensor, mu_p: Tensor, logvar_p: Tensor
    ) -> Tensor:
        """Per-target log p(z, k | pool), [batch, modes]."""
        return log_pi - 0.5 * (
            self.latent_dim * log(2.0 * pi)
            + logvar_p.sum(dim=-1)
            + ((z[:, None, :] - mu_p) ** 2 / torch.exp(logvar_p)).sum(dim=-1)
        )

    def mode_assignments(
        self, mu_q: Tensor, mix_logits: Tensor, mu_p: Tensor, logvar_p: Tensor
    ) -> Tensor:
        """Assign targets at the posterior mean so sampling noise cannot hide collapse."""
        return self._log_joint(
            mu_q, F.log_softmax(mix_logits, dim=-1), mu_p, logvar_p
        ).argmax(dim=-1)

    def _prior_regularization(
        self, pi_prob: Tensor, log_joint: Tensor, mu_p: Tensor, assignments: Tensor
    ) -> tuple[Tensor, dict[str, float]]:
        # Balance across targets, leaving the greedy choice on each pool free to peak.
        marginal = pi_prob.mean(dim=0)
        entropy = -(marginal * marginal.clamp_min(1e-30).log()).sum()
        # KL(mean pi || U) + KL(U || mean resp). The log K terms cancel.
        # Stay in log space so even modes with zero FP32 probability get a gradient.
        log_resp = F.log_softmax(log_joint, dim=-1)
        log_load = torch.logsumexp(log_resp, dim=0) - log(log_resp.shape[0])
        balance = -entropy - log_load.mean()
        # K is small. Avoid cdist (unsupported backward on some MPS versions).
        i, j = torch.triu_indices(
            self.prior_modes, self.prior_modes, offset=1, device=mu_p.device
        )
        distances = (mu_p[:, i] - mu_p[:, j]).norm(dim=-1) / sqrt(self.latent_dim)
        repulsion = F.relu(self.config.prior_repulsion_margin - distances).mean()
        penalty = (
            self.config.prior_balance_weight * balance
            + self.config.prior_repulsion_weight * repulsion
        )
        usage = (
            (assignments[:, None] == torch.arange(self.prior_modes, device=mu_p.device))
            .float()
            .mean(dim=0)
        )
        values = (
            torch.cat(
                (torch.stack((entropy, distances.min(), balance, repulsion)), usage)
            )
            .detach()
            .tolist()
        )
        return penalty, {
            "distill/z_mode_marginal_entropy": values[0],
            "distill/z_mode_min_dist": values[1],
            "distill/z_balance": values[2],
            "distill/z_repulsion": values[3],
            **{f"distill/z_mode_usage_{k}": v for k, v in enumerate(values[4:])},
        }

    def compute_cvae_losses(
        self,
        mu_q: Tensor,
        logvar_q: Tensor,
        z_post: Tensor,
        mix_logits: Tensor,
        mu_p: Tensor,
        logvar_p: Tensor,
        weights: Tensor,
        *,
        free_bits: float,
        prior_nll_weight: float = 1.0,
        targets: Sequence[tuple[PoolBuildInfo, DeckSpec]] = (),
    ) -> tuple[Tensor, Tensor, Tensor, dict[str, float]]:
        """Return `(kl_free_loss, weighted_prior_loss, z_prior_best [B, Z], stats)`."""
        with torch.autocast(mu_q.device.type, enabled=False):
            log_pi = F.log_softmax(mix_logits, dim=-1)
            log_joint = self._log_joint(z_post.detach(), log_pi, mu_p, logvar_p)
            log_p_z = torch.logsumexp(log_joint, dim=-1)  # [B]
            # Mild entropy regularizer keeps MoG modes alive without overriding data fit.
            pi_prob = torch.exp(log_pi)
            mix_ent = -(pi_prob * log_pi).sum(dim=-1)
            per_deck_prior_nll = -log_p_z - 0.02 * mix_ent
            prior_nll = (per_deck_prior_nll * weights).sum() / weights.sum().clamp(
                min=1e-6
            )

            prior_loss = prior_nll_weight * prior_nll
            mode_stats: dict[str, float] = {}
            if self.prior_modes > 1 and (
                self.config.prior_balance_weight or self.config.prior_repulsion_weight
            ):
                with torch.no_grad():
                    assignments = self.mode_assignments(
                        mu_q, mix_logits, mu_p, logvar_p
                    )
                penalty, mode_stats = self._prior_regularization(
                    pi_prob, log_joint, mu_p, assignments
                )
                prior_loss = prior_loss + penalty
                mode_stats.update(_same_pool_mode_stats(targets, mu_q, assignments))

            # KL moves only q. Load balance above also needs gradients into p.
            resp = F.softmax(log_joint.detach(), dim=-1)
            mu_pd = mu_p.detach()
            lv_pd = logvar_p.detach()
            var_q = torch.exp(logvar_q)[:, None, :]
            var_pd = torch.exp(lv_pd)
            kl_k_d = 0.5 * (
                lv_pd
                - logvar_q[:, None, :]
                + (var_q + (mu_q[:, None, :] - mu_pd) ** 2) / var_pd
                - 1.0
            )  # [B, K, Z]
            kl_dim = (resp[:, :, None] * kl_k_d).sum(dim=1)  # [B, Z]
            w_norm = weights / weights.sum().clamp(min=1e-6)
            kl_per_dim_mean = (kl_dim * w_norm[:, None]).sum(dim=0)  # [Z]
            kl_raw_sum = float(kl_per_dim_mean.sum().detach().item())
            kl_free = torch.clamp(kl_per_dim_mean, min=free_bits).sum()

            # Closest prior mode sample for 20% prior-conditioned training steps (eliminates train-test gap).
            best_k = resp.argmax(dim=-1)
            b_idx = torch.arange(mu_q.shape[0], device=mu_q.device)
            z_prior_best = self.sample_reparam(
                mu_pd[b_idx, best_k], lv_pd[b_idx, best_k]
            )

            active_dims = (
                float((mu_q.detach().std(dim=0, unbiased=False) > 0.1).sum().item())
                if mu_q.shape[0] > 1
                else 0.0
            )
            mode_ent = float(mix_ent.mean().detach().item())

        return (
            kl_free,
            prior_loss,
            z_prior_best,
            {
                "distill/z_kl": kl_raw_sum,
                "distill/z_prior_nll": float(prior_nll.detach().item()),
                "distill/z_active_dims": active_dims,
                "distill/z_mode_entropy": mode_ent,
                **mode_stats,
            },
        )

    def z_token(self, z_vec: Tensor, dtype: torch.dtype) -> Tensor:
        return self.z_tok_proj(z_vec.to(dtype)).unsqueeze(1)

    def condition_cards(
        self, slot_vecs: Tensor, z_vec: Tensor
    ) -> tuple[Tensor, Tensor]:
        """Purely-learned O(1) bilinear `CatalogTokens` <-> `z_deck` card conditioning."""
        ck = self.card_z_key(self._encode_card_inputs(slot_vecs))  # [B, L, 32]
        zq = self.z_card_query(z_vec.to(slot_vecs.dtype))[:, None, :]  # [B, 1, 32]
        inter = ck * zq
        card_emb = self.card_z_emb(inter)
        with torch.autocast(inter.device.type, enabled=False):
            card_bias = self.card_z_bias(inter.float()).squeeze(-1)
        return card_emb, card_bias

    def bottleneck_recon_loss(
        self,
        basic_vecs: Tensor,  # [B, 5, D]
        basic_target_share: Tensor,  # float32 [B, 5]
        nb_vecs: Tensor,  # [B, M, D]
        nb_valid: Tensor,  # bool [B, M]
        in_deck_nb: Tensor,  # int64 [B, M]
        z_post: Tensor,  # [B, Z]
        weights: Tensor,  # [B]
    ) -> Tensor:
        """Context-free bilinear bag-of-cards reconstruction from `z_post` alone (zero hand labels).

        Prevents posterior collapse by forcing `z_deck in R^16` to compress deck membership
        and basic-land share purely through `CatalogTokens` embeddings.
        """
        _, nb_logits = self.condition_cards(nb_vecs, z_post)
        nb_tgt = (in_deck_nb > 0).float()
        nb_bce = F.binary_cross_entropy_with_logits(nb_logits, nb_tgt, reduction="none")
        valid_f = nb_valid.float()
        per_deck_nb = (nb_bce * valid_f).sum(dim=-1) / valid_f.sum(dim=-1).clamp(min=1.0)

        _, bas_logits = self.condition_cards(basic_vecs, z_post)
        per_deck_bas = -(
            basic_target_share.float() * F.log_softmax(bas_logits, dim=-1).clamp(min=-30.0)
        ).sum(dim=-1)

        per_deck = per_deck_nb + 0.5 * per_deck_bas
        return (per_deck * weights).sum() / weights.sum().clamp(min=1e-6)

    def revise_z(self, deck_h: Tensor, current_z: Tensor) -> Tensor:
        feat = torch.cat((deck_h.float(), current_z.float()), dim=-1)
        with torch.autocast(feat.device.type, enabled=False):
            return self.z_revise_head(feat)


# ---------------------------------------------------------------------------
# Unified CircularMdlmDeckBuilder across all 4 ladder rungs


class CircularMdlmDeckBuilder(nn.Module):
    """Unified 4-rung MDLM Limited deckbuilder sharing one `CatalogTokens` Set Transformer trunk."""

    def __init__(
        self,
        config: CircularMdlmConfig,
        *,
        card_input_dim: int,
    ) -> None:
        super().__init__()
        config.validate_heads()
        self.config = config
        self.card_input_dim = card_input_dim
        w = config.width

        eff_syntax_dim = min(config.syntax_dim, card_input_dim)
        self.color_syntax = CardColorSyntaxHead(eff_syntax_dim)
        self.stage2_allocator = Stage2BasicAllocator(self.color_syntax)

        # Plan-mode specific modules (cleanly instantiated only for the active rung!)
        self.color_plan_head: ColorPlanHead | None = (
            ColorPlanHead(config, self.color_syntax)
            if config.plan_mode == "26way"
            else None
        )
        self.profile_head: MacroProfileHead | None = (
            MacroProfileHead(config, card_input_dim, self.color_syntax)
            if config.plan_mode == "circular_profile"
            else None
        )
        self.latent_plan: LatentDeckPlanModule | None = (
            LatentDeckPlanModule(config, card_input_dim)
            if config.plan_mode == "circular_latent_z"
            else None
        )
        self.live_mana: LiveManaInjector | None = (
            LiveManaInjector(w, card_input_dim, self.stage2_allocator)
            if config.uses_live_mana
            else None
        )

        # Shared Set Transformer trunk (MDLM denoiser + Complete-deck V_deck)
        self.card_in_norm = nn.LayerNorm(card_input_dim)
        self.card_in_proj = layer_init(nn.Linear(card_input_dim, w))
        self.in_deck_emb = nn.Embedding(IN_DECK_BUCKETS, w)
        self.rem_emb = nn.Embedding(REM_BUCKETS, w)
        self.deck_size_emb = nn.Embedding(MAX_DECK_SIZE_TOKEN + 1, w)
        self.stage_emb = nn.Embedding(4, w)  # 2=V_deck, 3=MDLM
        self.is_basic_slot_emb = nn.Embedding(2, w)
        self.deck_cls = nn.Parameter(torch.zeros(1, 1, w))
        nn.init.normal_(self.deck_cls, std=0.02)

        self.blocks = nn.ModuleList(
            SetTransformerBlock(
                w,
                config.heads,
                config.set_depth,
                mlp_mult=config.mlp_mult,
                backbone=config.backbone,
            )
            for _ in range(config.set_depth)
        )
        self.trunk_norm = _make_norm(config.backbone, w)

        # MDLM denoiser heads
        self.mdlm_state_emb = nn.Embedding(3, w)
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

        # Complete-deck latent projection + FP32 V_deck scalar value head (Phase B ExIt)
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

        # Optional Phase B matchup-conditioned Deck-to-Board JEPA predictor (`T4, T6, T8`)
        self.jepa_turn_emb = nn.Embedding(NUM_JEPA_TURNS, w)
        self.jepa_predictor = nn.Sequential(
            layer_init(nn.Linear(4 * w, 2 * w)),
            nn.LayerNorm(2 * w),
            nn.SiLU(),
            layer_init(nn.Linear(2 * w, config.jepa_target_dim), gain=0.1),
        )

    def _run_trunk(
        self,
        prefix_toks: Tensor,  # [B, P, W] (at least [CLS] at index 0)
        card_tok: Tensor,  # [B, S, W]
        cand_valid: Tensor,  # bool [B, S]
    ) -> tuple[Tensor, Tensor]:
        b, p_len, _ = prefix_toks.shape
        tokens = torch.cat((prefix_toks, card_tok), dim=1)
        valid = torch.cat(
            (
                torch.ones((b, p_len), device=prefix_toks.device, dtype=torch.bool),
                cand_valid,
            ),
            dim=1,
        )
        for block in self.blocks:
            tokens = block(tokens, valid)
        tokens = self.trunk_norm(tokens)
        return tokens[:, 0], tokens[:, p_len:]

    def forward_nb_count(
        self,
        nb_vecs: Tensor,
        nb_valid: Tensor,
        pool_caps: Tensor,
        *,
        plan_mask: Tensor | None = None,
        profile: Tensor | None = None,
        z_plan: Tensor | None = None,
    ) -> Tensor:
        """Predict target nonbasic count logits `[B, num_nb_count_classes]`."""
        b = nb_vecs.shape[0]
        dev = nb_vecs.device
        dtype = nb_vecs.dtype
        c_tok = self.card_in_proj(self.card_in_norm(nb_vecs)) + self.rem_emb(
            pool_caps.clamp(0, REM_BUCKETS - 1)
        )
        stage_t = torch.full((b,), 3, device=dev, dtype=torch.int64)
        cls_tok = self.deck_cls.expand(b, 1, -1) + self.stage_emb(stage_t).unsqueeze(1)
        extra_prefix: list[Tensor] = [cls_tok]

        if self.config.plan_mode == "26way":
            assert self.color_plan_head is not None and plan_mask is not None
            z_p, card_p_emb, _ = self.color_plan_head.condition_cards(nb_vecs, plan_mask)
            c_tok = c_tok + card_p_emb
            extra_prefix[0] = extra_prefix[0] + z_p.unsqueeze(1)
        elif self.config.plan_mode == "circular_profile":
            assert self.profile_head is not None and profile is not None
            extra_prefix.append(self.profile_head.profile_token(profile, dtype))
        elif self.config.plan_mode == "circular_latent_z":
            assert self.latent_plan is not None and z_plan is not None
            extra_prefix.append(self.latent_plan.z_token(z_plan, dtype))

        prefix = torch.cat(extra_prefix, dim=1)
        deck_h, card_h = self._run_trunk(prefix, c_tok, nb_valid)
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
        slot_states: Tensor,  # int64 [B, L]
        slot_copy_ranks: Tensor,  # int64 [B, L]
        target_nb_sizes: Tensor,  # int64 [B]
        mask_rates: Tensor,  # float32 [B]
        *,
        plan_mask: Tensor | None = None,  # Rung 0: [B, 5]
        profile: Tensor | None = None,  # Rung 1: [B, 14]
        z_plan: Tensor | None = None,  # Rung 2: [B, Z]
        prev_probs: Tensor | None = None,  # Rungs 1, 2, 3: optional [B, L]
    ) -> tuple[Tensor, dict[str, Tensor]]:
        """Denoise masked pool slots -> `(slot_logits [B, L], aux_dict)`.

        `aux_dict` carries:
        - `live_probs [B, 5]` (for circular Rungs 1, 2, 3)
        - `revised_profile_logits [B, 14]` & `revised_profile [B, 14]` (Rung 1)
        - `revised_z [B, Z]` (Rung 2)
        """
        b, l_len, _ = slot_vecs.shape
        dev = slot_vecs.device
        dtype = slot_vecs.dtype
        aux: dict[str, Tensor] = {}

        t_feat = torch.stack((mask_rates.float(), 1.0 - mask_rates.float()), dim=-1).to(
            dtype
        )
        t_emb = self.mdlm_time_mlp(t_feat)

        c_tok = (
            self.card_in_proj(self.card_in_norm(slot_vecs))
            + self.mdlm_state_emb(slot_states.clamp(0, 2))
            + self.mdlm_copy_rank_emb(slot_copy_ranks.clamp(0, MAX_COPY_RANK - 1))
        )
        stage_t = torch.full((b,), 3, device=dev, dtype=torch.int64)
        cls_tok = (
            self.deck_cls.expand(b, 1, -1)
            + self.deck_size_emb(target_nb_sizes.clamp(0, MAX_DECK_SIZE_TOKEN)).unsqueeze(1)
            + self.stage_emb(stage_t).unsqueeze(1)
            + t_emb.unsqueeze(1)
        )
        prefix_list: list[Tensor] = [cls_tok]
        residual_bias = torch.zeros((b, l_len), device=dev, dtype=torch.float32)

        if self.config.plan_mode == "26way":
            assert self.color_plan_head is not None and plan_mask is not None
            z_p, card_p_emb, card_p_bias = self.color_plan_head.condition_cards(
                slot_vecs, plan_mask
            )
            c_tok = c_tok + card_p_emb
            prefix_list[0] = prefix_list[0] + z_p.unsqueeze(1)
            residual_bias = residual_bias + card_p_bias
        else:
            assert self.live_mana is not None
            fallback_colors: Tensor | None = None
            if self.config.plan_mode == "circular_profile":
                assert self.profile_head is not None and profile is not None
                prefix_list.append(self.profile_head.profile_token(profile, dtype))
                card_p_emb, card_p_bias = self.profile_head.condition_cards(
                    slot_vecs, profile
                )
                c_tok = c_tok + card_p_emb
                residual_bias = residual_bias + card_p_bias
                fallback_colors = profile[:, PROFILE_COLOR_SLICE]
            elif self.config.plan_mode == "circular_latent_z":
                assert self.latent_plan is not None and z_plan is not None
                prefix_list.append(self.latent_plan.z_token(z_plan, dtype))
                card_z_emb, card_z_bias = self.latent_plan.condition_cards(
                    slot_vecs, z_plan
                )
                c_tok = c_tok + card_z_emb
                residual_bias = residual_bias + card_z_bias

            live_tokens, card_mana_emb, card_mana_bias, live_probs = self.live_mana(
                basic_vecs,
                slot_vecs,
                slot_valid,
                slot_states,
                target_nb_sizes,
                target_deck_size=self.config.target_deck_size,
                prev_probs=prev_probs,
                fallback_color_share=fallback_colors,
            )
            prefix_list.append(live_tokens)
            c_tok = c_tok + card_mana_emb
            residual_bias = residual_bias + card_mana_bias
            aux["live_probs"] = live_probs

        prefix = torch.cat(prefix_list, dim=1)
        deck_h, slot_h = self._run_trunk(prefix, c_tok, slot_valid)
        feat = torch.cat(
            (slot_h.float(), deck_h.float().unsqueeze(1).expand(b, l_len, -1)), dim=-1
        )
        with torch.autocast(feat.device.type, enabled=False):
            logits = self.mdlm_slot_logit(feat).squeeze(-1) + residual_bias

        if self.config.plan_mode == "circular_profile":
            assert self.profile_head is not None and profile is not None
            rev_logits, rev_prof = self.profile_head.revise_profile(deck_h, profile)
            aux["revised_profile_logits"] = rev_logits
            aux["revised_profile"] = rev_prof
        elif self.config.plan_mode == "circular_latent_z":
            assert self.latent_plan is not None and z_plan is not None
            aux["revised_z"] = self.latent_plan.revise_z(deck_h, z_plan)

        return logits, aux

    def forward_stage2_basics(
        self,
        basic_vecs: Tensor,
        nb_vecs: Tensor,
        nb_valid: Tensor,
        in_deck_nb: Tensor,
    ) -> Tensor:
        return self.stage2_allocator(basic_vecs, nb_vecs, nb_valid, in_deck_nb)

    def encode_complete_deck(
        self,
        basic_vecs: Tensor,
        basic_counts: Tensor,
        nb_vecs: Tensor,
        nb_valid: Tensor,
        in_deck_nb: Tensor,
        rem_nb: Tensor,
    ) -> tuple[Tensor, Tensor]:
        """Encode complete 40-card deck -> `(z_deck_eval [B, W], v_deck [B])`."""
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
        z_deck_viewer: Tensor,
        z_deck_opp: Tensor,
        turn_bucket: Tensor,
    ) -> Tensor:
        t_emb = self.jepa_turn_emb(turn_bucket.clamp(0, NUM_JEPA_TURNS - 1)).float()
        zv = z_deck_viewer.float()
        zo = z_deck_opp.float()
        feat = torch.cat((zv, zo, zv * zo, t_emb), dim=1)
        with torch.autocast(feat.device.type, enabled=False):
            return self.jepa_predictor(feat)


# ---------------------------------------------------------------------------
# Packing helpers (copy-level slots + complete decks)


@dataclass(frozen=True)
class PackedMdlmSlots:
    slot_unique_idx: np.ndarray  # int64 [B, L]
    slot_nb_idx: np.ndarray  # int64 [B, L]
    slot_copy_rank: np.ndarray  # int64 [B, L]
    slot_valid: np.ndarray  # bool [B, L]
    slot_in_deck: np.ndarray  # int64 [B, L]


def pack_mdlm_slots(
    infos: Sequence[PoolBuildInfo],
    cand_unique_idx: np.ndarray,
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
    slot_in_deck: np.ndarray,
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


@dataclass(frozen=True)
class PackedDeckBatch:
    unique_def_ids: tuple[int, ...]
    cand_unique_idx: np.ndarray
    nb_valid: np.ndarray
    pool_caps: np.ndarray
    in_deck_nb: np.ndarray
    rem_nb: np.ndarray
    basic_counts: np.ndarray


def pack_deck_specs(
    pairs: Sequence[tuple[PoolBuildInfo, DeckSpec]],
) -> PackedDeckBatch:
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
    model: CircularMdlmDeckBuilder,
    unique_card_vecs: Tensor,
    packed: PackedDeckBatch,
) -> tuple[Tensor, Tensor]:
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
# Circular MDLM Decoding (All 4 Rungs, including Rung 3 1-by-1 early unmasking)


def _sample_initial_plan(
    model: CircularMdlmDeckBuilder,
    nb_vecs: Tensor,
    nb_valid: Tensor,
    pool_caps: Tensor,
    *,
    greedy: bool,
    temperature: float,
    generator: torch.Generator | None,
    override_z: Tensor | None = None,
) -> tuple[Tensor | None, Tensor | None, Tensor | None]:
    """Return `(plan_mask, profile, z_plan)` for the active rung."""
    mode = model.config.plan_mode
    temp = max(temperature, 1e-4)
    if mode == "26way":
        assert model.color_plan_head is not None
        logits = model.color_plan_head.forward_plan(nb_vecs, nb_valid, pool_caps)
        scaled = logits if temp == 1.0 else (logits / temp)
        if greedy:
            plan_ids = scaled.argmax(dim=-1)
        else:
            probs = F.softmax(scaled, dim=-1)
            plan_ids = torch.multinomial(probs, num_samples=1, generator=generator).squeeze(-1)
        return model.color_plan_head.plan_masks[plan_ids], None, None

    if mode == "circular_profile":
        assert model.profile_head is not None
        raw_logits, prof = model.profile_head.forward_pool_profile(
            nb_vecs, nb_valid, pool_caps
        )
        if not greedy and temp != 0.0:
            noise = (
                torch.randn(
                    raw_logits.shape,
                    device=raw_logits.device,
                    dtype=raw_logits.dtype,
                    generator=generator,
                )
                * (0.15 * temp)
            )
            prof = MacroProfileHead.logits_to_profile(raw_logits + noise)
        return None, prof, None

    if mode == "circular_latent_z":
        assert model.latent_plan is not None
        if override_z is not None:
            return None, None, override_z
        mix_logits, mu_p, logvar_p = model.latent_plan.encode_prior(
            nb_vecs, nb_valid, pool_caps
        )
        z0 = model.latent_plan.sample_prior(
            mix_logits, mu_p, logvar_p, greedy=greedy, temperature=temp, generator=generator
        )
        return None, None, z0

    # Rung 3: circular_no_plan
    return None, None, None


def _circular_mdlm_unmask(
    model: CircularMdlmDeckBuilder,
    basic_vecs: Tensor,
    slot_vecs: Tensor,
    slot_valid_t: Tensor,
    slot_copy_ranks_t: Tensor,
    init_states: np.ndarray,
    slot_valid_np: np.ndarray,
    target_nb_np: np.ndarray,
    *,
    plan_mask: Tensor | None,
    profile: Tensor | None,
    z_plan: Tensor | None,
    parallel_steps: int,
    early_one_by_one_steps: int,
    greedy: bool,
    temperature: float,
    generator: torch.Generator | None,
) -> tuple[np.ndarray, np.ndarray, Tensor | None, Tensor | None]:
    """Iteratively unmask `init_states` with circular live mana & revisable plan.

    For Rung 3 (`early_one_by_one_steps > 0`), the first `early_one_by_one_steps`
    iterations each unmask exactly 1 highest-scoring `IN_DECK` card so `Stage2BasicAllocator`
    immediately updates the 5 live mana-base tokens before subsequent picks.
    """
    dev = basic_vecs.device
    b_size, l_len = init_states.shape
    states = init_states.copy()
    target_t = from_numpy(target_nb_np.astype(np.int64), dev)
    last_probs = np.full((b_size, l_len), 0.5, dtype=np.float32)
    prev_probs_t: Tensor | None = None
    cur_profile = profile
    cur_z = z_plan
    temp = max(temperature, 1e-4)

    n_early = max(0, int(early_one_by_one_steps))
    n_par = max(1, int(parallel_steps))
    total_steps = n_early + n_par

    for step in range(total_steps):
        masked_now = (states == MDLM_STATE_MASK) & slot_valid_np
        if not bool(np.any(masked_now)):
            break
        valid_counts = np.maximum(slot_valid_np.sum(axis=1), 1)
        mask_rates_np = (masked_now.sum(axis=1) / valid_counts).astype(np.float32)

        logits, aux = model.forward_mdlm_denoise(
            basic_vecs,
            slot_vecs,
            slot_valid_t,
            from_numpy(states, dev),
            slot_copy_ranks_t,
            target_t,
            from_numpy(mask_rates_np, dev),
            plan_mask=plan_mask,
            profile=cur_profile,
            z_plan=cur_z,
            prev_probs=prev_probs_t,
        )
        probs_t = torch.sigmoid(logits)
        probs_np = to_numpy(probs_t)
        prev_probs_t = probs_t.detach()

        # Circular plan revision (Rung 1 Profile, Rung 2 Latent z)
        if "revised_profile" in aux and cur_profile is not None:
            cur_profile = 0.5 * cur_profile + 0.5 * aux["revised_profile"].detach()
        if "revised_z" in aux and cur_z is not None:
            cur_z = 0.5 * cur_z + 0.5 * aux["revised_z"].detach()

        if not greedy:
            u = torch.rand(logits.shape, device=dev, generator=generator).clamp(
                1e-5, 1.0 - 1e-5
            )
            noise = torch.log(u) - torch.log(1.0 - u)
            score_np = to_numpy(logits + temp * noise)
        else:
            score_np = to_numpy(logits)

        last_probs = np.where(masked_now, probs_np, last_probs)
        is_early = step < n_early
        remaining_par_rounds = total_steps - step

        for b in range(b_size):
            m_pos = np.flatnonzero(masked_now[b])
            if len(m_pos) == 0:
                continue
            cur_in = int(np.sum((states[b] == MDLM_STATE_IN_DECK) & slot_valid_np[b]))
            cur_out = int(np.sum((states[b] == MDLM_STATE_SIDEBOARD) & slot_valid_np[b]))
            total_v = int(np.sum(slot_valid_np[b]))
            need_in = max(0, min(int(target_nb_np[b]) - cur_in, len(m_pos)))
            need_out = max(
                0, min((total_v - int(target_nb_np[b])) - cur_out, len(m_pos) - need_in)
            )

            order_desc = m_pos[np.argsort(-score_np[b, m_pos], kind="stable")]
            if is_early:
                # 1-by-1 symmetry-breaking: commit the single strongest masked IN_DECK card!
                if need_in > 0:
                    states[b, order_desc[0]] = MDLM_STATE_IN_DECK
                elif need_out > 0:
                    states[b, order_desc[-1]] = MDLM_STATE_SIDEBOARD
                continue

            if remaining_par_rounds <= 1:
                states[b, order_desc[:need_in]] = MDLM_STATE_IN_DECK
                states[b, order_desc[need_in:]] = MDLM_STATE_SIDEBOARD
            else:
                k_commit = max(1, int(round(len(m_pos) / float(remaining_par_rounds))))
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
    return final_in, last_probs, cur_profile, cur_z


def _run_stage2_basic_rollout(
    model: CircularMdlmDeckBuilder,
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


@torch.no_grad()
def rollout_circular_mdlm_builds(
    model: CircularMdlmDeckBuilder,
    unique_card_vecs: Tensor,
    build_batch: TwoStageLimitedBuildBatch,
    *,
    temperature: float = 1.0,
    greedy: bool = False,
    generator: torch.Generator | None = None,
    override_z: Tensor | None = None,
    verify: bool = True,
) -> tuple[list[DeckSpec], list[Any]]:
    """Build exact 40-card Limited decks under any of the 4 circular MDLM ladder rungs."""
    dev = unique_card_vecs.device
    b_size = build_batch.batch_size
    cand_unique_idx = from_numpy(build_batch.cand_unique_idx, dev)
    nb_valid = from_numpy(build_batch.cand_valid, dev)
    pool_caps = from_numpy(build_batch.cand_caps.astype(np.int64), dev)
    nb_vecs = unique_card_vecs[cand_unique_idx]
    basic_vecs = unique_card_vecs[:5].unsqueeze(0).expand(b_size, 5, -1)

    plan_mask, profile, z_plan = _sample_initial_plan(
        model,
        nb_vecs,
        nb_valid,
        pool_caps,
        greedy=greedy,
        temperature=temperature,
        generator=generator,
        override_z=override_z,
    )

    nb_count_logits = model.forward_nb_count(
        nb_vecs,
        nb_valid,
        pool_caps,
        plan_mask=plan_mask,
        profile=profile,
        z_plan=z_plan,
    )
    temp = max(temperature, 1e-4)
    scaled_c = nb_count_logits if temp == 1.0 else (nb_count_logits / temp)
    if greedy:
        probs_c = F.softmax(scaled_c, dim=-1)
        offsets_c = torch.arange(probs_c.shape[-1], device=dev, dtype=probs_c.dtype)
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
    init_states = np.where(
        slots.slot_valid, MDLM_STATE_MASK, MDLM_STATE_SIDEBOARD
    ).astype(np.int64)

    early_steps = (
        model.config.early_one_by_one_steps
        if model.config.plan_mode == "circular_no_plan"
        else 0
    )
    final_in, _, _, _ = _circular_mdlm_unmask(
        model,
        basic_vecs,
        slot_vecs,
        slot_valid_t,
        slot_ranks_t,
        init_states,
        slots.slot_valid,
        target_nb,
        plan_mask=plan_mask,
        profile=profile,
        z_plan=z_plan,
        parallel_steps=model.config.mdlm_steps,
        early_one_by_one_steps=early_steps,
        greedy=greedy,
        temperature=temperature,
        generator=generator,
    )
    in_deck_nb = slots_to_nonbasic_counts(final_in, slots, build_batch.max_candidates)
    build_batch.set_stage1_nonbasics(in_deck_nb)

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
    return build_batch.to_specs(), build_batch.to_decks(verify=verify)


@dataclass(frozen=True)
class CandidateBuilds:
    """One pool's greedy-first slate, with prior component IDs in decode order."""

    specs: tuple[DeckSpec, ...]
    mode_ids: tuple[int, ...] = ()


@torch.no_grad()
def rollout_candidate_builds(
    model: CircularMdlmDeckBuilder,
    unique_card_vecs: Tensor,
    build_batch: TwoStageLimitedBuildBatch,
    *,
    k: int,
    sample_temperatures: Sequence[float] | None = None,
    generator: torch.Generator | None = None,
    verify: bool = True,
) -> list[CandidateBuilds]:
    """Decode prior means or a greedy build plus draws. Explicit temperatures
    request the original ExIt sampling schedule, including for a latent plan.
    """
    if k < 1:
        raise ValueError("k must be positive")
    if sample_temperatures is not None and len(sample_temperatures) != k - 1:
        raise ValueError("expected one temperature per non-greedy candidate")
    prior = model.latent_plan
    means = None
    mode_ids: list[tuple[int, ...]] = [() for _ in build_batch.pool_infos]
    if prior is not None and sample_temperatures is None:
        if k > prior.prior_modes:
            raise ValueError("k exceeds the number of prior modes")
        dev = unique_card_vecs.device
        logits, mu, _ = prior.encode_prior(
            unique_card_vecs[from_numpy(build_batch.cand_unique_idx, dev)],
            from_numpy(build_batch.cand_valid, dev),
            from_numpy(build_batch.cand_caps.astype(np.int64), dev),
        )
        # Stable mode order preserves argmax's first-index tie break.
        order = logits.argsort(dim=-1, descending=True, stable=True)[:, :k]
        mode_ids = [tuple(row) for row in order.tolist()]
        means = mu.gather(1, order.unsqueeze(-1).expand(-1, -1, prior.latent_dim))

    rows: list[list[DeckSpec]] = [[] for _ in build_batch.pool_infos]
    for i in range(k):
        greedy = means is not None or i == 0
        temperature = 1.0
        if not greedy:
            temperature = 0.85 if sample_temperatures is None else sample_temperatures[i - 1]
        specs, _ = rollout_circular_mdlm_builds(
            model,
            unique_card_vecs,
            build_batch,
            greedy=greedy,
            temperature=temperature,
            override_z=means[:, i] if means is not None else None,
            generator=generator,
            verify=verify,
        )
        for row, spec in zip(rows, specs, strict=True):
            row.append(spec)
    return [
        CandidateBuilds(tuple(row), ids)
        for row, ids in zip(rows, mode_ids, strict=True)
    ]


@torch.no_grad()
def reallocate_basics_with_model(
    model: CircularMdlmDeckBuilder,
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
# Unified Training Loss across all 4 Ladder Rungs


def circular_mdlm_distillation_loss(
    model: CircularMdlmDeckBuilder,
    unique_card_vecs: Tensor,
    pairs: Sequence[tuple[PoolBuildInfo, DeckSpec]],
    *,
    rng: np.random.Generator,
    weights: Sequence[float] | None = None,
    prefixes_per_deck: int = 4,
    kl_beta_override: float | None = None,
) -> tuple[Tensor, dict[str, float]]:
    """Compute Stage 2 basic CE + plan/CVAE loss + circular MDLM denoising loss."""
    dev = unique_card_vecs.device
    cfg = model.config
    if not pairs:
        zero = unique_card_vecs.sum() * 0.0
        return zero, {
            "distill/plan_loss": 0.0,
            "distill/plan_acc": 0.0,
            "distill/stage1_ce": 0.0,
            "distill/nb_count_ce": 0.0,
            "distill/stage2_basic_ce": 0.0,
            "distill/total": 0.0,
        }

    packed = pack_deck_specs(pairs)
    b_size = len(pairs)
    w_arr = (
        np.ones(b_size, dtype=np.float32)
        if weights is None
        else np.asarray(weights, dtype=np.float32)
    )
    w_arr = w_arr / max(float(w_arr.mean()), 1e-6)
    w_deck_t = from_numpy(w_arr, dev)

    cand_idx_base = from_numpy(packed.cand_unique_idx, dev)
    nb_valid_base = from_numpy(packed.nb_valid, dev)
    pool_caps_base = from_numpy(packed.pool_caps, dev)
    in_deck_nb_base = from_numpy(packed.in_deck_nb, dev)
    basic_counts_base = from_numpy(packed.basic_counts, dev)
    basic_vecs = unique_card_vecs[:5].unsqueeze(0).expand(b_size, 5, -1)
    nb_vecs = unique_card_vecs[cand_idx_base]

    # 1. Shared Stage 2 basic-land CE (identical across all 4 rungs!)
    basic_logits = model.forward_stage2_basics(
        basic_vecs, nb_vecs, nb_valid_base, in_deck_nb_base
    )
    bas_np = packed.basic_counts.astype(np.float32)
    bas_sum = np.maximum(bas_np.sum(axis=1, keepdims=True), 1.0)
    bas_tgt = from_numpy(bas_np / bas_sum, dev)
    bas_log_p = F.log_softmax(basic_logits, dim=-1)
    per_deck_bas_ce = -(bas_tgt * bas_log_p.clamp(min=-30.0)).sum(dim=-1)
    stage2_ce = (per_deck_bas_ce * w_deck_t).sum() / w_deck_t.sum().clamp(min=1e-6)

    # 2. Plan-mode specific representation & loss
    stats: dict[str, float] = {}
    plan_loss = unique_card_vecs.sum() * 0.0
    plan_mask: Tensor | None = None
    profile_cond: Tensor | None = None
    profile_target_t: Tensor | None = None
    z_cond: Tensor | None = None
    mu_q_target: Tensor | None = None

    if cfg.plan_mode == "26way":
        assert model.color_plan_head is not None
        target_plans = np.asarray(
            [infer_deck_color_plan(info, spec) for info, spec in pairs], dtype=np.int64
        )
        target_plans_t = from_numpy(target_plans, dev)
        plan_logits = model.color_plan_head.forward_plan(
            nb_vecs, nb_valid_base, pool_caps_base
        )
        per_deck_plan_ce = F.cross_entropy(plan_logits, target_plans_t, reduction="none")
        plan_loss = (per_deck_plan_ce * w_deck_t).sum() / w_deck_t.sum().clamp(min=1e-6)
        plan_mask = model.color_plan_head.plan_masks[target_plans_t]
        stats["distill/plan_acc"] = float(
            (plan_logits.argmax(dim=-1) == target_plans_t).float().mean().item()
        )
        stats["distill/plan_loss"] = float(plan_loss.detach().item())

    elif cfg.plan_mode == "circular_profile":
        assert model.profile_head is not None
        prof_np = np.stack(
            [infer_deck_macro_profile(info, spec) for info, spec in pairs], axis=0
        )
        profile_target_t = from_numpy(prof_np, dev)
        init_raw, init_prof = model.profile_head.forward_pool_profile(
            nb_vecs, nb_valid_base, pool_caps_base
        )
        p0_loss, p0_l1 = MacroProfileHead.profile_loss(
            init_raw, profile_target_t, w_deck_t
        )
        plan_loss = p0_loss
        # 25% of batch uses predicted init_prof (detached) to close train-test gap.
        use_pred = from_numpy((rng.random(b_size) < 0.25), dev)
        profile_cond = torch.where(
            use_pred[:, None], init_prof.detach(), profile_target_t
        )
        stats["distill/plan_loss"] = float(p0_loss.detach().item())
        stats["distill/profile_l1"] = p0_l1
        stats["distill/plan_acc"] = max(0.0, 1.0 - p0_l1)

    elif cfg.plan_mode == "circular_latent_z":
        assert model.latent_plan is not None
        mu_q, logvar_q = model.latent_plan.encode_posterior(
            basic_vecs,
            basic_counts_base,
            nb_vecs,
            nb_valid_base,
            in_deck_nb_base,
            pool_caps_base,
        )
        z_post = model.latent_plan.sample_reparam(mu_q, logvar_q)
        mix_logits, mu_p, logvar_p = model.latent_plan.encode_prior(
            nb_vecs, nb_valid_base, pool_caps_base
        )
        kl_free, prior_loss, z_prior_best, z_stats = model.latent_plan.compute_cvae_losses(
            mu_q,
            logvar_q,
            z_post,
            mix_logits,
            mu_p,
            logvar_p,
            w_deck_t,
            free_bits=cfg.latent_free_bits,
            prior_nll_weight=cfg.latent_prior_nll_weight,
            targets=pairs,
        )
        kl_beta = cfg.latent_kl_beta if kl_beta_override is None else kl_beta_override
        z_recon = model.latent_plan.bottleneck_recon_loss(
            basic_vecs,
            bas_tgt,
            nb_vecs,
            nb_valid_base,
            in_deck_nb_base,
            z_post,
            w_deck_t,
        )
        plan_loss = (
            z_recon
            + kl_beta * kl_free
            + prior_loss
        )
        use_prior = from_numpy((rng.random(b_size) < cfg.latent_prior_cond_prob), dev)
        z_cond = torch.where(use_prior[:, None], z_prior_best.detach(), z_post)
        mu_q_target = mu_q.detach()
        stats.update(z_stats)
        stats["distill/z_kl_beta"] = kl_beta
        stats["distill/z_recon"] = float(z_recon.detach().item())
        stats["distill/plan_loss"] = float(plan_loss.detach().item())
        stats["distill/plan_acc"] = z_stats["distill/z_active_dims"] / max(
            float(cfg.latent_dim), 1.0
        )

    else:
        # Rung 3: circular_no_plan (ZERO plan loss!)
        stats["distill/plan_loss"] = 0.0
        stats["distill/plan_acc"] = 0.0

    # 3. Target nonbasic count prediction CE
    nb_count_logits = model.forward_nb_count(
        nb_vecs,
        nb_valid_base,
        pool_caps_base,
        plan_mask=plan_mask,
        profile=profile_cond,
        z_plan=z_cond,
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

    # 4. Masked-set diffusion denoising loss (with early symmetry-breaking & self-conditioning)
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
        in_pos = np.flatnonzero(slots.slot_valid[b] & (slots.slot_in_deck[b] == 1))
        n_val = len(valid_pos)
        n_nb = specs[b].num_nonbasics
        for k_rep in range(prefixes_per_deck):
            st = np.where(
                slots.slot_valid[b], slots.slot_in_deck[b], MDLM_STATE_SIDEBOARD
            )
            if k_rep == 0:
                # Full mask (t=1.0): covers step 0 cold start.
                masked_pos = valid_pos
            elif (
                k_rep == 1
                and cfg.uses_live_mana
                and len(in_pos) >= 2
                and (cfg.plan_mode == "circular_no_plan" or rng.random() < 0.5)
            ):
                # Early symmetry-breaking prefix: 1..4 committed IN_DECK cards, all else MASK!
                # Matches Rung 3's 1-by-1 early unmasking and early circular live-mana steps exactly.
                k_unmask = int(
                    rng.integers(
                        1, min(max(cfg.early_one_by_one_steps, 4), len(in_pos)) + 1
                    )
                )
                keep_in = set(
                    rng.choice(in_pos, size=k_unmask, replace=False).tolist()
                )
                st[valid_pos] = MDLM_STATE_MASK
                for pos in keep_in:
                    st[pos] = MDLM_STATE_IN_DECK
                masked_pos = np.asarray(
                    [p for p in valid_pos.tolist() if p not in keep_in], dtype=np.int64
                )
            else:
                t_rate = float(rng.uniform(0.08, 0.96 if cfg.uses_live_mana else 1.0))
                mask_draw = rng.random(n_val) < t_rate
                if not bool(np.any(mask_draw)) and n_val > 0:
                    mask_draw[int(rng.integers(0, n_val))] = True
                masked_pos = valid_pos[mask_draw]
                st[masked_pos] = MDLM_STATE_MASK

            m_pool_idx[row] = b
            m_states[row] = st
            m_targets[row] = slots.slot_in_deck[b].astype(np.float32)
            m_masked[row, masked_pos] = True
            m_target_sizes[row] = n_nb
            m_rates[row] = float(len(masked_pos) / max(n_val, 1))
            m_row_w[row] = float(w_arr[b] / max(m_rates[row], 0.25))
            row += 1

    pool_idx_t = from_numpy(m_pool_idx, dev)
    slot_u_t = from_numpy(slots.slot_unique_idx, dev)[pool_idx_t]
    slot_vecs_m = unique_card_vecs[slot_u_t]
    slot_valid_m = from_numpy(slots.slot_valid, dev)[pool_idx_t]
    slot_ranks_m = from_numpy(slots.slot_copy_rank, dev)[pool_idx_t]
    states_m = from_numpy(m_states, dev)
    target_sizes_m = from_numpy(m_target_sizes, dev)
    rates_m = from_numpy(m_rates, dev)
    basic_vecs_m = unique_card_vecs[:5].unsqueeze(0).expand(total_m, 5, -1)

    plan_mask_m = plan_mask[pool_idx_t] if plan_mask is not None else None
    profile_m = profile_cond[pool_idx_t] if profile_cond is not None else None
    z_m = z_cond[pool_idx_t] if z_cond is not None else None

    # 50% self-conditioning on circular rungs (Rungs 1, 2, 3): run a fast no-grad pass
    # to produce realistic `prev_probs` (and revised plan) for circular Live Mana feedback!
    prev_probs_m: Tensor | None = None
    if cfg.uses_live_mana and cfg.self_cond_prob > 0.0 and rng.random() < cfg.self_cond_prob:
        with torch.no_grad():
            first_logits, first_aux = model.forward_mdlm_denoise(
                basic_vecs_m,
                slot_vecs_m,
                slot_valid_m,
                states_m,
                slot_ranks_m,
                target_sizes_m,
                rates_m,
                plan_mask=plan_mask_m,
                profile=profile_m,
                z_plan=z_m,
                prev_probs=None,
            )
            prev_probs_m = torch.sigmoid(first_logits).detach()
            if "revised_profile" in first_aux and profile_m is not None:
                profile_m = 0.5 * profile_m + 0.5 * first_aux["revised_profile"].detach()
            if "revised_z" in first_aux and z_m is not None:
                # Keep gradient flowing through z_m on the post-pass by blending with detached delta
                z_delta = (first_aux["revised_z"].detach() - z_m.detach()) * 0.5
                z_m = z_m + z_delta

    logits_m, aux_m = model.forward_mdlm_denoise(
        basic_vecs_m,
        slot_vecs_m,
        slot_valid_m,
        states_m,
        slot_ranks_m,
        target_sizes_m,
        rates_m,
        plan_mask=plan_mask_m,
        profile=profile_m,
        z_plan=z_m,
        prev_probs=prev_probs_m,
    )
    bce_all = F.binary_cross_entropy_with_logits(
        logits_m, from_numpy(m_targets, dev), reduction="none"
    )
    masked_f = from_numpy(m_masked, dev).float()
    per_row_bce = (bce_all * masked_f).sum(dim=-1) / masked_f.sum(dim=-1).clamp(min=1.0)
    row_w_t = from_numpy(m_row_w, dev)
    mdlm_bce = (per_row_bce * row_w_t).sum() / row_w_t.sum().clamp(min=1e-6)

    # Auxiliary circular revision losses (Rung 1 profile revision, Rung 2 z revision)
    revise_loss = unique_card_vecs.sum() * 0.0
    if (
        cfg.plan_mode == "circular_profile"
        and "revised_profile_logits" in aux_m
        and profile_target_t is not None
    ):
        rev_p_loss, rev_l1 = MacroProfileHead.profile_loss(
            aux_m["revised_profile_logits"], profile_target_t[pool_idx_t], row_w_t
        )
        revise_loss = 0.5 * rev_p_loss
        stats["distill/profile_rev_l1"] = rev_l1
    elif (
        cfg.plan_mode == "circular_latent_z"
        and "revised_z" in aux_m
        and mu_q_target is not None
    ):
        rev_z_loss = F.smooth_l1_loss(aux_m["revised_z"], mu_q_target[pool_idx_t])
        revise_loss = cfg.latent_revise_weight * rev_z_loss
        stats["distill/z_rev_loss"] = float(rev_z_loss.detach().item())

    plan_weight = (
        cfg.plan_loss_weight
        if cfg.plan_mode in ("26way", "circular_profile")
        else (1.0 if cfg.plan_mode == "circular_latent_z" else 0.0)
    )
    total = (
        mdlm_bce
        + cfg.nb_count_loss_weight * nb_count_ce
        + plan_weight * plan_loss
        + revise_loss
        + cfg.basic_loss_weight * stage2_ce
    )
    stats.update(
        {
            "distill/stage1_ce": float(mdlm_bce.detach().item()),
            "distill/nb_count_ce": float(nb_count_ce.detach().item()),
            "distill/stage2_basic_ce": float(stage2_ce.detach().item()),
            "distill/total": float(total.detach().item()),
        }
    )
    return total, stats


def v_deck_loss(
    model: CircularMdlmDeckBuilder,
    unique_card_vecs: Tensor,
    packed: PackedDeckBatch,
    outcomes: Tensor,
    pool_group_ids: np.ndarray,
    *,
    rank_margin_min: float = 0.15,
) -> tuple[Tensor, dict[str, float]]:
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
    model: CircularMdlmDeckBuilder,
    z_decks: Tensor,
    viewer_deck_idx: Tensor,
    opp_deck_idx: Tensor,
    turn_buckets: Tensor,
    target_boards: Tensor,
) -> tuple[Tensor, dict[str, float]]:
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
# Test-time Refinement: Multi-Card Re-Masking (+ Multi-z for Rung 2)


@torch.no_grad()
def _score_candidates_with_denoiser(
    model: CircularMdlmDeckBuilder,
    unique_vecs: Tensor,
    unique_map: Mapping[int, int],
    pairs: Sequence[tuple[PoolBuildInfo, DeckSpec]],
) -> np.ndarray:
    """Score candidate decks by circular MDLM denoiser pseudo-log-likelihood (for BC-only refinement)."""
    if not pairs:
        return np.zeros(0, dtype=np.float32)
    dev = unique_vecs.device
    out_scores: list[np.ndarray] = []
    chunk = 64
    for start in range(0, len(pairs), chunk):
        sub = pairs[start : start + chunk]
        b_size = len(sub)
        packed = pack_deck_specs(sub)
        remap = np.asarray(
            [unique_map[cid] for cid in packed.unique_def_ids], dtype=np.int64
        )
        cand_idx = remap[packed.cand_unique_idx]
        basic_vecs = unique_vecs[:5].unsqueeze(0).expand(b_size, 5, -1)
        nb_vecs = unique_vecs[from_numpy(cand_idx, dev)]
        nb_valid_t = from_numpy(packed.nb_valid, dev)
        pool_caps_t = from_numpy(packed.pool_caps, dev)

        plan_mask, profile, z_plan = _sample_initial_plan(
            model,
            nb_vecs,
            nb_valid_t,
            pool_caps_t,
            greedy=True,
            temperature=1.0,
            generator=None,
        )
        if model.config.plan_mode == "circular_latent_z" and model.latent_plan is not None:
            # Evaluate under posterior mean anchored to the candidate's own deck plan!
            mu_q, _ = model.latent_plan.encode_posterior(
                basic_vecs,
                from_numpy(packed.basic_counts, dev),
                nb_vecs,
                nb_valid_t,
                from_numpy(packed.in_deck_nb, dev),
                pool_caps_t,
            )
            z_plan = mu_q

        infos = [info for info, _ in sub]
        specs = [spec for _, spec in sub]
        slots = pack_mdlm_slots(infos, cand_idx, specs=specs)
        slot_vecs = unique_vecs[from_numpy(slots.slot_unique_idx, dev)]
        slot_valid_t = from_numpy(slots.slot_valid, dev)
        slot_ranks_t = from_numpy(slots.slot_copy_rank, dev)
        states_t = from_numpy(
            np.where(slots.slot_valid, slots.slot_in_deck, MDLM_STATE_SIDEBOARD).astype(
                np.int64
            ),
            dev,
        )
        target_nb_t = from_numpy(
            np.asarray([sp.num_nonbasics for sp in specs], dtype=np.int64), dev
        )
        low_t = torch.full((b_size,), 0.15, device=dev, dtype=torch.float32)

        logits, _ = model.forward_mdlm_denoise(
            basic_vecs,
            slot_vecs,
            slot_valid_t,
            states_t,
            slot_ranks_t,
            target_nb_t,
            low_t,
            plan_mask=plan_mask,
            profile=profile,
            z_plan=z_plan,
        )
        tgt_t = from_numpy(slots.slot_in_deck.astype(np.float32), dev)
        bce = F.binary_cross_entropy_with_logits(logits, tgt_t, reduction="none")
        valid_f = slot_valid_t.float()
        # Higher = better self-consistent log-likelihood under the trained circular MDLM.
        ll = -(bce * valid_f).sum(dim=-1) / valid_f.sum(dim=-1).clamp(min=1.0)
        out_scores.append(to_numpy(ll))
    return np.concatenate(out_scores, axis=0)


@torch.no_grad()
def circular_mdlm_remask_proposals(
    model: CircularMdlmDeckBuilder,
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
    """Generate `num_proposals` multi-card re-masked edits guided by circular MDLM uncertainty."""
    dev = unique_vecs.device
    cfg = model.config
    m_nb = len(info.nonbasic_def_ids)
    cand_idx = np.asarray(
        [[unique_map[cid] for cid in info.nonbasic_def_ids]], dtype=np.int64
    )
    nb_valid = np.ones((1, m_nb), dtype=bool)
    pool_caps = np.asarray([info.nonbasic_caps], dtype=np.int64)
    basic_vecs_1 = unique_vecs[:5].unsqueeze(0)
    nb_vecs_1 = unique_vecs[from_numpy(cand_idx, dev)]
    nb_valid_1 = from_numpy(nb_valid, dev)
    pool_caps_1 = from_numpy(pool_caps, dev)

    plan_mask_1, profile_1, z_plan_1 = _sample_initial_plan(
        model,
        nb_vecs_1,
        nb_valid_1,
        pool_caps_1,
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

    slot_vecs_1 = unique_vecs[from_numpy(slots.slot_unique_idx, dev)]
    slot_valid_1 = from_numpy(slots.slot_valid, dev)
    slot_ranks_1 = from_numpy(slots.slot_copy_rank, dev)
    cur_states_1 = np.where(
        slots.slot_valid[0], slots.slot_in_deck[0], MDLM_STATE_SIDEBOARD
    ).astype(np.int64)[None, :]
    logits_1, aux_1 = model.forward_mdlm_denoise(
        basic_vecs_1,
        slot_vecs_1,
        slot_valid_1,
        from_numpy(cur_states_1, dev),
        slot_ranks_1,
        from_numpy(np.asarray([current_spec.num_nonbasics], dtype=np.int64), dev),
        from_numpy(np.asarray([0.15], dtype=np.float32), dev),
        plan_mask=plan_mask_1,
        profile=profile_1,
        z_plan=z_plan_1,
    )
    probs_1 = to_numpy(torch.sigmoid(logits_1))[0]
    if "revised_profile" in aux_1 and profile_1 is not None:
        profile_1 = aux_1["revised_profile"].detach()
    if "revised_z" in aux_1 and z_plan_1 is not None:
        z_plan_1 = aux_1["revised_z"].detach()

    disagree = np.abs(probs_1 - slots.slot_in_deck[0].astype(np.float32))
    borderline = (1.0 - 2.0 * np.abs(probs_1 - 0.5)) + 0.5 * disagree
    weights = np.maximum(borderline[valid_pos], 0.05)
    weights = weights / weights.sum()

    init_states = np.repeat(cur_states_1, num_proposals, axis=0)
    target_nb = np.full(num_proposals, current_spec.num_nonbasics, dtype=np.int64)
    eff_max = min(cfg.max_nonbasics, info.total_nonbasics, cfg.target_deck_size - 1)
    eff_min = min(cfg.min_nonbasics, eff_max)

    for p in range(num_proposals):
        k_remask = min(int(rng.choice([4, 6, 8, 10])), n_val)
        if p % 3 == 0:
            chosen = rng.choice(valid_pos, size=k_remask, replace=False)
        else:
            chosen = rng.choice(valid_pos, size=k_remask, replace=False, p=weights)
        init_states[p, chosen] = MDLM_STATE_MASK
        if p % 3 == 1:
            delta = int(rng.choice([-1, 0, 1]))
            target_nb[p] = int(
                np.clip(current_spec.num_nonbasics + delta, eff_min, eff_max)
            )

    slot_vecs_b = slot_vecs_1.expand(num_proposals, l_len, -1)
    slot_valid_b = slot_valid_1.expand(num_proposals, l_len)
    slot_ranks_b = slot_ranks_1.expand(num_proposals, l_len)
    basic_vecs_b = basic_vecs_1.expand(num_proposals, 5, -1)
    plan_mask_b = (
        plan_mask_1.expand(num_proposals, 5) if plan_mask_1 is not None else None
    )
    profile_b = (
        profile_1.expand(num_proposals, MACRO_PROFILE_DIM)
        if profile_1 is not None
        else None
    )
    z_plan_b: Tensor | None = None
    if z_plan_1 is not None:
        # For Rung 2, mix revised z with fresh samples from the MoG pool prior!
        assert model.latent_plan is not None
        z_plan_b = z_plan_1.expand(num_proposals, cfg.latent_dim).clone()
        mix_l, mu_p, lv_p = model.latent_plan.encode_prior(
            nb_vecs_1, nb_valid_1, pool_caps_1
        )
        for k_mode in range(min(cfg.prior_modes, num_proposals // 2)):
            z_plan_b[k_mode] = mu_p[0, k_mode]
            # Full re-mask when exploring an alternative prior mode!
            init_states[k_mode, valid_pos] = MDLM_STATE_MASK

    slot_valid_np_b = np.repeat(slots.slot_valid, num_proposals, axis=0)
    final_in, _, _, _ = _circular_mdlm_unmask(
        model,
        basic_vecs_b,
        slot_vecs_b,
        slot_valid_b,
        slot_ranks_b,
        init_states,
        slot_valid_np_b,
        target_nb,
        plan_mask=plan_mask_b,
        profile=profile_b,
        z_plan=z_plan_b,
        parallel_steps=4,
        early_one_by_one_steps=0,
        greedy=False,
        temperature=temperature,
        generator=generator,
    )
    in_nb_mat = np.zeros((num_proposals, m_nb), dtype=np.int64)
    for p in range(num_proposals):
        for pos in valid_pos.tolist():
            if int(final_in[p, pos]) == 1:
                in_nb_mat[p, int(slots.slot_nb_idx[0, pos])] += 1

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
def refine_circular_mdlm_decks(
    model: CircularMdlmDeckBuilder,
    card_encoder: CardRulesEncoder,
    pool_infos: Sequence[PoolBuildInfo],
    initial_specs: Sequence[DeckSpec],
    *,
    rounds: int = 3,
    neighbors_per_round: int = 12,
    score_mode: Literal["denoiser", "v_deck"] = "denoiser",
    seed: int = 0,
) -> tuple[list[DeckSpec], list[Any]]:
    """Multi-card re-mask refinement (plus multi-`z` mode exploration for Rung 2).

    Use `score_mode="denoiser"` for Phase A BC-only checkpoints (where `V_deck` is
    untrained) and `score_mode="v_deck"` for Phase B ExIt checkpoints.
    """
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
    for _ in range(rounds):
        cand_pairs: list[tuple[PoolBuildInfo, DeckSpec]] = []
        slices: list[tuple[int, int]] = []
        for info, cur in zip(pool_infos, best_specs, strict=True):
            start = len(cand_pairs)
            cand_pairs.append((info, cur))
            props = circular_mdlm_remask_proposals(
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

        if score_mode == "v_deck":
            packed = pack_deck_specs(cand_pairs)
            remap = np.asarray(
                [unique_map[cid] for cid in packed.unique_def_ids], dtype=np.int64
            )
            remapped_idx = remap[packed.cand_unique_idx]
            scores_list: list[np.ndarray] = []
            for s in range(0, len(cand_pairs), 128):
                e = min(s + 128, len(cand_pairs))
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
        else:
            all_scores = _score_candidates_with_denoiser(
                model, unique_vecs, unique_map, cand_pairs
            )

        for p_idx, (start, end) in enumerate(slices):
            best_local = int(np.argmax(all_scores[start:end]))
            best_specs[p_idx] = cand_pairs[start + best_local][1]

    decks = [
        deck_spec_to_deck(info, spec, verify=True)
        for info, spec in zip(pool_infos, best_specs, strict=True)
    ]
    return best_specs, decks


# ---------------------------------------------------------------------------
# Rung 2 Diagnostic: Does z_deck naturally discover WUBRG + curve + types?


@torch.no_grad()
def evaluate_latent_z_diagnostics(
    model: CircularMdlmDeckBuilder,
    card_encoder: CardRulesEncoder,
    pairs: Sequence[tuple[PoolBuildInfo, DeckSpec]],
    *,
    batch_size: int = 32,
) -> dict[str, float]:
    """Compute held-out `z_deck` posterior active dims, KL, and ridge linear-probe `R^2` vs colors/lands/curve/types."""
    if model.config.plan_mode != "circular_latent_z" or model.latent_plan is None or not pairs:
        return {}
    was_m = model.training
    was_e = card_encoder.training
    model.eval()
    card_encoder.eval()
    dev = card_encoder.device
    mus: list[np.ndarray] = []
    profiles: list[np.ndarray] = []
    kls: list[float] = []
    try:
        for start in range(0, len(pairs), batch_size):
            chunk = pairs[start : start + batch_size]
            packed = pack_deck_specs(chunk)
            u_vecs = card_encoder.encode_definitions(packed.unique_def_ids, perm_id=0)
            b_size = len(chunk)
            basic_vecs = u_vecs[:5].unsqueeze(0).expand(b_size, 5, -1)
            nb_vecs = u_vecs[from_numpy(packed.cand_unique_idx, dev)]
            nb_valid = from_numpy(packed.nb_valid, dev)
            in_deck_nb = from_numpy(packed.in_deck_nb, dev)
            pool_caps = from_numpy(packed.pool_caps, dev)
            basic_counts = from_numpy(packed.basic_counts, dev)

            mu_q, lv_q = model.latent_plan.encode_posterior(
                basic_vecs, basic_counts, nb_vecs, nb_valid, in_deck_nb, pool_caps
            )
            mix_l, mu_p, lv_p = model.latent_plan.encode_prior(
                nb_vecs, nb_valid, pool_caps
            )
            _, _, _, z_stats = model.latent_plan.compute_cvae_losses(
                mu_q,
                lv_q,
                mu_q,
                mix_l,
                mu_p,
                lv_p,
                torch.ones(b_size, device=dev, dtype=torch.float32),
                free_bits=model.config.latent_free_bits,
            )
            kls.append(z_stats["distill/z_kl"])
            mus.append(to_numpy(mu_q))
            for info, spec in chunk:
                profiles.append(infer_deck_macro_profile(info, spec))

        z_mat = np.concatenate(mus, axis=0)
        p_mat = np.stack(profiles, axis=0)
        probe = linear_probe_latent_z(z_mat, p_mat)
        probe["z_probe/heldout_kl"] = float(np.mean(kls)) if kls else 0.0
        probe["z_probe/decks"] = float(len(z_mat))
        return probe
    finally:
        if was_m:
            model.train()
        if was_e:
            card_encoder.train()


# ---------------------------------------------------------------------------
# Checkpoint persistence


def save_circular_builder(
    path: Path,
    builder: CircularMdlmDeckBuilder,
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
        "format": CIRCULAR_BUILDER_FORMAT,
        "builder_config": builder.config.model_dump_json(),
        "card_input_dim": str(builder.card_input_dim),
        "policy_config": json.dumps(asdict(policy_config)),
    }
    if extra_meta:
        metadata.update({str(k): str(v) for k, v in extra_meta.items()})
    path.parent.mkdir(parents=True, exist_ok=True)
    with atomic_output(path) as output:
        output.write(encode_safetensors(arrays, metadata))


def load_circular_builder(
    path: Path,
    *,
    device: str | torch.device = "cpu",
) -> tuple[CircularMdlmDeckBuilder, CardRulesEncoder, dict[str, str]]:
    arrays, meta = read_safetensors(path)
    if meta.get("format") != CIRCULAR_BUILDER_FORMAT:
        raise ValueError(
            f"unsupported circular deck builder format: {meta.get('format')!r}"
        )
    cfg = CircularMdlmConfig.model_validate_json(meta["builder_config"])
    card_input_dim = int(meta["card_input_dim"])
    p_cfg = PolicyConfig(**json.loads(meta["policy_config"]))
    dev = torch.device(device)

    builder = CircularMdlmDeckBuilder(cfg, card_input_dim=card_input_dim).to(dev)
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
# Zero-shot representation probes (unseen DFT E0 & role clustering)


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
