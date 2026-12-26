"""Purely-learned 5! WUBRG InfoNCE bottleneck card encoder and hybrid E0 hypothesizer.

Internal exploratory module (off `PUBLIC_MODULES`):
- `WubrgCardBatch` holds a precomputed on-device `CardBatch` plus token offsets
  for O(1) on-device `5! = 120` WUBRG color permutations of `CatalogTokens`.
- `CardInfoNceEncoder` maps `CatalogTokens -> e_c in R^d` (`d=32` or `d=64`)
  through rotary QK-RMSNorm SwiGLU `ProgramBlock`s (either from scratch or
  initialized from a Scene `BoardEncoder`), with zero card-ID embeddings and
  zero hand-crafted `deck_stats` / mana regexes.
- `CardInfoNceSystem` trains `CardInfoNceEncoder` strictly via masked-deck
  contrastive InfoNCE / cross-entropy directly over the format's full legal
  card file (no VICReg), passing only bottleneck vectors `e_c` to the revealed
  deck context encoder.
- `ExternalCardDeckHypothesizer` plugs frozen card representations, regularized
  low-rank RL projections (`PCA-16 + dropout`), or two-branch hybrids
  (`21D + PCA-12 + LN + dropout`, `21D + Linear(384->12) + LN + dropout`) into
  `OpponentDeckHypothesizer` without modifying its public contract or keys.
"""

from __future__ import annotations

from collections.abc import Mapping, Sequence
from dataclasses import dataclass
import json
import math
from pathlib import Path
from typing import Literal

import numpy as np
from pydantic import Field
import torch
from torch import Tensor, nn
from torch.nn import functional as F

from manabot.backends.torch.arrays import from_numpy, to_numpy
from manabot.backends.torch.checkpoint import restore_policy
from manabot.backends.torch.deck_hypothesis import (
    MEMBER_DROPOUT,
    OpponentDeckHypothesizer,
)
from manabot.backends.torch.deck_hypothesis_fit import DeckHypothesisTrainer
from manabot.backends.torch.policy import (
    BoardEncoder,
    ProgramBlock,
    layer_init,
    qk_rms_norm,
)
from manabot.belief.card_repr_probes import (
    WubrgTokenSymmetry,
    wubrg_token_symmetry,
)
from manabot.belief.deck_belief import Format, FormatCards, format_cards
from manabot.belief.deck_data import DeckExample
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
from manabot.policy.checkpoint import (
    decode_safetensors,
    encode_safetensors,
    read_metadata,
    read_policy_checkpoint,
)
from manabot.policy.config import Backbone, PolicyConfig
from manabot.policy.input import (
    CardBatch,
    JaggedPrograms,
    ProgramCatalog,
    ProgramTable,
    prepare_card_batch,
    program_catalog,
)

INFONCE_ENCODER_FORMAT = "card-repr-infonce/v1"


class InfoNceConfig(StrictModel):
    """Architecture and objective settings for `5!` WUBRG legal-card-file InfoNCE."""

    width: int = Field(default=256, gt=0)
    heads: int = Field(default=4, gt=0)
    program_depth: int = Field(default=4, gt=0)
    bottleneck_dim: int = Field(default=32, gt=0)
    backbone: Backbone = "rmsnorm_swiglu"
    ctx_width: int = Field(default=128, gt=0)
    ctx_heads: int = Field(default=4, gt=0)
    ctx_depth: int = Field(default=2, gt=0)
    mask_min_frac: float = Field(default=0.25, gt=0.0, lt=1.0)
    mask_max_frac: float = Field(default=0.55, gt=0.0, lt=1.0)
    wubrg_symmetry: bool = True
    rl_init: bool = False
    init_logit_scale: float = Field(default=10.0, gt=0.0)
    max_logit_scale: float = Field(default=30.0, gt=0.0)

    def validate_heads(self) -> None:
        validate_training_head_width(self.width, self.heads)
        validate_training_head_width(self.ctx_width, self.ctx_heads)

    def program_policy_config(self) -> PolicyConfig:
        self.validate_heads()
        return PolicyConfig(
            width=self.width,
            heads=self.heads,
            depth=1,
            encoder="transformer",
            program_depth=self.program_depth,
            backbone=self.backbone,
        )


