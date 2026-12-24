"""Card-JEPA (Deck-JEPA + Play-Dynamics JEPA) over native `CatalogTokens`.

Learns a card-rules encoder `f_theta(CatalogTokens) -> e_c` with zero card-ID
embeddings at inference so unseen cards encode cleanly on day 0. Shares the
exact `ProgramCatalog` and rotary QK-RMSNorm SwiGLU `ProgramBlock` primitives
used by `BoardEncoder.encode_card_rules`.

All classes and helpers here are internal (off `PUBLIC_MODULES`).
"""

from __future__ import annotations

from collections import Counter
from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from functools import cache
import json
from math import cos, pi, sqrt
from pathlib import Path
from typing import Any

import numpy as np
import torch
from torch import Tensor, nn
from torch.nn import functional as F

from manabot.backends.torch.arrays import device_of, from_numpy, to_numpy
from manabot.backends.torch.checkpoint import restore_policy
from manabot.backends.torch.policy import BoardEncoder, ProgramBlock, layer_init
from manabot.belief.card_features import card_slot_buckets, catalog_card_features
from manabot.infra.config import validate_training_head_width
from manabot.infra.files import atomic_output
from manabot.infra.identity import StrictModel
from manabot.policy.checkpoint import (
    encode_safetensors,
    read_metadata,
    read_policy_checkpoint,
    read_safetensors,
)
from manabot.policy.config import Backbone, PolicyConfig
from manabot.policy.input import (
    ProgramCatalog,
    prepare_card_batch,
    program_catalog,
)
from manabot.sim.heuristic import HeuristicPlayer
import managym
from managym.enums import ActionEnum, ZoneEnum

CARD_JEPA_FORMAT = "card-jepa-encoder/v1"
NUM_TARGET_SLOTS = 7  # 6 coarse card slots + all_nonbasic slice
BOARD_SCALAR_DIM = 12
PERM_FEAT_DIM = 6
MAX_BOARD_OBJECTS = 32
MAX_CONTEXT_CARDS = 28


class CardJepaConfig(StrictModel):
    """Architecture and objective settings for Card-JEPA pretraining."""

    width: int = 256
    heads: int = 4
    program_depth: int = 4
    mlp_mult: int = 4
    backbone: Backbone = "rmsnorm_swiglu"
    deck_depth: int = 2
    board_depth: int = 2
    ema_decay_start: float = 0.99
    ema_decay_end: float = 0.998
    var_weight: float = 0.25
    cov_weight: float = 0.04
    dyn_weight: float = 0.50

    def policy_config(self) -> PolicyConfig:
        validate_training_head_width(self.width, self.heads)
        return PolicyConfig(
            width=self.width,
            heads=self.heads,
            depth=1,
            encoder="transformer",
            card_frames=False,
            program_depth=self.program_depth,
            mlp_mult=self.mlp_mult,
            backbone=self.backbone,
        )


class CardProgramEncoder(nn.Module):
    """Encode card definitions purely from `CatalogTokens` (zero card-ID rows)."""

    def __init__(
        self,
        config: CardJepaConfig,
        *,
        catalog: ProgramCatalog | None = None,
    ) -> None:
        super().__init__()
        self.config = config
        policy_cfg = config.policy_config()
        self.catalog = program_catalog() if catalog is None else catalog
        width, heads = config.width, config.heads
        self.words = nn.Embedding(len(self.catalog.words), width)
        self.number = nn.Linear(1, width, bias=False)
        self.transformer = nn.ModuleList(
            ProgramBlock(policy_cfg) for _ in range(config.program_depth)
        )
        self.program_norm = (
            nn.RMSNorm(width, eps=1e-5)
            if policy_cfg.uses_swiglu
            else nn.LayerNorm(width)
        )
        head_width = width // heads
        self.register_buffer(
            "rope_frequencies",
            10000.0
            ** (-torch.arange(0, head_width, 2, dtype=torch.float32) / head_width),
            persistent=False,
        )
        self.out_norm = nn.LayerNorm(width)

    def encode_definitions(self, definitions: Sequence[int]) -> Tensor:
        """Encode distinct `card_def_id`s from printed `CatalogTokens` `[N, width]`."""
        if not definitions:
            return self.words.weight.new_zeros((0, self.config.width))
        device = self.words.weight.device
        batch = prepare_card_batch(
            tuple(int(d) for d in definitions),
            self.catalog,
            lambda array: from_numpy(array, device),
            "transformer",
        )
        table = batch.programs
        schedule = table.schedule
        numbers = table.numbers.to(self.number.weight.dtype)
        tokens = self.words(table.words) + self.number(numbers.unsqueeze(-1))
        if schedule is not None:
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
        programs = BoardEncoder._pool_programs(table, tokens)
        cards = programs.new_zeros((len(definitions), self.config.width))
        cards = cards.index_add(0, batch.card_slots, programs[batch.program_rows])
        return self.out_norm(cards)

    @torch.inference_mode()
    def encode_all(
        self, definitions: Sequence[int], *, chunk_size: int = 512
    ) -> np.ndarray:
        was_training = self.training
        self.eval()
        try:
            chunks = [
                to_numpy(
                    self.encode_definitions(definitions[i : i + chunk_size]).float()
                )
                for i in range(0, len(definitions), chunk_size)
            ]
            return (
                np.concatenate(chunks, axis=0)
                if chunks
                else np.zeros((0, self.config.width), dtype=np.float32)
            )
        finally:
            if was_training:
                self.train()


