"""Downstream E0 cross-set belief and one-card-swap ranking probes for Card-JEPA.

Provides:
- `ExternalEncoderDeckHypothesizer`: plugs any frozen card representation table
  (`[num_cards, ext_dim]`) into `OpponentDeckHypothesizer` with either standard
  dot-product readout or lightweight revealed-cards -> legal-card-file
  multi-head cross-attention.
- `CardSetModel` and `DeckStatsScorer`: permutation-invariant deck-quality
  rankers trained on 5-set trophy-vs-swap pairs and evaluated zero-shot on
  held-out `TLA`/`FDN`/`DFT` legal one-card swaps.

All modules here are strictly internal (off `PUBLIC_MODULES`).
"""

from __future__ import annotations

from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from typing import Literal

import numpy as np
import torch
from torch import Tensor, nn
from torch.nn import functional as F

from manabot.backends.torch import arrays
from manabot.backends.torch.card_jepa import SetBlock
from manabot.backends.torch.deck_hypothesis import (
    MEMBER_DROPOUT,
    CardTables,
    OpponentDeckHypothesizer,
)
from manabot.backends.torch.deck_hypothesis_archetype import ArchetypeReadout
from manabot.backends.torch.deck_hypothesis_fit import DeckHypothesisTrainer
from manabot.belief.card_features import (
    DECK_SUMMARY_DIM,
    SwapPair,
    summarize_with_sources,
)
from manabot.belief.deck_belief import Format, FormatCards, format_cards
from manabot.belief.deck_gameplay import JournalCursor
from manabot.belief.deck_hypothesis import (
    ArchetypeSettings,
    DeckBeliefTraining,
    DeckHypothesisBuffer,
    MemberFormat,
)
from manabot.infra.config import validate_training_head_width

ReadoutMode = Literal["dot", "cross_attn"]


class CardFileCrossAttention(nn.Module):
    """Lightweight cross-attention from format `F`'s legal card file onto revealed cards."""

    def __init__(
        self,
        card_dim: int,
        hidden_dim: int,
        *,
        heads: int = 4,
    ) -> None:
        super().__init__()
        validate_training_head_width(card_dim, heads)
        self.card_dim = card_dim
        self.heads = heads
        self.head_dim = card_dim // heads
        self.q_norm = nn.LayerNorm(card_dim)
        self.kv_norm = nn.LayerNorm(card_dim)
        self.q_proj = nn.Linear(card_dim, card_dim, bias=False)
        self.k_proj = nn.Linear(card_dim, card_dim, bias=False)
        self.v_proj = nn.Linear(card_dim, card_dim, bias=False)
        self.trunk_to_kv = nn.Linear(hidden_dim, card_dim)
        self.copy_emb = nn.Embedding(5, card_dim)  # 0..4+ copies in revealed+sampled
        self.out_norm = nn.LayerNorm(card_dim)
        self.out_fc1 = nn.Linear(card_dim, card_dim)
        self.out_score = nn.Linear(card_dim, 1)
        # Zero-init final scorer so step 0 preserves dot-product & basic-land odds.
        nn.init.zeros_(self.out_score.weight)
        nn.init.zeros_(self.out_score.bias)

    def forward(
        self,
        trunk_h: Tensor,
        total_counts: Tensor,
        card_in: Tensor,
        card_out_legal: Tensor,
    ) -> Tensor:
        """Return per-legal-card compatibility logits `[B, M_legal]`."""
        b = len(trunk_h)
        m = len(card_out_legal)
        device = trunk_h.device

        # Gather up to K_max present cards per batch row cleanly without host sync loops.
        present_mask = total_counts > 0
        counts_per_row = present_mask.sum(dim=1)
        k_max = int(counts_per_row.max().item()) if b > 0 else 0

        global_tok = self.trunk_to_kv(trunk_h).unsqueeze(1)  # [B, 1, D]
        if k_max > 0:
            # Sort descending on presence so present cards occupy columns 0..k_max-1.
            _, top_idx = torch.topk(
                total_counts, k=k_max, dim=1, largest=True, sorted=False
            )
            top_counts = total_counts.gather(1, top_idx)
            top_valid = top_counts > 0
            rev_vecs = card_in[top_idx] + self.copy_emb(top_counts.long().clamp(0, 4))
            kv_tokens = torch.cat((global_tok, rev_vecs), dim=1)  # [B, 1 + k_max, D]
            kv_valid = torch.cat(
                (torch.ones((b, 1), device=device, dtype=torch.bool), top_valid), dim=1
            )
        else:
            kv_tokens = global_tok
            kv_valid = torch.ones((b, 1), device=device, dtype=torch.bool)

        kv_normed = self.kv_norm(kv_tokens)
        k = (
            self.k_proj(kv_normed)
            .view(b, -1, self.heads, self.head_dim)
            .transpose(1, 2)
        )
        v = (
            self.v_proj(kv_normed)
            .view(b, -1, self.heads, self.head_dim)
            .transpose(1, 2)
        )
        q = (
            self.q_proj(self.q_norm(card_out_legal))
            .view(1, m, self.heads, self.head_dim)
            .transpose(1, 2)
            .expand(b, -1, -1, -1)
        )
        attn_mask = kv_valid[:, None, None, :].expand(b, 1, m, kv_valid.shape[1])
        attended = F.scaled_dot_product_attention(q, k, v, attn_mask=attn_mask)
        ctx = attended.transpose(1, 2).reshape(b, m, self.card_dim)
        h_file = F.gelu(self.out_fc1(self.out_norm(ctx + card_out_legal.unsqueeze(0))))
        return self.out_score(h_file).squeeze(-1)