# ---------------------------------------------------------------------------
# On-device 5! WUBRG-permutable CatalogTokens card batch


@dataclass(frozen=True, slots=True)
class WubrgCardBatch:
    """Precomputed on-device `CardBatch` + token offsets for `5!` WUBRG permutations."""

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
            word_remap=from_numpy(sym.word_remap, device),
            inv_perms=from_numpy(sym.inv_perms, device),
        )

    def permuted(self, perm_id: int) -> CardBatch[Tensor]:
        """Return a `CardBatch` with exact WUBRG permutation `perm_id` applied."""
        if perm_id == 0:
            return self.batch
        prog = self.batch.programs
        new_words = self.word_remap[perm_id][prog.words]
        new_numbers = prog.numbers
        if self.array_starts.numel() > 0:
            new_numbers = prog.numbers.clone()
            inv = self.inv_perms[perm_id]
            offsets = torch.arange(5, device=prog.numbers.device, dtype=torch.long)
            dst = self.array_starts[:, None] + offsets[None, :]
            src = self.array_starts[:, None] + inv[None, :]
            new_numbers[dst] = prog.numbers[src]
        new_prog = ProgramTable(
            words=new_words,
            numbers=new_numbers,
            schedule=prog.schedule,
            pool_tokens=prog.pool_tokens,
            pool_offsets=prog.pool_offsets,
            divisor=prog.divisor,
            card_definitions=prog.card_definitions,
            card_rows=prog.card_rows,
            card_batch=prog.card_batch,
        )
        return CardBatch(
            programs=new_prog,
            program_rows=self.batch.program_rows,
            card_slots=self.batch.card_slots,
        )


# ---------------------------------------------------------------------------
# Purely-learned CatalogTokens -> d bottleneck encoder


def pool_program_tokens(table: ProgramTable[Tensor], states: Tensor) -> Tensor:
    """Mean-pool encoded token states into one vector per program row."""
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