def save_card_encoder(
    encoder: CardProgramEncoder,
    path: Path,
    *,
    extra: Mapping[str, Any] | None = None,
) -> None:
    """Save portable CardProgramEncoder weights keyed by ordered catalog words."""
    arrays = {
        name: to_numpy(param.detach().float())
        for name, param in encoder.named_parameters()
    }
    metadata = {
        "format": CARD_JEPA_FORMAT,
        "config": encoder.config.model_dump_json(),
        "words": json.dumps(list(encoder.catalog.ordered_words)),
        "extra": json.dumps(dict(extra or {}), sort_keys=True),
    }
    path.parent.mkdir(parents=True, exist_ok=True)
    with atomic_output(path) as output:
        output.write(encode_safetensors(arrays, metadata))


def load_card_encoder(
    path: Path, *, device: str = "cpu"
) -> tuple[CardProgramEncoder, dict[str, Any]]:
    """Load and word-key rebind a portable `CardProgramEncoder` checkpoint."""
    arrays, metadata = read_safetensors(path)
    if metadata.get("format") != CARD_JEPA_FORMAT:
        raise ValueError(f"unsupported CardProgramEncoder format: {metadata.get('format')!r}")
    config = CardJepaConfig.model_validate_json(metadata["config"])
    saved_words = [tuple(w) for w in json.loads(metadata["words"])]
    encoder = CardProgramEncoder(config)
    current_words = encoder.catalog.ordered_words
    if saved_words != list(current_words):
        row_map = {word: row for row, word in enumerate(saved_words)}
        sources = np.array([row_map.get(word, -1) for word in current_words], dtype=np.intp)
        matched = sources >= 0
        old_w = arrays["words.weight"]
        bound = np.zeros((len(current_words), old_w.shape[1]), dtype=old_w.dtype)
        bound[matched] = old_w[sources[matched]]
        arrays["words.weight"] = bound
    encoder.load_state_dict(
        {name: torch.from_numpy(val.copy()) for name, val in arrays.items()},
        strict=True,
    )
    extra = json.loads(metadata.get("extra", "{}"))
    return encoder.to(device).eval(), extra


@torch.inference_mode()
def extract_frozen_rl_card_embeddings(
    checkpoint_path: Path,
    definitions: Sequence[int],
    *,
    device: str = "cpu",
    chunk_size: int = 512,
) -> np.ndarray:
    """Extract frozen `BoardEncoder.encode_card_rules` vectors from a Scene policy."""
    meta = read_metadata(checkpoint_path)
    ckpt = read_policy_checkpoint(checkpoint_path, meta)
    policy = restore_policy(ckpt).to(device).eval()
    chunks = [
        to_numpy(
            policy.encode_card_rules(
                tuple(int(d) for d in definitions[i : i + chunk_size])
            ).float()
        )
        for i in range(0, len(definitions), chunk_size)
    ]
    return (
        np.concatenate(chunks, axis=0)
        if chunks
        else np.zeros((0, policy.config.width), dtype=np.float32)
    )


# ---------------------------------------------------------------------------
# Set Transformer block & VICReg anti-collapse regularizer