class ExternalEncoderDeckHypothesizer(OpponentDeckHypothesizer):
    """`OpponentDeckHypothesizer` driven by frozen external card embeddings."""

    def __init__(
        self,
        fmt: Format,
        external_embeddings: np.ndarray,
        *,
        readout_mode: ReadoutMode = "dot",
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
        cross_attn_heads: int = 4,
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
        # Freeze unused scratch GRU so card semantics come strictly from external_embeddings.
        for param in self.card_encoder.parameters():
            param.requires_grad_(False)
        self.register_buffer("external_embeddings", torch.from_numpy(ext.copy()))
        self.ext_dim = int(ext.shape[1])
        self.readout_mode: ReadoutMode = readout_mode
        self.ext_proj = nn.Sequential(
            nn.LayerNorm(self.ext_dim),
            nn.Linear(self.ext_dim, sem_dim),
            nn.GELU(),
            nn.Linear(sem_dim, sem_dim),
        )
        self.cross_attention: CardFileCrossAttention | None = (
            CardFileCrossAttention(card_dim, hidden_dim, heads=cross_attn_heads)
            if readout_mode == "cross_attn"
            else None
        )

    def semantic_embeddings(self) -> Tensor:
        return self.ext_proj(self.external_embeddings)

    def forward_prediction(
        self,
        revealed: Tensor,
        sampled: Tensor,
        remaining: Tensor,
        capacities: Tensor,
        *,
        gameplay_vec: Tensor | None = None,
        tables: CardTables | None = None,
        member: int | None = None,
        disable_archetype_feedback: bool = False,
    ) -> tuple[Tensor, ArchetypeReadout | None]:
        if self.cross_attention is None:
            return super().forward_prediction(
                revealed,
                sampled,
                remaining,
                capacities,
                gameplay_vec=gameplay_vec,
                tables=tables,
                member=member,
                disable_archetype_feedback=disable_archetype_feedback,
            )

        device = revealed.device
        idx = self.member_index(member)
        if tables is None:
            tables = self.card_tables()
        card_in, card_out, bias, copy_table = (
            (
                tables.card_in[idx],
                tables.card_out[idx],
                tables.bias[idx],
                tables.copy_table[idx],
            )
            if self.members
            else (tables.card_in, tables.card_out, tables.bias, tables.copy_table)
        )
        h = self.forward_trunk(
            revealed,
            sampled,
            remaining,
            gameplay_vec=gameplay_vec,
            tables=tables,
            member=idx,
        )
        readout = None
        if self.archetype_head is not None and not disable_archetype_feedback:
            h, readout = self.archetype_head(h)
        h = self.out_norm(self.block2(h))

        query = self.out_proj(h)
        logits = query @ card_out.T + bias[None, :]

        # Add lightweight revealed-cards -> legal-card-file cross-attention logits.
        total_counts = revealed + sampled
        if self.member_mask is not None:
            legal_cols = torch.nonzero(self.member_mask[idx], as_tuple=False).squeeze(-1)
            cross_delta = self.cross_attention(
                h, total_counts, card_in, card_out[legal_cols]
            )
            logits = logits.clone()
            logits[:, legal_cols] = logits[:, legal_cols] + cross_delta
        else:
            logits = logits + self.cross_attention(h, total_counts, card_in, card_out)

        buckets = total_counts.long().clamp(0, 3)
        card_copy_mod = copy_table.T[
            buckets, torch.arange(self.num_cards, device=device)[None, :]
        ]
        ctx_copy_mod = self.copy_context(h).gather(1, buckets)
        logits = logits + card_copy_mod + ctx_copy_mod

        legal = capacities > 0
        columns = torch.arange(self.num_cards, device=device)
        dummy = columns == 0
        if self.member_mask is not None:
            mask = self.member_mask[idx]
            legal = legal & mask
            dummy = columns == torch.where(mask, columns, self.num_cards).amin()
        head = self.archetype_head
        if readout is not None and head is not None and head.bridge_scale is not None:
            scale = F.softplus(head.bridge_scale)
            bridge_mask = legal & ~self.is_basic.bool()
            if readout.log_slot_probs is None:
                bridge_mask = bridge_mask & (self.card_pip_frac.sum(dim=-1) > 0)
                bonus = scale * (
                    F.log_softmax(readout.pip_logits, dim=-1) @ self.card_pip_frac.T
                )
            elif head.slot_macro_scale is None:
                bonus = scale * (readout.log_slot_probs @ self.card_slot_table.T)
            else:
                bonus = scale * (readout.log_slot_color @ self.card_color_channels.T)
                bonus = bonus + F.softplus(head.slot_macro_scale) * (
                    readout.log_slot_type_mv @ self.card_type_mv_table.T
                )
            partition_mask = bridge_mask | (
                ~bridge_mask.any(dim=-1, keepdim=True) & dummy
            )
            base_mass = logits.masked_fill(~partition_mask, -torch.inf)
            shift = (base_mass + bonus).logsumexp(
                -1, keepdim=True
            ) - base_mass.logsumexp(-1, keepdim=True)
            logits = logits + (bonus - shift).masked_fill(~bridge_mask, 0)
        safe_legal = legal | (~legal.any(dim=-1, keepdim=True) & dummy)
        return logits.masked_fill(~safe_legal, -torch.inf), readout


def create_external_deck_hypothesis_trainer(
    config: DeckBeliefTraining,
    external_embeddings: np.ndarray,
    *,
    readout_mode: ReadoutMode = "dot",
    seed: int,
    device: str = "cpu",
    fmt: Format | None = None,
    members: Sequence[MemberFormat] = (),
    member_dropout: float = MEMBER_DROPOUT,
    archetypes: ArchetypeSettings | None = None,
) -> DeckHypothesisTrainer:
    """Construct a `DeckHypothesisTrainer` backed by `ExternalEncoderDeckHypothesizer`."""
    resolved_fmt = config.build_format() if fmt is None else fmt
    cards = format_cards(resolved_fmt)
    torch_device = torch.device(device)
    private_seed = int(seed + config.seed_offset)
    rng = np.random.default_rng(private_seed)

    devices = [torch_device] if torch_device.type == "cuda" else []
    with torch.random.fork_rng(devices=devices):
        torch.manual_seed(private_seed)
        model = ExternalEncoderDeckHypothesizer(
            resolved_fmt,
            external_embeddings,
            readout_mode=readout_mode,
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


# ---------------------------------------------------------------------------
# Probe 2: CardSetModel(e_c) and DeckStatsScorer for One-Card-Swap Ranking


class CardSetModel(nn.Module):
    """Permutation-invariant Set Transformer scoring a 40-card deck from frozen `e_c`."""

    def __init__(
        self,
        ext_dim: int,
        *,
        width: int = 128,
        heads: int = 4,
        depth: int = 2,
    ) -> None:
        super().__init__()
        validate_training_head_width(width, heads)
        self.in_proj = nn.Sequential(
            nn.LayerNorm(ext_dim),
            nn.Linear(ext_dim, width),
            nn.GELU(),
            nn.Linear(width, width),
        )
        self.copy_emb = nn.Embedding(6, width)
        self.cls_token = nn.Parameter(torch.randn(1, 1, width) * 0.02)
        self.blocks = nn.ModuleList(SetBlock(width, heads, depth) for _ in range(depth))
        self.norm = nn.LayerNorm(width)
        self.head = nn.Sequential(
            nn.Linear(3 * width, width),
            nn.GELU(),
            nn.Linear(width, 1),
        )

    def forward(
        self, card_vecs: Tensor, copies: Tensor, valid: Tensor
    ) -> Tensor:
        # card_vecs: [B, L, ext_dim], copies: int64 [B, L], valid: bool [B, L]
        b = card_vecs.shape[0]
        tokens = self.in_proj(card_vecs) + self.copy_emb(copies.clamp(0, 5))
        cls = self.cls_token.expand(b, -1, -1)
        seq = torch.cat((cls, tokens), dim=1)
        mask = torch.cat(
            (torch.ones((b, 1), device=valid.device, dtype=torch.bool), valid), dim=1
        )
        for block in self.blocks:
            seq = block(seq, mask)
        out = self.norm(seq)
        cls_out = out[:, 0]
        body = out[:, 1:]
        w = (valid.to(body.dtype) * copies.to(body.dtype).clamp_min(0.0)).unsqueeze(-1)
        mean_pool = (body * w).sum(dim=1) / w.sum(dim=1).clamp_min(1.0)
        max_pool = body.masked_fill(~valid.unsqueeze(-1), -1e4).max(dim=1).values
        return self.head(torch.cat((cls_out, mean_pool, max_pool), dim=-1)).squeeze(-1)


class DeckStatsScorer(nn.Module):
    """MLP scorer directly on 20D `deck_stats.summarize + colored_sources`."""

    def __init__(self, stats_dim: int = DECK_SUMMARY_DIM, *, hidden: int = 128) -> None:
        super().__init__()
        self.net = nn.Sequential(
            nn.LayerNorm(stats_dim),
            nn.Linear(stats_dim, hidden),
            nn.GELU(),
            nn.Linear(hidden, hidden),
            nn.GELU(),
            nn.Linear(hidden, 1),
        )

    def forward(self, features: Tensor) -> Tensor:
        return self.net(features).squeeze(-1)


@dataclass(frozen=True, slots=True)
class EncodedDeckBatch:
    def_ids: np.ndarray  # int64 [N, L]
    copies: np.ndarray  # int64 [N, L]
    valid: np.ndarray  # bool [N, L]


def encode_decks_as_sets(
    decks: Sequence[Mapping[str, int]],
    name_to_def: Mapping[str, int],
) -> EncodedDeckBatch:
    rows: list[list[tuple[int, int]]] = []
    for main in decks:
        items = [
            (name_to_def[name], int(cnt))
            for name, cnt in sorted(main.items())
            if name in name_to_def and cnt > 0
        ]
        rows.append(items)
    max_len = max(1, max(len(r) for r in rows)) if rows else 1
    n = len(rows)
    def_ids = np.zeros((n, max_len), dtype=np.int64)
    copies = np.zeros((n, max_len), dtype=np.int64)
    valid = np.zeros((n, max_len), dtype=bool)
    for i, items in enumerate(rows):
        for j, (d, c) in enumerate(items):
            def_ids[i, j] = d
            copies[i, j] = c
            valid[i, j] = True
    return EncodedDeckBatch(def_ids, copies, valid)


def fit_and_score_card_set_ranker(
    train_swaps: Sequence[SwapPair],
    eval_swaps: Sequence[SwapPair],
    embeddings_by_def: np.ndarray,
    name_to_def: Mapping[str, int],
    *,
    steps: int,
    batch_size: int,
    seed: int,
    device: str = "cpu",
    lr: float = 1e-3,
    width: int = 128,
    heads: int = 4,
    depth: int = 2,
) -> tuple[np.ndarray, dict[str, float]]:
    """Train `CardSetModel` on 5-set `(base, alt)` swaps; score `s(alt) - s(base)`."""
    torch_device = torch.device(device)
    rng = np.random.default_rng(seed)
    devices = [torch_device] if torch_device.type == "cuda" else []
    with torch.random.fork_rng(devices=devices):
        torch.manual_seed(seed)
        model = CardSetModel(
            embeddings_by_def.shape[1], width=width, heads=heads, depth=depth
        ).to(torch_device)

    emb_table = torch.from_numpy(
        np.array(embeddings_by_def, dtype=np.float32, copy=True)
    ).to(torch_device)
    train_pos = encode_decks_as_sets([s.base_main for s in train_swaps], name_to_def)
    train_neg = encode_decks_as_sets([s.alt_main for s in train_swaps], name_to_def)

    optimizer = torch.optim.AdamW(model.parameters(), lr=lr, weight_decay=1e-3)
    scheduler = torch.optim.lr_scheduler.CosineAnnealingLR(
        optimizer, T_max=max(1, steps), eta_min=lr * 0.1
    )

    n_train = len(train_swaps)
    model.train()
    losses: list[float] = []
    for _ in range(steps):
        idx = rng.integers(n_train, size=min(batch_size, n_train))
        pos_vecs = emb_table[arrays.from_numpy(train_pos.def_ids[idx], torch_device)]
        pos_c = arrays.from_numpy(train_pos.copies[idx], torch_device)
        pos_v = arrays.from_numpy(train_pos.valid[idx], torch_device)
        neg_vecs = emb_table[arrays.from_numpy(train_neg.def_ids[idx], torch_device)]
        neg_c = arrays.from_numpy(train_neg.copies[idx], torch_device)
        neg_v = arrays.from_numpy(train_neg.valid[idx], torch_device)

        s_pos = model(pos_vecs, pos_c, pos_v)
        s_neg = model(neg_vecs, neg_c, neg_v)
        loss = F.softplus(-(s_pos - s_neg)).mean()
        optimizer.zero_grad(set_to_none=True)
        loss.backward()
        nn.utils.clip_grad_norm_(model.parameters(), 2.0)
        optimizer.step()
        scheduler.step()
        losses.append(float(loss.detach().item()))

    model.eval()
    eval_base = encode_decks_as_sets([s.base_main for s in eval_swaps], name_to_def)
    eval_alt = encode_decks_as_sets([s.alt_main for s in eval_swaps], name_to_def)
    deltas = np.zeros(len(eval_swaps), dtype=np.float32)
    with torch.inference_mode():
        for start in range(0, len(eval_swaps), 128):
            stop = min(len(eval_swaps), start + 128)
            sl = slice(start, stop)
            s_base = model(
                emb_table[arrays.from_numpy(eval_base.def_ids[sl], torch_device)],
                arrays.from_numpy(eval_base.copies[sl], torch_device),
                arrays.from_numpy(eval_base.valid[sl], torch_device),
            )
            s_alt = model(
                emb_table[arrays.from_numpy(eval_alt.def_ids[sl], torch_device)],
                arrays.from_numpy(eval_alt.copies[sl], torch_device),
                arrays.from_numpy(eval_alt.valid[sl], torch_device),
            )
            deltas[sl] = arrays.to_numpy((s_alt - s_base).float())

    return deltas, {
        "train_loss_start": float(np.mean(losses[: max(1, len(losses) // 10)])),
        "train_loss_end": float(np.mean(losses[-max(1, len(losses) // 10) :])),
        "human_recovery_acc": float((deltas < 0).mean()) if len(deltas) else 0.0,
    }


def fit_and_score_deck_stats_ranker(
    train_swaps: Sequence[SwapPair],
    eval_swaps: Sequence[SwapPair],
    cards_by_pop: Mapping[str, FormatCards],
    *,
    steps: int,
    batch_size: int,
    seed: int,
    device: str = "cpu",
    lr: float = 1e-3,
    hidden: int = 128,
) -> tuple[np.ndarray, dict[str, float]]:
    """Train 20D `deck_stats + colored_sources` MLP baseline; score `s(alt) - s(base)`."""
    torch_device = torch.device(device)
    rng = np.random.default_rng(seed)

    def featurize(swaps: Sequence[SwapPair], attr: Literal["base_main", "alt_main"]) -> np.ndarray:
        out = np.zeros((len(swaps), DECK_SUMMARY_DIM), dtype=np.float32)
        by_pop: dict[str, list[int]] = {}
        for i, swap in enumerate(swaps):
            by_pop.setdefault(swap.population, []).append(i)
        for pop, idxs in by_pop.items():
            fc = cards_by_pop[pop]
            mat = np.stack([fc.counts(getattr(swaps[i], attr)) for i in idxs])
            out[idxs] = summarize_with_sources(fc, mat)
        return out

    x_pos = featurize(train_swaps, "base_main")
    x_neg = featurize(train_swaps, "alt_main")
    e_base = featurize(eval_swaps, "base_main")
    e_alt = featurize(eval_swaps, "alt_main")

    devices = [torch_device] if torch_device.type == "cuda" else []
    with torch.random.fork_rng(devices=devices):
        torch.manual_seed(seed)
        model = DeckStatsScorer(DECK_SUMMARY_DIM, hidden=hidden).to(torch_device)

    optimizer = torch.optim.AdamW(model.parameters(), lr=lr, weight_decay=1e-3)
    scheduler = torch.optim.lr_scheduler.CosineAnnealingLR(
        optimizer, T_max=max(1, steps), eta_min=lr * 0.1
    )

    n_train = len(train_swaps)
    model.train()
    losses: list[float] = []
    for _ in range(steps):
        idx = rng.integers(n_train, size=min(batch_size, n_train))
        s_pos = model(arrays.from_numpy(x_pos[idx], torch_device))
        s_neg = model(arrays.from_numpy(x_neg[idx], torch_device))
        loss = F.softplus(-(s_pos - s_neg)).mean()
        optimizer.zero_grad(set_to_none=True)
        loss.backward()
        nn.utils.clip_grad_norm_(model.parameters(), 2.0)
        optimizer.step()
        scheduler.step()
        losses.append(float(loss.detach().item()))

    model.eval()
    with torch.inference_mode():
        s_base = model(arrays.from_numpy(e_base, torch_device))
        s_alt = model(arrays.from_numpy(e_alt, torch_device))
        deltas = arrays.to_numpy((s_alt - s_base).float())

    return deltas, {
        "train_loss_start": float(np.mean(losses[: max(1, len(losses) // 10)])),
        "train_loss_end": float(np.mean(losses[-max(1, len(losses) // 10) :])),
        "human_recovery_acc": float((deltas < 0).mean()) if len(deltas) else 0.0,
    }


def _spearman_rho(a: np.ndarray, b: np.ndarray) -> float:
    if len(a) < 2:
        return 0.0
    ra = np.argsort(np.argsort(a)).astype(np.float64)
    rb = np.argsort(np.argsort(b)).astype(np.float64)
    ra -= ra.mean()
    rb -= rb.mean()
    denom = float(np.linalg.norm(ra) * np.linalg.norm(rb))
    return float((ra @ rb) / denom) if denom > 0 else 0.0


def swap_ranking_metrics(
    score_deltas: np.ndarray,
    win_deltas: np.ndarray,
    *,
    clear_margin: float = 0.0625,
) -> dict[str, float]:
    """Compute sign accuracy, clear-margin accuracy, weighted accuracy, and Spearman rho."""
    sd = np.asarray(score_deltas, dtype=np.float64)
    wd = np.asarray(win_deltas, dtype=np.float64)
    if len(sd) != len(wd):
        raise ValueError("score_deltas and win_deltas must share length")
    nz = wd != 0.0
    sign_acc = float(((sd[nz] > 0) == (wd[nz] > 0)).mean()) if nz.any() else 0.0
    clear = np.abs(wd) >= clear_margin
    clear_acc = float(((sd[clear] > 0) == (wd[clear] > 0)).mean()) if clear.any() else 0.0
    abs_w = np.abs(wd[nz])
    weighted_acc = (
        float((((sd[nz] > 0) == (wd[nz] > 0)) * abs_w).sum() / abs_w.sum())
        if nz.any() and abs_w.sum() > 0
        else 0.0
    )
    # Expected realized win-rate delta from choosing alt iff score_delta > 0.
    chosen_gain = float(np.where(sd > 0, wd, 0.0).mean()) if len(wd) else 0.0
    return {
        "n_swaps": float(len(wd)),
        "n_nonzero": float(nz.sum()),
        "n_clear": float(clear.sum()),
        "swap_sign_acc": sign_acc,
        "clear_swap_sign_acc": clear_acc,
        "weighted_sign_acc": weighted_acc,
        "spearman_rho": _spearman_rho(sd, wd),
        "expected_win_gain": chosen_gain,
    }