class CardInfoNceEncoder(nn.Module):
    """Purely-learned `CatalogTokens -> e_c in R^d` encoder with tight bottleneck."""

    def __init__(
        self,
        config: InfoNceConfig,
        *,
        catalog: ProgramCatalog | None = None,
    ) -> None:
        super().__init__()
        config.validate_heads()
        self.config = config
        self.catalog = program_catalog() if catalog is None else catalog
        policy_cfg = config.program_policy_config()
        width = config.width
        head_width = width // config.heads

        self.words = nn.Embedding(len(self.catalog.words), width)
        self.number = nn.Linear(1, width, bias=False)
        self.transformer = nn.ModuleList(
            ProgramBlock(policy_cfg) for _ in range(config.program_depth)
        )
        self.program_norm: nn.Module = (
            nn.RMSNorm(width, eps=1e-5)
            if config.backbone == "rmsnorm_swiglu"
            else nn.LayerNorm(width)
        )
        self.register_buffer(
            "rope_frequencies",
            10000.0
            ** (-torch.arange(0, head_width, 2, dtype=torch.float32) / head_width),
            persistent=False,
        )

        # Compact bottleneck projection: forces set-invariant compression into R^d.
        self.bottleneck = nn.Sequential(
            nn.LayerNorm(width),
            layer_init(nn.Linear(width, config.bottleneck_dim)),
            nn.LayerNorm(config.bottleneck_dim),
        )

    def backbone_parameters(self) -> list[nn.Parameter]:
        return [
            *self.words.parameters(),
            *self.number.parameters(),
            *self.transformer.parameters(),
            *self.program_norm.parameters(),
        ]

    def head_parameters(self) -> list[nn.Parameter]:
        return list(self.bottleneck.parameters())

    def init_from_board_encoder(self, board: BoardEncoder) -> None:
        """Copy pretrained Scene `BoardEncoder` card-program weights into this trunk."""
        if (
            board.config.width != self.config.width
            or board.config.heads != self.config.heads
            or board.config.program_depth != self.config.program_depth
            or board.config.backbone != self.config.backbone
        ):
            raise ValueError(
                "BoardEncoder architecture does not match InfoNceConfig: "
                f"board=({board.config.width}, {board.config.heads}, "
                f"{board.config.program_depth}, {board.config.backbone}) vs "
                f"cfg=({self.config.width}, {self.config.heads}, "
                f"{self.config.program_depth}, {self.config.backbone})"
            )
        if board.program_norm is None:
            raise ValueError("BoardEncoder must use the transformer program encoder")
        self.words.load_state_dict(board.words.state_dict())
        self.number.load_state_dict(board.number.state_dict())
        self.transformer.load_state_dict(board.transformer.state_dict())
        self.program_norm.load_state_dict(board.program_norm.state_dict())

    def encode_card_batch(
        self, card_batch: CardBatch[Tensor], *, num_cards: int | None = None
    ) -> Tensor:
        """Encode a prepared `CardBatch` -> `[num_cards, bottleneck_dim]`."""
        table = card_batch.programs
        numbers = table.numbers.to(self.number.weight.dtype)
        tokens = self.words(table.words) + self.number(numbers.unsqueeze(-1))
        schedule = table.schedule
        if isinstance(schedule, JaggedPrograms):
            hidden = tokens[schedule.gather]
            angles = schedule.positions[:, None].float() * self.rope_frequencies
            cos = angles.cos()[:, None, :]
            sin = angles.sin()[:, None, :]
            mps_lengths = schedule.lengths if tokens.device.type == "mps" else ()
            max_len = max(schedule.lengths)
            for layer in self.transformer:
                hidden = layer(hidden, schedule.offsets, max_len, mps_lengths, cos, sin)
            hidden = self.program_norm(hidden).to(tokens.dtype)
            tokens = tokens.index_copy(0, schedule.gather, hidden)

        pooled = pool_program_tokens(table, tokens)
        n_cards = (
            num_cards
            if num_cards is not None
            else (
                int(card_batch.card_slots.max().item()) + 1
                if card_batch.card_slots.numel()
                else 0
            )
        )
        if n_cards == 0:
            return pooled.new_zeros((0, self.config.bottleneck_dim))
        cards = pooled.new_zeros((n_cards, self.config.width))
        cards = cards.index_add(
            0, card_batch.card_slots, pooled[card_batch.program_rows]
        )
        return self.bottleneck(cards)

    def encode_wubrg(self, wubrg_batch: WubrgCardBatch, perm_id: int = 0) -> Tensor:
        return self.encode_card_batch(
            wubrg_batch.permuted(perm_id), num_cards=len(wubrg_batch.definitions)
        )

    @torch.no_grad()
    def encode_definitions(
        self,
        definitions: Sequence[int],
        *,
        chunk_size: int = 512,
        perm_id: int = 0,
    ) -> np.ndarray:
        """Encode arbitrary `card_def_id`s into float32 `[N, bottleneck_dim]`."""
        was_training = self.training
        self.eval()
        device = self.words.weight.device
        defs = [int(d) for d in definitions]
        chunks: list[np.ndarray] = []
        try:
            for start in range(0, len(defs), chunk_size):
                slice_defs = defs[start : start + chunk_size]
                wb = WubrgCardBatch.prepare(slice_defs, self.catalog, device)
                emb = self.encode_wubrg(wb, perm_id=perm_id)
                chunks.append(to_numpy(emb.float()))
        finally:
            if was_training:
                self.train()
        return (
            np.concatenate(chunks, axis=0)
            if chunks
            else np.zeros((0, self.config.bottleneck_dim), dtype=np.float32)
        )


# ---------------------------------------------------------------------------
# Permutation-invariant revealed-deck context encoder & legal-card-file InfoNCE