class SetBlock(nn.Module):
    """Pre-norm multi-head self-attention + GELU MLP over small card/board sets."""

    def __init__(self, width: int, heads: int, depth: int) -> None:
        super().__init__()
        validate_training_head_width(width, heads)
        gain = 1.0 / sqrt(2 * max(1, depth))
        self.heads = heads
        self.norm1 = nn.LayerNorm(width)
        self.qkv = nn.Linear(width, 3 * width)
        self.out = layer_init(nn.Linear(width, width), gain=gain)
        self.norm2 = nn.LayerNorm(width)
        self.mlp = nn.Sequential(
            layer_init(nn.Linear(width, 2 * width)),
            nn.GELU(),
            layer_init(nn.Linear(2 * width, width), gain=gain),
        )

    def forward(self, x: Tensor, valid_mask: Tensor) -> Tensor:
        # x: [B, L, D], valid_mask: bool [B, L]
        b, seq_len, width = x.shape
        q, k, v = (
            self.qkv(self.norm1(x))
            .view(b, seq_len, 3, self.heads, width // self.heads)
            .unbind(2)
        )
        q, k, v = q.transpose(1, 2), k.transpose(1, 2), v.transpose(1, 2)
        attn_mask = valid_mask[:, None, None, :].expand(b, 1, seq_len, seq_len)
        attn = F.scaled_dot_product_attention(q, k, v, attn_mask=attn_mask)
        x = x + self.out(attn.transpose(1, 2).reshape(b, seq_len, width))
        return x + self.mlp(self.norm2(x))


def vicreg_loss(z: Tensor, *, gamma: float = 1.0, eps: float = 1e-4) -> tuple[Tensor, Tensor]:
    """Return `(variance_loss, covariance_loss)` over `[N, D]` representations."""
    if z.shape[0] < 2:
        zero = z.new_zeros(())
        return zero, zero
    z32 = z.float()
    centered = z32 - z32.mean(dim=0, keepdim=True)
    std = torch.sqrt(centered.var(dim=0, unbiased=False) + eps)
    var_loss = F.relu(gamma - std).mean()
    cov = (centered.T @ centered) / float(z32.shape[0] - 1)
    dim = cov.shape[0]
    off_diag = cov.flatten()[:-1].view(dim - 1, dim + 1)[:, 1:].flatten()
    cov_loss = off_diag.square().sum() / float(dim)
    return var_loss, cov_loss


def cosine_ema_decay(step: int, total_steps: int, start: float, end: float) -> float:
    frac = min(1.0, max(0.0, step / max(1, total_steps)))
    return end - (end - start) * 0.5 * (1.0 + cos(pi * frac))


@torch.no_grad()
def update_ema_parameters(online: nn.Module, target: nn.Module, decay: float) -> None:
    for p_on, p_tg in zip(online.parameters(), target.parameters(), strict=True):
        p_tg.data.mul_(decay).add_(p_on.data, alpha=1.0 - decay)


# ---------------------------------------------------------------------------
# Masked-Deck JEPA + Play-Dynamics JEPA


class DeckContextEncoder(nn.Module):
    """Permutation-invariant Set Transformer over a masked deck subset."""

    def __init__(self, width: int, heads: int, depth: int) -> None:
        super().__init__()
        self.copy_emb = nn.Embedding(6, width)  # 0..4+ copies
        self.ctx_token = nn.Parameter(torch.randn(1, 1, width) * 0.02)
        self.blocks = nn.ModuleList(SetBlock(width, heads, depth) for _ in range(depth))
        self.norm = nn.LayerNorm(width)

    def forward(self, card_vecs: Tensor, copy_buckets: Tensor, valid: Tensor) -> Tensor:
        # card_vecs: [B, L, D], copy_buckets: int64 [B, L], valid: bool [B, L]
        b = card_vecs.shape[0]
        tokens = card_vecs + self.copy_emb(copy_buckets.clamp(0, 5))
        cls = self.ctx_token.expand(b, -1, -1)
        seq = torch.cat((cls, tokens), dim=1)
        mask = torch.cat(
            (torch.ones((b, 1), device=valid.device, dtype=torch.bool), valid), dim=1
        )
        for block in self.blocks:
            seq = block(seq, mask)
        return self.norm(seq[:, 0])


class BoardSetEncoder(nn.Module):
    """Permutation-invariant Transformer over board permanents + graveyard + scalars."""

    def __init__(self, width: int, heads: int, depth: int) -> None:
        super().__init__()
        self.perm_proj = nn.Linear(PERM_FEAT_DIM, width)
        self.scalar_proj = nn.Sequential(
            nn.Linear(BOARD_SCALAR_DIM, width),
            nn.GELU(),
            nn.Linear(width, width),
        )
        self.blocks = nn.ModuleList(SetBlock(width, heads, depth) for _ in range(depth))
        self.norm = nn.LayerNorm(width)

    def forward(
        self,
        card_vecs: Tensor,
        perm_feats: Tensor,
        valid: Tensor,
        scalars: Tensor,
    ) -> Tensor:
        # card_vecs: [B, L, D], perm_feats: [B, L, 6], valid: bool [B, L], scalars: [B, 12]
        b = scalars.shape[0]
        root = self.scalar_proj(scalars).unsqueeze(1)
        tokens = card_vecs + self.perm_proj(perm_feats)
        seq = torch.cat((root, tokens), dim=1)
        mask = torch.cat(
            (torch.ones((b, 1), device=valid.device, dtype=torch.bool), valid), dim=1
        )
        for block in self.blocks:
            seq = block(seq, mask)
        return self.norm(seq[:, 0])


@dataclass(frozen=True, slots=True)
class DeckJepaBatch:
    unique_defs: tuple[int, ...]
    ctx_local_idx: np.ndarray  # int64 [B, L_ctx], index into unique_defs
    ctx_copies: np.ndarray  # int64 [B, L_ctx]
    ctx_valid: np.ndarray  # bool [B, L_ctx]
    # Per-row, per-slot target card weights: float32 [B, NUM_TARGET_SLOTS, L_tgt]
    tgt_local_idx: np.ndarray  # int64 [B, L_tgt]
    tgt_slot_weights: np.ndarray  # float32 [B, NUM_TARGET_SLOTS, L_tgt]
    tgt_slot_present: np.ndarray  # bool [B, NUM_TARGET_SLOTS]
    count_scalars: np.ndarray  # float32 [B, NUM_TARGET_SLOTS, 2]


@dataclass(frozen=True, slots=True)
class DynamicsJepaBatch:
    unique_defs: tuple[int, ...]
    pre_local_idx: np.ndarray  # int64 [B, L_obj]
    pre_feats: np.ndarray  # float32 [B, L_obj, PERM_FEAT_DIM]
    pre_valid: np.ndarray  # bool [B, L_obj]
    pre_scalars: np.ndarray  # float32 [B, BOARD_SCALAR_DIM]
    played_local_idx: np.ndarray  # int64 [B]
    action_kind: np.ndarray  # int64 [B], 0=land, 1=spell
    post_local_idx: np.ndarray  # int64 [B, L_obj]
    post_feats: np.ndarray  # float32 [B, L_obj, PERM_FEAT_DIM]
    post_valid: np.ndarray  # bool [B, L_obj]
    post_scalars: np.ndarray  # float32 [B, BOARD_SCALAR_DIM]


class CardJepaSystem(nn.Module):
    """Joint Masked-Deck JEPA + optional Play-Dynamics JEPA trainer module."""

    def __init__(
        self,
        config: CardJepaConfig,
        *,
        use_dynamics: bool = False,
        catalog: ProgramCatalog | None = None,
    ) -> None:
        super().__init__()
        self.config = config
        self.use_dynamics = use_dynamics
        width = config.width
        self.online_encoder = CardProgramEncoder(config, catalog=catalog)
        self.target_encoder = CardProgramEncoder(config, catalog=self.online_encoder.catalog)
        self.target_encoder.load_state_dict(self.online_encoder.state_dict())
        for p in self.target_encoder.parameters():
            p.requires_grad_(False)

        self.deck_context = DeckContextEncoder(width, config.heads, config.deck_depth)
        self.slot_prompt = nn.Embedding(NUM_TARGET_SLOTS, width)
        self.deck_predictor = nn.Sequential(
            nn.Linear(2 * width + 2, width),
            nn.LayerNorm(width),
            nn.GELU(),
            nn.Linear(width, width),
        )

        self.online_board: BoardSetEncoder | None = None
        self.target_board: BoardSetEncoder | None = None
        self.action_kind_emb: nn.Embedding | None = None
        self.dyn_predictor: nn.Sequential | None = None
        if use_dynamics:
            self.online_board = BoardSetEncoder(width, config.heads, config.board_depth)
            self.target_board = BoardSetEncoder(width, config.heads, config.board_depth)
            self.target_board.load_state_dict(self.online_board.state_dict())
            for p in self.target_board.parameters():
                p.requires_grad_(False)
            self.action_kind_emb = nn.Embedding(2, width)
            self.dyn_predictor = nn.Sequential(
                nn.Linear(3 * width, width),
                nn.LayerNorm(width),
                nn.GELU(),
                nn.Linear(width, width),
            )

    @torch.no_grad()
    def step_ema(self, decay: float) -> None:
        update_ema_parameters(self.online_encoder, self.target_encoder, decay)
        if self.online_board is not None and self.target_board is not None:
            update_ema_parameters(self.online_board, self.target_board, decay)

    def deck_loss(
        self, batch: DeckJepaBatch
    ) -> tuple[Tensor, Tensor, Tensor, Tensor]:
        """Return `(pred_loss, var_loss, cov_loss, cosine_sim)` for Masked-Deck JEPA."""
        device = device_of(self)
        online_cards = self.online_encoder.encode_definitions(batch.unique_defs)
        with torch.no_grad():
            target_cards = self.target_encoder.encode_definitions(batch.unique_defs)

        ctx_idx = from_numpy(batch.ctx_local_idx, device)
        ctx_copies = from_numpy(batch.ctx_copies, device)
        ctx_valid = from_numpy(batch.ctx_valid, device)
        tgt_idx = from_numpy(batch.tgt_local_idx, device)
        tgt_weights = from_numpy(batch.tgt_slot_weights, device)
        tgt_present = from_numpy(batch.tgt_slot_present, device)
        scalars = from_numpy(batch.count_scalars, device)

        z_ctx = self.deck_context(online_cards[ctx_idx], ctx_copies, ctx_valid)
        b, s, width = len(z_ctx), NUM_TARGET_SLOTS, self.config.width
        slot_ids = torch.arange(s, device=device)
        prompts = self.slot_prompt(slot_ids).unsqueeze(0).expand(b, -1, -1)
        pred_in = torch.cat(
            (z_ctx.unsqueeze(1).expand(-1, s, -1), prompts, scalars), dim=-1
        )
        pred = F.layer_norm(self.deck_predictor(pred_in), (width,))

        with torch.no_grad():
            tgt_vecs = target_cards[tgt_idx]  # [B, L_tgt, D]
            # Weighted average per target slot, normalized to target manifold.
            raw_target = torch.einsum("bsl,bld->bsd", tgt_weights, tgt_vecs)
            target = F.layer_norm(raw_target, (width,))

        mask = tgt_present.to(pred.dtype)
        sq_err = (pred - target).square().mean(dim=-1)
        pred_loss = (sq_err * mask).sum() / mask.sum().clamp_min(1.0)
        cos_sim = (
            F.cosine_similarity(pred, target, dim=-1) * mask
        ).sum() / mask.sum().clamp_min(1.0)
        var_loss, cov_loss = vicreg_loss(online_cards)
        return pred_loss, var_loss, cov_loss, cos_sim

    def dynamics_loss(
        self, batch: DynamicsJepaBatch
    ) -> tuple[Tensor, Tensor, Tensor, Tensor]:
        """Return `(pred_loss, var_loss, cov_loss, cosine_sim)` for Play-Dynamics JEPA."""
        assert (
            self.online_board is not None
            and self.target_board is not None
            and self.action_kind_emb is not None
            and self.dyn_predictor is not None
        )
        device = device_of(self)
        online_cards = self.online_encoder.encode_definitions(batch.unique_defs)
        with torch.no_grad():
            target_cards = self.target_encoder.encode_definitions(batch.unique_defs)

        pre_idx = from_numpy(batch.pre_local_idx, device)
        pre_feats = from_numpy(batch.pre_feats, device)
        pre_valid = from_numpy(batch.pre_valid, device)
        pre_scalars = from_numpy(batch.pre_scalars, device)
        played_idx = from_numpy(batch.played_local_idx, device)
        action_kind = from_numpy(batch.action_kind, device)
        post_idx = from_numpy(batch.post_local_idx, device)
        post_feats = from_numpy(batch.post_feats, device)
        post_valid = from_numpy(batch.post_valid, device)
        post_scalars = from_numpy(batch.post_scalars, device)

        z_pre = self.online_board(
            online_cards[pre_idx], pre_feats, pre_valid, pre_scalars
        )
        e_played = online_cards[played_idx]
        a_emb = self.action_kind_emb(action_kind)
        width = self.config.width
        pred = F.layer_norm(
            self.dyn_predictor(torch.cat((z_pre, e_played, a_emb), dim=-1)), (width,)
        )

        with torch.no_grad():
            z_post = F.layer_norm(
                self.target_board(
                    target_cards[post_idx], post_feats, post_valid, post_scalars
                ),
                (width,),
            )

        pred_loss = (pred - z_post).square().mean()
        cos_sim = F.cosine_similarity(pred, z_post, dim=-1).mean()
        var_loss, cov_loss = vicreg_loss(z_pre)
        return pred_loss, var_loss, cov_loss, cos_sim


# ---------------------------------------------------------------------------
# Masked-Deck Batch Sampler & Zero-Human-Decklist Sealed Dynamics Collector


@dataclass(frozen=True, slots=True)
class DeckDataset:
    """Compact integer-indexed decklists for balanced multi-set JEPA sampling."""

    set_names: tuple[str, ...]
    # Per-set list of decks, each `(def_ids [K], counts [K])`.
    decks_by_set: tuple[tuple[tuple[np.ndarray, np.ndarray], ...], ...]
    slot_buckets: np.ndarray  # int64 [catalog_defs]


def build_deck_dataset(
    decks_by_set: Mapping[str, Sequence[Mapping[str, int]]],
) -> DeckDataset:
    pool = managym.content_pool(managym.WORLD_SETUP)
    name_to_def = {
        row["registry_name"]: int(row["card_def_id"])
        for row in pool["definitions"]
        if row["eligibility"] == "eligible" and row.get("kind", "card") == "card"
    }
    names = tuple(sorted(decks_by_set))
    grouped: list[tuple[tuple[np.ndarray, np.ndarray], ...]] = []
    for set_name in names:
        rows: list[tuple[np.ndarray, np.ndarray]] = []
        for main in decks_by_set[set_name]:
            items = [(name_to_def[n], c) for n, c in main.items() if n in name_to_def and c > 0]
            if len(items) < 6:
                continue
            defs = np.array([d for d, _ in items], dtype=np.int64)
            cnts = np.array([c for _, c in items], dtype=np.int64)
            rows.append((defs, cnts))
        if rows:
            grouped.append(tuple(rows))
    valid_names = tuple(n for n, g in zip(names, grouped, strict=False) if g)
    return DeckDataset(valid_names, tuple(grouped), card_slot_buckets())


def sample_deck_jepa_batch(
    dataset: DeckDataset,
    rng: np.random.Generator,
    *,
    batch_size: int,
) -> DeckJepaBatch:
    """Sample a set-balanced masked-deck JEPA batch with slot-prompted targets."""
    n_sets = len(dataset.decks_by_set)
    ctx_defs_list: list[np.ndarray] = []
    ctx_cnts_list: list[np.ndarray] = []
    tgt_defs_list: list[np.ndarray] = []
    tgt_cnts_list: list[np.ndarray] = []
    unique_set: set[int] = set()

    for _ in range(batch_size):
        s_idx = int(rng.integers(n_sets))
        decks = dataset.decks_by_set[s_idx]
        defs, cnts = decks[int(rng.integers(len(decks)))]
        expanded = np.repeat(defs, cnts)
        total = len(expanded)
        k = int(rng.integers(max(2, min(4, total - 2)), max(3, min(25, total - 3))))
        perm = rng.permutation(total)
        ctx_cards = Counter(expanded[perm[:k]].tolist())
        tgt_cards = Counter(expanded[perm[k:]].tolist())

        c_defs = np.array(sorted(ctx_cards), dtype=np.int64)[:MAX_CONTEXT_CARDS]
        c_cnts = np.array([ctx_cards[int(d)] for d in c_defs], dtype=np.int64)
        t_defs = np.array(sorted(tgt_cards), dtype=np.int64)
        t_cnts = np.array([tgt_cards[int(d)] for d in t_defs], dtype=np.int64)

        ctx_defs_list.append(c_defs)
        ctx_cnts_list.append(c_cnts)
        tgt_defs_list.append(t_defs)
        tgt_cnts_list.append(t_cnts)
        unique_set.update(c_defs.tolist())
        unique_set.update(t_defs.tolist())

    unique_defs = tuple(sorted(unique_set))
    local_map = {d: i for i, d in enumerate(unique_defs)}
    l_ctx = max(1, max(len(a) for a in ctx_defs_list))
    l_tgt = max(1, max(len(a) for a in tgt_defs_list))

    ctx_local = np.zeros((batch_size, l_ctx), dtype=np.int64)
    ctx_copies = np.zeros((batch_size, l_ctx), dtype=np.int64)
    ctx_valid = np.zeros((batch_size, l_ctx), dtype=bool)
    tgt_local = np.zeros((batch_size, l_tgt), dtype=np.int64)
    tgt_weights = np.zeros((batch_size, NUM_TARGET_SLOTS, l_tgt), dtype=np.float32)
    tgt_present = np.zeros((batch_size, NUM_TARGET_SLOTS), dtype=bool)
    count_scalars = np.zeros((batch_size, NUM_TARGET_SLOTS, 2), dtype=np.float32)

    buckets = dataset.slot_buckets
    for b in range(batch_size):
        c_defs, c_cnts = ctx_defs_list[b], ctx_cnts_list[b]
        n_c = len(c_defs)
        ctx_local[b, :n_c] = [local_map[int(d)] for d in c_defs]
        ctx_copies[b, :n_c] = c_cnts
        ctx_valid[b, :n_c] = True
        ctx_total = float(c_cnts.sum())

        t_defs, t_cnts = tgt_defs_list[b], tgt_cnts_list[b]
        n_t = len(t_defs)
        tgt_local[b, :n_t] = [local_map[int(d)] for d in t_defs]
        t_buckets = buckets[t_defs]
        for slot in range(6):
            sel = t_buckets == slot
            if sel.any():
                w = np.where(sel, t_cnts, 0).astype(np.float32)
                s_sum = float(w.sum())
                tgt_weights[b, slot, :n_t] = w / s_sum
                tgt_present[b, slot] = True
                count_scalars[b, slot, 0] = ctx_total / 40.0
                count_scalars[b, slot, 1] = s_sum / 40.0
        # Slot 6: all held-out nonbasics (buckets 1..5).
        nonbasic_sel = t_buckets > 0
        if nonbasic_sel.any():
            w = np.where(nonbasic_sel, t_cnts, 0).astype(np.float32)
            s_sum = float(w.sum())
            tgt_weights[b, 6, :n_t] = w / s_sum
            tgt_present[b, 6] = True
            count_scalars[b, 6, 0] = ctx_total / 40.0
            count_scalars[b, 6, 1] = s_sum / 40.0

    return DeckJepaBatch(
        unique_defs=unique_defs,
        ctx_local_idx=ctx_local,
        ctx_copies=ctx_copies,
        ctx_valid=ctx_valid,
        tgt_local_idx=tgt_local,
        tgt_slot_weights=tgt_weights,
        tgt_slot_present=tgt_present,
        count_scalars=count_scalars,
    )


@dataclass(frozen=True, slots=True)
class BoardTransitionStore:
    """Flat, zero-pickle transition store for Play-Dynamics JEPA."""

    pre_defs: np.ndarray  # int32 [N, MAX_BOARD_OBJECTS]
    pre_feats: np.ndarray  # float32 [N, MAX_BOARD_OBJECTS, PERM_FEAT_DIM]
    pre_valid: np.ndarray  # bool [N, MAX_BOARD_OBJECTS]
    pre_scalars: np.ndarray  # float32 [N, BOARD_SCALAR_DIM]
    played_def: np.ndarray  # int32 [N]
    action_kind: np.ndarray  # int8 [N]
    post_defs: np.ndarray  # int32 [N, MAX_BOARD_OBJECTS]
    post_feats: np.ndarray  # float32 [N, MAX_BOARD_OBJECTS, PERM_FEAT_DIM]
    post_valid: np.ndarray  # bool [N, MAX_BOARD_OBJECTS]
    post_scalars: np.ndarray  # float32 [N, BOARD_SCALAR_DIM]

    def __len__(self) -> int:
        return int(len(self.played_def))


@cache
def _world_name_to_def_map() -> dict[str, int]:
    world_pool = managym.content_pool(managym.WORLD_SETUP)["definitions"]
    return {
        row["registry_name"]: int(row["card_def_id"])
        for row in world_pool
        if row["eligibility"] == "eligible" and row.get("kind", "card") == "card"
    }


def build_sealed_auto_deck(
    set_code: str, seed: int
) -> managym.PlayerConfig:
    """Build a legal 40-card 2-color Limited deck from a sealed pool (zero human data)."""
    collation = managym.format.BoosterCollation.of_set(set_code.lower())
    pool = collation.open_sealed(seed)
    pool_cards = dict(pool.cards)
    basics = ("Plains", "Island", "Swamp", "Mountain", "Forest")
    defs = catalog_card_features()
    name_to_def = _world_name_to_def_map()

    # Score each of the 5 colors by playable spell count in the sealed pool.
    color_counts = np.zeros(5, dtype=np.float32)
    for name, count in pool_cards.items():
        if name in basics or name not in name_to_def:
            continue
        row = defs[name_to_def[name]]
        if row[5] > 0:  # land
            continue
        pips = row[:5]
        if pips.sum() > 0:
            color_counts += (pips > 0).astype(np.float32) * count
    top2 = np.argsort(-color_counts, kind="stable")[:2]
    chosen_colors = {int(top2[0]), int(top2[1])}

    main: dict[str, int] = {}
    chosen_pips = np.zeros(5, dtype=np.float32)
    on_color_spells: list[tuple[int, str, int]] = []
    other_spells: list[tuple[int, str, int]] = []
    for name, count in sorted(pool_cards.items()):
        if name in basics or name not in name_to_def:
            continue
        row = defs[name_to_def[name]]
        pips = row[:5]
        req = {i for i in range(5) if pips[i] > 0}
        is_land = row[5] > 0
        if is_land:
            continue
        if req <= chosen_colors:
            on_color_spells.append((0 if req else 1, name, count))
        else:
            other_spells.append((len(req - chosen_colors), name, count))

    on_color_spells.sort()
    other_spells.sort()
    spell_total = 0
    for _, name, count in (*on_color_spells, *other_spells):
        if spell_total >= 23:
            break
        take = min(count, 23 - spell_total)
        main[name] = take
        spell_total += take
        chosen_pips += defs[name_to_def[name]][:5] * take

    lands_needed = 40 - spell_total
    c0, c1 = int(top2[0]), int(top2[1])
    p0, p1 = float(chosen_pips[c0]), float(chosen_pips[c1])
    total_p = max(1e-6, p0 + p1)
    n0 = max(1, min(lands_needed - 1, round(lands_needed * p0 / total_p)))
    n1 = lands_needed - n0
    main[basics[c0]] = n0
    main[basics[c1]] = n1
    side = {
        name: cnt - main.get(name, 0)
        for name, cnt in pool_cards.items()
        if cnt > main.get(name, 0)
    }
    return managym.Deck(main, side).player()


def _snapshot_board_state(
    obs: managym.Observation,
) -> tuple[np.ndarray, np.ndarray, np.ndarray, np.ndarray]:
    """Encode public battlefield + graveyard cards and 12D scalars from active perspective."""
    defs = np.zeros(MAX_BOARD_OBJECTS, dtype=np.int32)
    feats = np.zeros((MAX_BOARD_OBJECTS, PERM_FEAT_DIM), dtype=np.float32)
    valid = np.zeros(MAX_BOARD_OBJECTS, dtype=bool)
    pos = 0

    def push_perms(perms: Sequence[Any], is_active: float) -> tuple[int, int, int]:
        nonlocal pos
        lands = untapped = creatures = 0
        for p in perms:
            chars = p.characteristics
            types = chars.card_types
            if types.is_land:
                lands += 1
                if not p.tapped:
                    untapped += 1
            if types.is_creature:
                creatures += 1
            if pos >= MAX_BOARD_OBJECTS or p.face_down:
                continue
            key = int(p.registry_key)
            if key < 0:
                continue
            defs[pos] = key
            feats[pos, 0] = is_active
            feats[pos, 1] = 0.0  # battlefield
            feats[pos, 2] = 1.0 if p.tapped else 0.0
            feats[pos, 3] = float(chars.power or 0) / 10.0
            feats[pos, 4] = float(chars.toughness or 0) / 10.0
            feats[pos, 5] = float(p.damage or 0) / 10.0
            valid[pos] = True
            pos += 1
        return lands, untapped, creatures

    a_lands, a_untapped, a_creatures = push_perms(obs.agent_permanents, 1.0)
    o_lands, o_untapped, o_creatures = push_perms(obs.opponent_permanents, 0.0)

    gy_zone = int(ZoneEnum.GRAVEYARD)
    for cards_seq, is_active in ((obs.agent_cards, 1.0), (obs.opponent_cards, 0.0)):
        for c in cards_seq:
            if pos >= MAX_BOARD_OBJECTS:
                break
            if int(c.zone) != gy_zone or c.face_down:
                continue
            key = int(c.registry_key)
            if key < 0:
                continue
            defs[pos] = key
            feats[pos, 0] = is_active
            feats[pos, 1] = 1.0  # graveyard
            valid[pos] = True
            pos += 1

    scalars = np.array(
        [
            float(obs.turn.turn_number) / 15.0,
            float(int(obs.turn.phase)) / 4.0,
            float(obs.agent.life) / 20.0,
            float(obs.opponent.life) / 20.0,
            float(obs.agent.zone_counts[int(ZoneEnum.HAND)]) / 7.0,
            float(obs.opponent.zone_counts[int(ZoneEnum.HAND)]) / 7.0,
            float(a_lands) / 10.0,
            float(a_untapped) / 10.0,
            float(o_lands) / 10.0,
            float(o_untapped) / 10.0,
            float(a_creatures) / 10.0,
            float(o_creatures) / 10.0,
        ],
        dtype=np.float32,
    )
    return defs, feats, valid, scalars


def collect_sealed_heuristic_transitions(
    sets: Sequence[str],
    *,
    games_per_set: int,
    seed: int,
    max_steps_per_game: int = 400,
) -> BoardTransitionStore:
    """Collect `(s_t, played_card, s_{t+k})` board transitions with ZERO human decklists."""
    pre_defs_l, pre_feats_l, pre_valid_l, pre_scalars_l = [], [], [], []
    played_l, kind_l = [], []
    post_defs_l, post_feats_l, post_valid_l, post_scalars_l = [], [], [], []

    heuristic = HeuristicPlayer(max_actions=64)
    cast_type = int(ActionEnum.PRIORITY_CAST_SPELL)
    land_type = int(ActionEnum.PRIORITY_PLAY_LAND)

    skipped_games = 0
    for s_idx, set_code in enumerate(sets):
        for g in range(games_per_set):
            game_seed = seed + s_idx * 100_000 + g * 2
            p0 = build_sealed_auto_deck(set_code, game_seed)
            p1 = build_sealed_auto_deck(set_code, game_seed + 1)
            env = managym.Env(seed=game_seed, skip_trivial=True)
            obs, _ = env.reset([p0, p1])
            pending: list[
                tuple[int, int, int, int, np.ndarray, np.ndarray, np.ndarray, np.ndarray]
            ] = []

            try:
                for _ in range(max_steps_per_game):
                    if env.is_game_over():
                        break
                    viewer = env.current_agent_index()
                    if viewer is None:
                        break
                    # Flush any pending transitions whose resolution/turn boundary arrived.
                    turn_now = int(obs.turn.turn_number)
                    stack_empty = len(obs.stack_objects) == 0
                    if pending and stack_empty:
                        still_pending = []
                        for item in pending:
                            p_viewer, p_turn, p_card, p_kind, d0, f0, v0, s0 = item
                            if turn_now > p_turn or (p_viewer == viewer and stack_empty):
                                post_obs = env.observation_for_player(p_viewer)
                                d1, f1, v1, s1 = _snapshot_board_state(post_obs)
                                pre_defs_l.append(d0)
                                pre_feats_l.append(f0)
                                pre_valid_l.append(v0)
                                pre_scalars_l.append(s0)
                                played_l.append(p_card)
                                kind_l.append(p_kind)
                                post_defs_l.append(d1)
                                post_feats_l.append(f1)
                                post_valid_l.append(v1)
                                post_scalars_l.append(s1)
                            else:
                                still_pending.append(item)
                        pending = still_pending

                    act_idx = heuristic.act(env, obs)
                    act = obs.action_space.actions[act_idx]
                    act_type = int(act.action_type)
                    if act_type in (cast_type, land_type) and act.focus:
                        card_by_id = {c.id: int(c.registry_key) for c in obs.agent_cards}
                        card_def = card_by_id.get(int(act.focus[0]), -1)
                        if card_def >= 0:
                            d0, f0, v0, s0 = _snapshot_board_state(obs)
                            pending.append(
                                (
                                    int(viewer),
                                    turn_now,
                                    card_def,
                                    1 if act_type == cast_type else 0,
                                    d0,
                                    f0,
                                    v0,
                                    s0,
                                )
                            )
                    obs, _, term, trunc, _ = env.step(act_idx)
                    if term or trunc:
                        break
            except Exception as exc:
                skipped_games += 1
                if skipped_games <= 10:
                    print(
                        f"[dynamics-collector] skipped {set_code} game_seed={game_seed}: "
                        f"{type(exc).__name__}: {exc}",
                        flush=True,
                    )
                pending.clear()
                continue

            # Flush remaining transitions at terminal state.
            for p_viewer, _, p_card, p_kind, d0, f0, v0, s0 in pending:
                post_obs = env.observation_for_player(p_viewer)
                d1, f1, v1, s1 = _snapshot_board_state(post_obs)
                pre_defs_l.append(d0)
                pre_feats_l.append(f0)
                pre_valid_l.append(v0)
                pre_scalars_l.append(s0)
                played_l.append(p_card)
                kind_l.append(p_kind)
                post_defs_l.append(d1)
                post_feats_l.append(f1)
                post_valid_l.append(v1)
                post_scalars_l.append(s1)
    if skipped_games:
        print(
            f"[dynamics-collector] skipped {skipped_games} errored sealed game(s) out of "
            f"{len(sets) * games_per_set}",
            flush=True,
        )

    if not played_l:
        return BoardTransitionStore(
            pre_defs=np.zeros((0, MAX_BOARD_OBJECTS), dtype=np.int32),
            pre_feats=np.zeros((0, MAX_BOARD_OBJECTS, PERM_FEAT_DIM), dtype=np.float32),
            pre_valid=np.zeros((0, MAX_BOARD_OBJECTS), dtype=bool),
            pre_scalars=np.zeros((0, BOARD_SCALAR_DIM), dtype=np.float32),
            played_def=np.zeros(0, dtype=np.int32),
            action_kind=np.zeros(0, dtype=np.int8),
            post_defs=np.zeros((0, MAX_BOARD_OBJECTS), dtype=np.int32),
            post_feats=np.zeros((0, MAX_BOARD_OBJECTS, PERM_FEAT_DIM), dtype=np.float32),
            post_valid=np.zeros((0, MAX_BOARD_OBJECTS), dtype=bool),
            post_scalars=np.zeros((0, BOARD_SCALAR_DIM), dtype=np.float32),
        )
    return BoardTransitionStore(
        pre_defs=np.stack(pre_defs_l),
        pre_feats=np.stack(pre_feats_l),
        pre_valid=np.stack(pre_valid_l),
        pre_scalars=np.stack(pre_scalars_l),
        played_def=np.asarray(played_l, dtype=np.int32),
        action_kind=np.asarray(kind_l, dtype=np.int8),
        post_defs=np.stack(post_defs_l),
        post_feats=np.stack(post_feats_l),
        post_valid=np.stack(post_valid_l),
        post_scalars=np.stack(post_scalars_l),
    )


def sample_dynamics_jepa_batch(
    store: BoardTransitionStore,
    rng: np.random.Generator,
    *,
    batch_size: int,
) -> DynamicsJepaBatch:
    """Sample a minibatch of board transitions and remap defs to batch-local indices."""
    idx = rng.integers(len(store), size=batch_size)
    pre_d = store.pre_defs[idx]
    pre_v = store.pre_valid[idx]
    post_d = store.post_defs[idx]
    post_v = store.post_valid[idx]
    played = store.played_def[idx]

    unique_set: set[int] = set(played.tolist())
    if pre_v.any():
        unique_set.update(pre_d[pre_v].tolist())
    if post_v.any():
        unique_set.update(post_d[post_v].tolist())
    unique_defs = tuple(sorted(unique_set))
    local_map = {d: i for i, d in enumerate(unique_defs)}

    def remap(arr: np.ndarray, valid: np.ndarray) -> np.ndarray:
        out = np.zeros(arr.shape, dtype=np.int64)
        rows, cols = np.nonzero(valid)
        for r, c in zip(rows.tolist(), cols.tolist(), strict=True):
            out[r, c] = local_map[int(arr[r, c])]
        return out

    return DynamicsJepaBatch(
        unique_defs=unique_defs,
        pre_local_idx=remap(pre_d, pre_v),
        pre_feats=store.pre_feats[idx].astype(np.float32, copy=False),
        pre_valid=pre_v,
        pre_scalars=store.pre_scalars[idx].astype(np.float32, copy=False),
        played_local_idx=np.array([local_map[int(d)] for d in played], dtype=np.int64),
        action_kind=store.action_kind[idx].astype(np.int64),
        post_local_idx=remap(post_d, post_v),
        post_feats=store.post_feats[idx].astype(np.float32, copy=False),
        post_valid=post_v,
        post_scalars=store.post_scalars[idx].astype(np.float32, copy=False),
    )