class SetTransformerBlock(nn.Module):
    """Pre-norm QK-RMSNorm multi-head self-attention + GELU MLP block."""

    def __init__(self, width: int, heads: int, depth: int) -> None:
        super().__init__()
        validate_training_head_width(width, heads)
        gain = 1.0 / math.sqrt(2.0 * max(depth, 1))
        self.heads = heads
        self.head_dim = width // heads
        self.norm1 = nn.LayerNorm(width)
        self.qkv = nn.Linear(width, 3 * width)
        nn.init.xavier_uniform_(self.qkv.weight)
        nn.init.zeros_(self.qkv.bias)
        self.out = layer_init(nn.Linear(width, width), gain=gain)
        self.norm2 = nn.LayerNorm(width)
        self.mlp = nn.Sequential(
            layer_init(nn.Linear(width, 2 * width)),
            nn.GELU(),
            layer_init(nn.Linear(2 * width, width), gain=gain),
        )

    def forward(self, x: Tensor, valid_mask: Tensor) -> Tensor:
        b, seq_len, d = x.shape
        q, k, v = (
            self.qkv(self.norm1(x))
            .view(b, seq_len, 3, self.heads, self.head_dim)
            .unbind(dim=2)
        )
        q, k = qk_rms_norm(q, k, 1.3)
        q = q.transpose(1, 2)
        k = k.transpose(1, 2)
        v = v.transpose(1, 2)
        attn_mask = valid_mask[:, None, None, :]
        attn = F.scaled_dot_product_attention(q, k, v, attn_mask=attn_mask)
        x = x + self.out(attn.transpose(1, 2).reshape(b, seq_len, d))
        return x + self.mlp(self.norm2(x))


class MaskedDeckContextEncoder(nn.Module):
    """Encode revealed bottleneck card vectors `[B, L, d]` -> deck query `q [B, d]`."""

    def __init__(self, config: InfoNceConfig) -> None:
        super().__init__()
        w = config.ctx_width
        self.in_proj = nn.Sequential(
            layer_init(nn.Linear(config.bottleneck_dim + 3, w)),
            nn.GELU(),
            layer_init(nn.Linear(w, w)),
        )
        self.query_token = nn.Parameter(torch.randn(1, 1, w) * 0.02)
        self.blocks = nn.ModuleList(
            SetTransformerBlock(w, config.ctx_heads, config.ctx_depth)
            for _ in range(config.ctx_depth)
        )
        self.out_norm = nn.LayerNorm(w)
        self.out_proj = layer_init(nn.Linear(w, config.bottleneck_dim))

    def forward(
        self,
        file_embeddings: Tensor,  # [F, d]
        rev_idx: Tensor,  # int64 [B, L]
        rev_counts: Tensor,  # float32 [B, L]
        rev_valid: Tensor,  # bool [B, L]
        rev_total: Tensor,  # float32 [B]
    ) -> Tensor:
        b, seq_len = rev_idx.shape
        safe_idx = rev_idx.clamp_min(0)
        card_vecs = file_embeddings[safe_idx]
        scalars = torch.stack(
            (
                torch.log1p(rev_counts),
                rev_counts / 40.0,
                rev_total[:, None].expand(b, seq_len) / 40.0,
            ),
            dim=-1,
        ).to(card_vecs.dtype)
        card_tokens = self.in_proj(torch.cat((card_vecs, scalars), dim=-1))
        card_tokens = card_tokens * rev_valid[:, :, None].to(card_tokens.dtype)

        query = self.query_token.to(card_tokens.dtype).expand(b, 1, -1)
        x = torch.cat((query, card_tokens), dim=1)
        q_valid = torch.ones((b, 1), dtype=torch.bool, device=rev_valid.device)
        valid = torch.cat((q_valid, rev_valid), dim=1)

        for block in self.blocks:
            x = block(x, valid)
        return self.out_proj(self.out_norm(x[:, 0]))


@dataclass(frozen=True, slots=True)
class MaskedDeckBatch:
    rev_idx: np.ndarray  # int64 [B, L]
    rev_counts: np.ndarray  # float32 [B, L]
    rev_valid: np.ndarray  # bool [B, L]
    rev_total: np.ndarray  # float32 [B]
    target_counts: np.ndarray  # float32 [B, F]


@dataclass(frozen=True, slots=True)
class FormatDeckBank:
    """Precomputed legal card file and deck matrix for one pretraining set."""

    name: str
    cards: FormatCards
    wubrg_batch: WubrgCardBatch
    decks: np.ndarray  # int32 [N, F]
    basics_mask: Tensor  # bool [F]


def build_format_deck_bank(
    name: str,
    cards: FormatCards,
    examples: Sequence[DeckExample],
    catalog: ProgramCatalog,
    device: torch.device,
) -> FormatDeckBank:
    decks = np.stack([cards.counts(row.main) for row in examples], dtype=np.int32)
    wb = WubrgCardBatch.prepare([int(c) for c in cards.columns], catalog, device)
    basics = torch.as_tensor(cards.basics.copy(), dtype=torch.bool, device=device)
    return FormatDeckBank(
        name=name,
        cards=cards,
        wubrg_batch=wb,
        decks=decks,
        basics_mask=basics,
    )


def sample_masked_deck_batch(
    decks: np.ndarray,
    rng: np.random.Generator,
    *,
    batch_size: int,
    mask_min_frac: float = 0.25,
    mask_max_frac: float = 0.55,
) -> MaskedDeckBatch:
    """Sample `batch_size` decks and mask ~40% of each deck without replacement."""
    n_decks, num_cards = decks.shape
    chosen = rng.integers(0, n_decks, size=batch_size)
    rev_rows: list[tuple[np.ndarray, np.ndarray]] = []
    rev_total = np.zeros(batch_size, dtype=np.float32)
    targets = np.zeros((batch_size, num_cards), dtype=np.float32)
    max_unique = 1

    for row_i, deck_i in enumerate(chosen.tolist()):
        counts = decks[deck_i]
        nz = np.flatnonzero(counts)
        expanded = np.repeat(nz, counts[nz])
        total = len(expanded)
        if total < 2:
            rev_rows.append((nz[:1], np.ones(len(nz[:1]), dtype=np.float32)))
            rev_total[row_i] = float(len(nz[:1]))
            targets[row_i, nz] = counts[nz]
            continue
        frac = float(rng.uniform(mask_min_frac, mask_max_frac))
        n_mask = min(total - 1, max(1, int(round(total * frac))))
        perm = rng.permutation(expanded)
        masked = perm[:n_mask]
        revealed = perm[n_mask:]

        u_rev, c_rev = np.unique(revealed, return_counts=True)
        rev_rows.append((u_rev.astype(np.int64), c_rev.astype(np.float32)))
        rev_total[row_i] = float(len(revealed))
        max_unique = max(max_unique, len(u_rev))

        u_mask, c_mask = np.unique(masked, return_counts=True)
        targets[row_i, u_mask] = c_mask.astype(np.float32)

    rev_idx = np.zeros((batch_size, max_unique), dtype=np.int64)
    rev_counts = np.zeros((batch_size, max_unique), dtype=np.float32)
    rev_valid = np.zeros((batch_size, max_unique), dtype=bool)
    for row_i, (u_rev, c_rev) in enumerate(rev_rows):
        k = len(u_rev)
        rev_idx[row_i, :k] = u_rev
        rev_counts[row_i, :k] = c_rev
        rev_valid[row_i, :k] = True

    return MaskedDeckBatch(
        rev_idx=rev_idx,
        rev_counts=rev_counts,
        rev_valid=rev_valid,
        rev_total=rev_total,
        target_counts=targets,
    )


class CardInfoNceSystem(nn.Module):
    """Purely-learned `5!` WUBRG legal-card-file InfoNCE trainer (zero VICReg)."""

    def __init__(
        self,
        config: InfoNceConfig,
        *,
        catalog: ProgramCatalog | None = None,
    ) -> None:
        super().__init__()
        self.config = config
        self.encoder = CardInfoNceEncoder(config, catalog=catalog)
        self.context = MaskedDeckContextEncoder(config)
        self.log_logit_scale = nn.Parameter(
            torch.tensor(math.log(config.init_logit_scale), dtype=torch.float32)
        )

    def forward_loss(
        self,
        bank: FormatDeckBank,
        batch: MaskedDeckBatch,
        *,
        perm_id: int,
    ) -> tuple[Tensor, dict[str, float]]:
        """Compute legal-card-file InfoNCE loss over `bank` under WUBRG `perm_id`."""
        device = self.log_logit_scale.device
        file_emb = self.encoder.encode_wubrg(bank.wubrg_batch, perm_id=perm_id)

        rev_idx = from_numpy(batch.rev_idx, device)
        rev_counts = from_numpy(batch.rev_counts, device)
        rev_valid = from_numpy(batch.rev_valid, device)
        rev_total = from_numpy(batch.rev_total, device)
        targets = from_numpy(batch.target_counts, device)

        query = self.context(file_emb, rev_idx, rev_counts, rev_valid, rev_total)

        # Compute InfoNCE logits in float32 over the format's full legal card file.
        q_unit = F.normalize(query.float(), dim=-1)
        e_unit = F.normalize(file_emb.float(), dim=-1)
        scale = self.log_logit_scale.exp().clamp(1.0, self.config.max_logit_scale)
        logits = scale * (q_unit @ e_unit.T)
        log_probs = F.log_softmax(logits, dim=-1)

        total_masked = targets.sum(dim=-1, keepdim=True).clamp_min(1.0)
        target_probs = targets / total_masked
        per_deck_loss = -(target_probs * log_probs).sum(dim=-1)
        loss = per_deck_loss.mean()

        with torch.no_grad():
            nll = -log_probs
            basic_mask = bank.basics_mask[None, :].expand_as(targets)
            basic_counts = targets.masked_fill(~basic_mask, 0.0)
            nonbasic_counts = targets.masked_fill(basic_mask, 0.0)
            basic_den = basic_counts.sum().clamp_min(1.0)
            nonbasic_den = nonbasic_counts.sum().clamp_min(1.0)
            basic_loss = float((basic_counts * nll).sum().item() / basic_den.item())
            nonbasic_loss = float(
                (nonbasic_counts * nll).sum().item() / nonbasic_den.item()
            )
            k_top = min(10, logits.shape[1])
            top_idx = logits.topk(k_top, dim=-1).indices
            hit_counts = targets.gather(1, top_idx).sum(dim=-1)
            top10_recall = float((hit_counts / total_masked.squeeze(-1)).mean().item())

        metrics = {
            "infonce/loss": float(loss.detach().item()),
            "infonce/basic_loss": basic_loss,
            "infonce/nonbasic_loss": nonbasic_loss,
            "infonce/logit_scale": float(scale.detach().item()),
            "infonce/top10_recall": top10_recall,
        }
        return loss, metrics


# ---------------------------------------------------------------------------
# Checkpoint save/load & frozen RL Scene extraction


def save_infonce_encoder(
    encoder: CardInfoNceEncoder,
    path: Path,
    *,
    extra: Mapping[str, object] | None = None,
) -> Path:
    """Persist `CardInfoNceEncoder` weights and config in portable safetensors."""
    path.parent.mkdir(parents=True, exist_ok=True)
    arrays = {
        k: np.asarray(to_numpy(v.detach().float()), dtype=np.float32, order="C")
        for k, v in encoder.state_dict().items()
    }
    header = {
        "format": INFONCE_ENCODER_FORMAT,
        "config": encoder.config.model_dump_json(),
        "extra": json.dumps(dict(extra or {}), sort_keys=True),
    }
    with atomic_output(path) as handle:
        handle.write(encode_safetensors(arrays, header))
    return path


def load_infonce_encoder(
    path: Path,
    *,
    device: str | torch.device = "cpu",
    catalog: ProgramCatalog | None = None,
) -> tuple[CardInfoNceEncoder, dict[str, object]]:
    """Restore a saved `CardInfoNceEncoder` and its metadata."""
    arrays, header = decode_safetensors(path.read_bytes())
    if header.get("format") != INFONCE_ENCODER_FORMAT:
        raise ValueError(
            f"unexpected encoder checkpoint format: {header.get('format')}"
        )
    cfg = InfoNceConfig.model_validate_json(header["config"])
    encoder = CardInfoNceEncoder(cfg, catalog=catalog).to(device)
    state = {k: torch.from_numpy(v.copy()) for k, v in arrays.items()}
    encoder.load_state_dict(state, strict=True)
    encoder.eval()
    extra = json.loads(header.get("extra", "{}"))
    return encoder, extra


def load_rl_board_encoder(
    checkpoint_path: Path, *, device: str | torch.device = "cpu"
) -> BoardEncoder:
    """Load the `BoardEncoder` (`Policy` subclass) from a Scene policy checkpoint."""
    meta = read_metadata(checkpoint_path)
    ckpt = read_policy_checkpoint(checkpoint_path, meta)
    return restore_policy(ckpt).to(device).eval()


@torch.no_grad()
def extract_frozen_rl_card_embeddings(
    checkpoint_path: Path,
    definitions: Sequence[int],
    *,
    device: str | torch.device = "cpu",
    chunk_size: int = 512,
) -> np.ndarray:
    """Extract frozen `BoardEncoder.encode_card_rules` vectors `[N, width]`."""
    board = load_rl_board_encoder(checkpoint_path, device=device)
    defs = [int(d) for d in definitions]
    chunks = [
        to_numpy(board.encode_card_rules(tuple(defs[i : i + chunk_size])).float())
        for i in range(0, len(defs), chunk_size)
    ]
    return (
        np.concatenate(chunks, axis=0)
        if chunks
        else np.zeros((0, board.config.width), dtype=np.float32)
    )


# ---------------------------------------------------------------------------
# E0 / DFT External & Hybrid Card Hypothesizer


ProjectionMode = Literal["single", "hybrid_pca", "hybrid_linear"]


class ExternalCardDeckHypothesizer(OpponentDeckHypothesizer):
    """`OpponentDeckHypothesizer` driven by frozen single or hybrid card features.

    Modes:
    - `single`: `LayerNorm(D) -> Dropout(feat_dropout) -> Linear(D, sem_dim) -> GELU -> Linear(sem_dim, sem_dim)`.
    - `hybrid_pca`: Concatenates `LayerNorm(D_base)(base)` with regularized
      `Dropout(aux_dropout)(LayerNorm(D_aux)(aux))` -> `[D_base + D_aux]` ->
      `Linear -> GELU -> Linear(sem_dim)`.
    - `hybrid_linear`: Concatenates `LayerNorm(D_base)(base)` with trainable
      low-rank projection
      `Dropout(aux_dropout)(LayerNorm(aux_rank)(Linear(D_aux, aux_rank)(LayerNorm(D_aux)(aux))))`
      -> `[D_base + aux_rank]` -> `Linear -> GELU -> Linear(sem_dim)`.
    """

    def __init__(
        self,
        fmt: Format,
        external_embeddings: np.ndarray,
        *,
        aux_embeddings: np.ndarray | None = None,
        projection_mode: ProjectionMode = "single",
        aux_rank: int = 12,
        feat_dropout: float = 0.0,
        aux_dropout: float = 0.3,
        members: Sequence[MemberFormat] = (),
        member_dropout: float = MEMBER_DROPOUT,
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
            member_dropout=member_dropout,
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
        if ext.ndim != 2 or ext.shape[0] != self.num_cards:
            raise ValueError(
                f"external_embeddings must have shape ({self.num_cards}, D), got {ext.shape}"
            )
        # Freeze unused scratch GRU so card semantics come strictly from external tables.
        for param in self.card_encoder.parameters():
            param.requires_grad_(False)

        self.projection_mode: ProjectionMode = projection_mode
        self.ext_dim = int(ext.shape[1])
        self.register_buffer("external_embeddings", torch.from_numpy(ext.copy()))

        if projection_mode == "single":
            self.register_buffer("aux_embeddings", None)
            self.base_norm = nn.LayerNorm(self.ext_dim)
            self.base_drop = nn.Dropout(feat_dropout)
            self.aux_branch: nn.Module | None = None
            in_dim = self.ext_dim
        else:
            if aux_embeddings is None:
                raise ValueError(f"{projection_mode} requires aux_embeddings")
            aux = np.asarray(aux_embeddings, dtype=np.float32)
            if aux.ndim != 2 or aux.shape[0] != self.num_cards:
                raise ValueError(
                    f"aux_embeddings must have shape ({self.num_cards}, D), got {aux.shape}"
                )
            aux_dim = int(aux.shape[1])
            self.register_buffer("aux_embeddings", torch.from_numpy(aux.copy()))
            self.base_norm = nn.LayerNorm(self.ext_dim)
            self.base_drop = nn.Identity()
            if projection_mode == "hybrid_pca":
                self.aux_branch = nn.Sequential(
                    nn.LayerNorm(aux_dim),
                    nn.Dropout(aux_dropout),
                )
                in_dim = self.ext_dim + aux_dim
            elif projection_mode == "hybrid_linear":
                self.aux_branch = nn.Sequential(
                    nn.LayerNorm(aux_dim),
                    nn.Linear(aux_dim, aux_rank),
                    nn.LayerNorm(aux_rank),
                    nn.Dropout(aux_dropout),
                )
                in_dim = self.ext_dim + aux_rank
            else:
                raise ValueError(f"unknown projection_mode: {projection_mode}")

        self.ext_mlp = nn.Sequential(
            nn.Linear(in_dim, sem_dim),
            nn.GELU(),
            nn.Linear(sem_dim, sem_dim),
        )

    def semantic_embeddings(self) -> Tensor:
        base = self.base_drop(self.base_norm(self.external_embeddings))
        if self.aux_branch is not None:
            assert self.aux_embeddings is not None
            aux = self.aux_branch(self.aux_embeddings)
            fused = torch.cat((base, aux), dim=-1)
        else:
            fused = base
        return self.ext_mlp(fused)


def create_external_card_hypothesizer_trainer(
    config: DeckBeliefTraining,
    external_embeddings: np.ndarray,
    *,
    aux_embeddings: np.ndarray | None = None,
    projection_mode: ProjectionMode = "single",
    aux_rank: int = 12,
    feat_dropout: float = 0.0,
    aux_dropout: float = 0.3,
    seed: int,
    device: str = "cpu",
    fmt: Format | None = None,
    members: Sequence[MemberFormat] = (),
    member_dropout: float = MEMBER_DROPOUT,
    archetypes: ArchetypeSettings | None = None,
) -> DeckHypothesisTrainer:
    """Build a `DeckHypothesisTrainer` backed by `ExternalCardDeckHypothesizer`."""
    resolved_fmt = config.build_format() if fmt is None else fmt
    cards = format_cards(resolved_fmt)
    torch_device = torch.device(device)
    private_seed = int(seed + config.seed_offset)
    rng = np.random.default_rng(private_seed)

    devices = [torch_device] if torch_device.type == "cuda" else []
    with torch.random.fork_rng(devices=devices):
        torch.manual_seed(private_seed)
        model = ExternalCardDeckHypothesizer(
            resolved_fmt,
            external_embeddings,
            aux_embeddings=aux_embeddings,
            projection_mode=projection_mode,
            aux_rank=aux_rank,
            feat_dropout=feat_dropout,
            aux_dropout=aux_dropout,
            members=members,
            member_dropout=member_dropout,
            archetypes=archetypes,
            sem_dim=config.sem_dim,
            card_dim=config.card_dim,
            hidden_dim=config.hidden_dim,
            context_dim=config.context_dim,
            dropout=config.dropout,
            card_dropout=config.card_dropout,
            context_dropout=config.context_dropout,
        ).to(torch_device)

    trainable = [p for p in model.parameters() if p.requires_grad]
    optimizer = torch.optim.AdamW(
        trainable,
        lr=config.learning_rate,
        weight_decay=config.weight_decay,
    )
    return DeckHypothesisTrainer(
        config=config,
        fmt=resolved_fmt,
        cards=cards,
        model=model,
        optimizer=optimizer,
        buffer=DeckHypothesisBuffer(
            max_games=config.max_games_buffer,
            member_names=tuple(member.name for member in members),
        ),
        cursor=JournalCursor(),
        rng=rng,
        seed=private_seed,
        device=torch_device,
    )
