"""Torch-free Limited whole-deck construction, BuiltDecks mixing, and WUBRG symmetry.

Data flow:
- `LimitedBuildBatch` packs a batch of Limited pools (`Pool` or `CardPool`) into
  dense candidate tables and queries `managym.format.Limited().available` and
  `can_stop` on every step so every constructed deck is legal by construction.
- `BuiltDecksBuffer` maintains a bounded per-set FIFO buffer of admitted
  agent-built decks and installs an `(1 - eps)` human / `eps` built deck mix
  into a live `Collector` via `set_training_decks` without interrupting games.
- `WubrgTokenSymmetry` builds exact `5! = 120` color-permutation tables over
  `CatalogTokens` (`Color::White..Green`, `Plains..Forest`, and positional
  `[W, U, B, R, G]` mana/cost/phyrexian integer spans).
- `catalog_card_features_21d` and functional-role probes live here strictly for
  the `yardstick-21d` diagnostic control and Check 4 representation benchmarks;
  the purely-learned `CatalogTokens` arms never import or read them.
"""

from __future__ import annotations

from collections import Counter, deque
from collections.abc import Mapping, Sequence
from dataclasses import dataclass, field
from functools import cache
from itertools import permutations
import json
from pathlib import Path
import re
from typing import Any, Literal

import numpy as np

from manabot.belief.deck_belief import FormatCards
from manabot.belief.deck_stats import STATS_NAMES, deck_stats, summarize
from manabot.infra.identity import canonical_sha256
from manabot.policy.input import ProgramCatalog, program_catalog
from manabot.pools import Pool, Population
from manabot.semantic.learning import TOKEN_KINDS
import managym

WUBRG_COLORS: tuple[str, ...] = ("White", "Blue", "Black", "Red", "Green")
WUBRG_BASICS: tuple[str, ...] = ("Plains", "Island", "Swamp", "Mountain", "Forest")
WUBRG_PERMS: tuple[tuple[int, int, int, int, int], ...] = tuple(permutations(range(5)))
NUM_WUBRG_PERMS = len(WUBRG_PERMS)  # 5! = 120

# 21D diagnostic yardstick feature names (strictly excluded from purely-learned arms).
SOURCE_NAMES: tuple[str, ...] = (
    "source_w",
    "source_u",
    "source_b",
    "source_r",
    "source_g",
    "source_c",
    "is_basic",
    "is_fixing",
)
CARD_FEATURE_NAMES_21D: tuple[str, ...] = (*STATS_NAMES, *SOURCE_NAMES)
CARD_FEATURE_DIM_21D = len(CARD_FEATURE_NAMES_21D)

RoleName = Literal["removal", "ramp", "sweeper", "cantrip", "trick"]
ROLE_NAMES: tuple[RoleName, ...] = ("removal", "ramp", "sweeper", "cantrip", "trick")
_COLOR_ORDER = ("W", "U", "B", "R", "G", "C")
_COLOR_INDEX = {c: i for i, c in enumerate(_COLOR_ORDER)}


@cache
def catalog_card_index() -> tuple[dict[str, int], tuple[str, ...], int]:
    """Map eligible card names to `card_def_id`, plus total catalog definition count."""
    pool = managym.content_pool("world")
    names = tuple(managym.catalog_tokens()["registry_names"])
    by_name: dict[str, int] = {}
    for entry in pool["definitions"]:
        if entry.get("kind") == "card" and entry["eligibility"] == "eligible":
            by_name[entry["registry_name"]] = int(entry["card_def_id"])
    return by_name, names, len(names)


@cache
def basic_land_def_ids() -> tuple[int, ...]:
    """Canonical `(Plains, Island, Swamp, Mountain, Forest)` `card_def_id`s."""
    by_name, _, _ = catalog_card_index()
    return tuple(by_name[name] for name in WUBRG_BASICS)


@cache
def unscoped_limited() -> managym.format.Limited:
    return managym.format.Limited()


def pool_to_counts(pool: Pool | managym.CardPool | Mapping[str, int]) -> dict[str, int]:
    """Extract nonbasic card counts from a `Pool`, `CardPool`, or name->count mapping."""
    if isinstance(pool, Pool):
        return dict(pool.cards)
    if isinstance(pool, Mapping):
        return {str(k): int(v) for k, v in pool.items() if int(v) > 0}
    return {str(k): int(v) for k, v in dict(pool).items() if int(v) > 0}


def sealed_pool_from_booster(
    population: Population, seed: int, *, packs: int = 6
) -> dict[str, int]:
    """Open a realistic seeded 6-pack Sealed pool, stripping basic lands."""
    collation = managym.format.BoosterCollation.of_set(population.lower())
    raw = collation.open_sealed(seed, packs=packs)
    basics = set(WUBRG_BASICS)
    return {
        name: int(cnt)
        for name, cnt in dict(raw).items()
        if name not in basics and cnt > 0
    }


# ---------------------------------------------------------------------------
# Batched Limited whole-deck construction environment (exact Limited.available)


@dataclass
class LimitedBuildBatch:
    """Vectorized whole-deck Limited build state backed by `managym.format.Limited`.

    Each row builds one deck from its own pool plus the 5 unlimited basic lands.
    Candidates occupy columns `0..max_candidates-1`; column `stop_action` is the
    explicit `STOP` decision masked by `Limited.available(...)[1]` (`can_stop`).
    """

    batch_size: int
    max_candidates: int
    max_cards: int
    # Candidate `card_def_id` per row (`-1` for padding).
    cand_def_ids: np.ndarray  # int64 [B, M]
    cand_valid: np.ndarray  # bool [B, M]
    cand_is_basic: np.ndarray  # bool [B, M]
    # Dense catalog-indexed arrays for exact `Limited().available` calls.
    pools_dense: np.ndarray  # int32 [B, num_defs]
    decks_dense: np.ndarray  # int32 [B, num_defs]
    # Per-candidate dynamic state.
    in_deck: np.ndarray  # int32 [B, M]
    deck_sizes: np.ndarray  # int32 [B]
    done: np.ndarray  # bool [B]
    # Distinct catalog definition IDs across the whole batch (for batched encoding).
    unique_def_ids: tuple[int, ...]
    # Index into `unique_def_ids` for each `[B, M]` slot (`0` for padding).
    cand_unique_idx: np.ndarray  # int64 [B, M]
    # Original pool dicts (for sideboard reconstruction).
    pool_cards: tuple[dict[str, int], ...]

    @property
    def stop_action(self) -> int:
        return self.max_candidates

    @classmethod
    def from_pools(
        cls,
        pools: Sequence[Pool | managym.CardPool | Mapping[str, int]],
        *,
        max_cards: int = 42,
    ) -> "LimitedBuildBatch":
        if not pools:
            raise ValueError("LimitedBuildBatch requires at least one pool")
        if max_cards < 40:
            raise ValueError("Limited decks require at least 40 cards")
        by_name, _, num_defs = catalog_card_index()
        basics = basic_land_def_ids()
        basic_set = set(basics)

        batch_size = len(pools)
        pool_cards = tuple(pool_to_counts(p) for p in pools)
        row_cands: list[list[int]] = []
        pools_dense = np.zeros((batch_size, num_defs), dtype=np.int32)
        unique_map: dict[int, int] = {}

        for b, cards in enumerate(pool_cards):
            cands: list[int] = list(basics)
            for def_id in basics:
                unique_map.setdefault(def_id, len(unique_map))
            for name in sorted(cards):
                count = int(cards[name])
                if count <= 0:
                    continue
                def_id = by_name.get(name)
                if def_id is None:
                    raise ValueError(f"unsupported card in pool: {name!r}")
                pools_dense[b, def_id] += count
                if def_id not in basic_set:
                    cands.append(def_id)
                    unique_map.setdefault(def_id, len(unique_map))
            row_cands.append(cands)

        max_cands = max(len(c) for c in row_cands)
        cand_def_ids = np.full((batch_size, max_cands), -1, dtype=np.int64)
        cand_valid = np.zeros((batch_size, max_cands), dtype=bool)
        cand_is_basic = np.zeros((batch_size, max_cands), dtype=bool)
        cand_unique_idx = np.zeros((batch_size, max_cands), dtype=np.int64)

        for b, cands in enumerate(row_cands):
            for m, def_id in enumerate(cands):
                cand_def_ids[b, m] = def_id
                cand_valid[b, m] = True
                cand_is_basic[b, m] = def_id in basic_set
                cand_unique_idx[b, m] = unique_map[def_id]

        return cls(
            batch_size=batch_size,
            max_candidates=max_cands,
            max_cards=max_cards,
            cand_def_ids=cand_def_ids,
            cand_valid=cand_valid,
            cand_is_basic=cand_is_basic,
            pools_dense=pools_dense,
            decks_dense=np.zeros((batch_size, num_defs), dtype=np.int32),
            in_deck=np.zeros((batch_size, max_cands), dtype=np.int32),
            deck_sizes=np.zeros(batch_size, dtype=np.int32),
            done=np.zeros(batch_size, dtype=bool),
            unique_def_ids=tuple(unique_map.keys()),
            cand_unique_idx=cand_unique_idx,
            pool_cards=pool_cards,
        )

    def legal_state(self) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
        """Query `managym.format.Limited().available` and `can_stop` for every row.

        Returns:
        - `cand_remaining`: int32 `[B, M]` copies still addable per candidate
        - `can_stop`: bool `[B]` from `Limited.available`
        - `action_mask`: bool `[B, M + 1]` legal actions (candidates + STOP)
        """
        avail_dense, can_stop = unscoped_limited().available(
            self.decks_dense, max_cards=self.max_cards, pools=self.pools_dense
        )
        safe_ids = np.where(self.cand_valid, self.cand_def_ids, 0)
        rows = np.arange(self.batch_size)[:, None]
        cand_remaining = np.where(
            self.cand_valid, avail_dense[rows, safe_ids], 0
        ).astype(np.int32)
        cand_remaining = np.where(self.done[:, None], 0, cand_remaining)
        can_stop_live = np.asarray(can_stop, dtype=bool)
        action_mask = np.zeros((self.batch_size, self.max_candidates + 1), dtype=bool)
        action_mask[:, : self.max_candidates] = (cand_remaining > 0) & (
            ~self.done[:, None]
        )
        # Finished rows keep STOP legal as a no-op slot so batched logits stay finite.
        action_mask[:, self.stop_action] = can_stop_live | self.done
        return cand_remaining, can_stop_live, action_mask

    def step(self, actions: np.ndarray) -> None:
        """Apply one action per row (`0..M-1` adds a card, `M` stops)."""
        actions = np.asarray(actions, dtype=np.int64)
        if actions.shape != (self.batch_size,):
            raise ValueError(
                f"expected actions of shape ({self.batch_size},), got {actions.shape}"
            )
        for b in range(self.batch_size):
            if self.done[b]:
                continue
            act = int(actions[b])
            if act == self.stop_action:
                self.done[b] = True
                continue
            if not (0 <= act < self.max_candidates and self.cand_valid[b, act]):
                raise ValueError(f"row {b}: invalid build action {act}")
            def_id = int(self.cand_def_ids[b, act])
            self.decks_dense[b, def_id] += 1
            self.in_deck[b, act] += 1
            self.deck_sizes[b] += 1

    def to_decks(self, *, verify: bool = True) -> list[managym.Deck]:
        """Convert completed rows into admitted `managym.Deck` objects with sideboards."""
        _, names, _ = catalog_card_index()
        limited = unscoped_limited()
        if verify:
            legal = limited.legal(self.decks_dense, pools=self.pools_dense)
            if not bool(np.all(legal)):
                bad = np.flatnonzero(~legal).tolist()
                raise ValueError(f"illegal Limited decks produced on rows {bad}")
        decks: list[managym.Deck] = []
        for b in range(self.batch_size):
            main: dict[str, int] = {}
            for m in range(self.max_candidates):
                if not self.cand_valid[b, m]:
                    continue
                cnt = int(self.in_deck[b, m])
                if cnt > 0:
                    main[names[int(self.cand_def_ids[b, m])]] = cnt
            side = {
                name: cnt - main.get(name, 0)
                for name, cnt in self.pool_cards[b].items()
                if cnt > main.get(name, 0)
            }
            decks.append(managym.Deck(main, side))
        if verify:
            issues = managym.check_decks(decks)
            bad_issues = [(i, iss) for i, iss in enumerate(issues) if iss]
            if bad_issues:
                first_i, first_iss = bad_issues[0]
                raise ValueError(
                    f"engine rejected built deck {first_i}: {first_iss[0].message}"
                )
        return decks


def deck_diagnostics(decks: Sequence[managym.Deck]) -> dict[str, float]:
    """Compute human-readable diagnostics on built decks (logging only, never fed to model)."""
    if not decks:
        return {}
    by_name, _, _ = catalog_card_index()
    feats = catalog_card_features_21d()
    sizes: list[int] = []
    lands: list[int] = []
    colors_used: list[int] = []
    stop_40 = 0
    for d in decks:
        total = sum(d.main.values())
        sizes.append(total)
        if total == 40:
            stop_40 += 1
        land_n = 0
        pips = np.zeros(5, dtype=np.float32)
        for name, cnt in d.main.items():
            cid = by_name.get(name)
            if cid is None:
                continue
            row = feats[cid]
            if row[5] > 0.5:
                land_n += cnt
            else:
                pips += row[:5] * cnt
        lands.append(land_n)
        colors_used.append(int(np.sum(pips > 0)))
    return {
        "build/mean_deck_size": float(np.mean(sizes)),
        "build/stop_at_40_rate": float(stop_40 / len(decks)),
        "build/mean_land_count": float(np.mean(lands)),
        "build/mean_spell_colors": float(np.mean(colors_used)),
    }


# ---------------------------------------------------------------------------
# BuiltDecks ring buffer and live self-play roster mixing (`eps = 0.25`)


@dataclass
class BuiltDecksBuffer:
    """Per-set bounded FIFO ring buffer of admitted agent-built Limited decks."""

    populations: tuple[Population, ...]
    capacity_per_set: int = 64
    _decks: dict[Population, deque[tuple[str, managym.Deck]]] = field(
        default_factory=dict
    )
    _total_added: int = 0

    def __post_init__(self) -> None:
        if self.capacity_per_set < 1:
            raise ValueError("capacity_per_set must be positive")
        for pop in self.populations:
            self._decks.setdefault(pop, deque(maxlen=self.capacity_per_set))

    def add(
        self,
        population: Population,
        decks: Sequence[managym.Deck],
        *,
        tag_prefix: str = "built",
    ) -> int:
        """Admit and store legal agent-built decks for `population`."""
        if population not in self._decks:
            raise KeyError(f"unknown population {population!r}")
        if not decks:
            return 0
        issues = managym.check_decks(list(decks))
        added = 0
        bucket = self._decks[population]
        for deck_obj, deck_issues in zip(decks, issues, strict=True):
            if deck_issues:
                continue
            self._total_added += 1
            entry_id = f"{tag_prefix}:{population.lower()}:{self._total_added}"
            bucket.append((entry_id, deck_obj))
            added += 1
        return added

    def count(self, population: Population | None = None) -> int:
        if population is not None:
            return len(self._decks[population])
        return sum(len(q) for q in self._decks.values())

    def entries(self, population: Population) -> list[tuple[str, managym.Deck]]:
        return list(self._decks[population])

    def to_state(self) -> dict[str, Any]:
        return {
            "populations": list(self.populations),
            "capacity_per_set": self.capacity_per_set,
            "total_added": self._total_added,
            "decks": {
                pop: [
                    {"id": eid, "main": dict(d.main), "sideboard": dict(d.sideboard)}
                    for eid, d in self._decks[pop]
                ]
                for pop in self.populations
            },
        }

    @classmethod
    def from_state(cls, payload: Mapping[str, Any]) -> "BuiltDecksBuffer":
        pops = tuple(payload["populations"])
        buf = cls(
            populations=pops,
            capacity_per_set=int(payload["capacity_per_set"]),
        )
        buf._total_added = int(payload.get("total_added", 0))
        decks_map = payload.get("decks", {})
        for pop in pops:
            for item in decks_map.get(pop, ()):
                d = managym.Deck(dict(item["main"]), dict(item.get("sideboard", {})))
                buf._decks[pop].append((str(item["id"]), d))
        return buf


def build_mixed_roster(
    human_by_set: Mapping[Population, Sequence[tuple[str, managym.Deck]]],
    built_buffer: BuiltDecksBuffer | None,
    *,
    built_eps: float = 0.25,
) -> tuple[list[managym.PlayerConfig], tuple[int, ...], tuple[float, ...], str]:
    """Assemble balanced multi-set human + `BuiltDecks` (`eps`) grouped roster.

    Every non-empty set receives equal human share `(1 - effective_eps) / K`.
    Non-empty built-deck buckets share `effective_eps` equally across sets that
    currently hold built decks. Returns `(players, group_sizes, group_weights, digest)`.
    """
    if not (0.0 <= built_eps < 1.0):
        raise ValueError(f"built_eps must be in [0, 1), got {built_eps}")
    sets = tuple(pop for pop, items in human_by_set.items() if items)
    if not sets:
        raise ValueError("human_by_set must contain at least one non-empty set")

    players: list[managym.PlayerConfig] = []
    group_sizes: list[int] = []
    raw_weights: list[float] = []

    built_sets: list[tuple[Population, list[tuple[str, managym.Deck]]]] = []
    if built_buffer is not None and built_eps > 0.0:
        for pop in sets:
            entries = built_buffer.entries(pop)
            if entries:
                built_sets.append((pop, entries))

    eff_eps = built_eps if built_sets else 0.0
    human_weight = (1.0 - eff_eps) / len(sets)
    for pop in sets:
        items = human_by_set[pop]
        for entry_id, deck_obj in items:
            player = deck_obj.player()
            player.name = entry_id
            players.append(player)
        group_sizes.append(len(items))
        raw_weights.append(human_weight)

    if built_sets:
        built_weight = eff_eps / len(built_sets)
        for _, entries in built_sets:
            for entry_id, deck_obj in entries:
                player = deck_obj.player()
                player.name = entry_id
                players.append(player)
            group_sizes.append(len(entries))
            raw_weights.append(built_weight)

    digest = canonical_sha256(
        {
            "sets": list(sets),
            "built_eps": eff_eps,
            "group_sizes": group_sizes,
            "names": [p.name for p in players],
        }
    )
    return players, tuple(group_sizes), tuple(raw_weights), digest


def install_mixed_training_decks(
    collector: Any,
    human_by_set: Mapping[Population, Sequence[tuple[str, managym.Deck]]],
    built_buffer: BuiltDecksBuffer | None,
    *,
    built_eps: float = 0.25,
    same_group_prob: float = 0.0,
) -> dict[str, float]:
    """Install the `(1 - eps)` human / `eps` built roster into a live `Collector`."""
    players, group_sizes, group_weights, digest = build_mixed_roster(
        human_by_set, built_buffer, built_eps=built_eps
    )
    env = getattr(collector, "_env")
    env.set_training_decks(
        players,
        digest,
        sampling="uniform-independent-v1",
        group_sizes=group_sizes,
        group_weights=group_weights,
        same_group_prob=same_group_prob,
    )
    built_total = 0 if built_buffer is None else built_buffer.count()
    eff_eps = built_eps if (built_total > 0 and built_eps > 0.0) else 0.0
    return {
        "built_decks/buffer_size": float(built_total),
        "built_decks/effective_eps": float(eff_eps),
        "built_decks/roster_groups": float(len(group_sizes)),
    }


# ---------------------------------------------------------------------------
# Exact 5! WUBRG color-permutation symmetry across CatalogTokens


@dataclass(frozen=True)
class WubrgTokenSymmetry:
    """Exact `5! = 120` WUBRG color-permutation tables for `ProgramCatalog`.

    Permuting by `perm_id` applies `new_c = WUBRG_PERMS[perm_id][old_c]`:
    - Remaps categorical word indices for `Color::White..Color::Green` and
      basic land subtypes `Plains..Forest`.
    - Permutes the 5 leading `[W, U, B, R, G]` integer slots in every
      `ManaCost.cost`, `ManaCost.phyrexian`, and `Mana.mana` span.
    """

    word_remap: np.ndarray  # int64 [120, vocab_size]
    inv_perms: np.ndarray  # int64 [120, 5]
    array_field_words: frozenset[int]
    open_bracket_word: int
    int_word: int

    def find_color_array_starts(self, words: np.ndarray) -> np.ndarray:
        """Return token indices `s` where `numbers[s:s+5]` is a `[W,U,B,R,G]` array."""
        w = np.asarray(words, dtype=np.int64)
        n = len(w)
        if n < 7:
            return np.zeros(0, dtype=np.int64)
        starts: list[int] = []
        field_words = self.array_field_words
        bracket = self.open_bracket_word
        int_w = self.int_word
        # Fast scan over bracket positions rather than every token.
        bracket_pos = np.flatnonzero(w[1 : n - 5] == bracket) + 1
        for pos in bracket_pos.tolist():
            if int(w[pos - 1]) not in field_words:
                continue
            if (
                w[pos + 1] == int_w
                and w[pos + 2] == int_w
                and w[pos + 3] == int_w
                and w[pos + 4] == int_w
                and w[pos + 5] == int_w
            ):
                starts.append(pos + 1)
        return np.asarray(starts, dtype=np.int64)

    def permute_arrays(
        self,
        words: np.ndarray,
        numbers: np.ndarray,
        array_starts: np.ndarray,
        perm_id: int,
    ) -> tuple[np.ndarray, np.ndarray]:
        """Apply WUBRG permutation `perm_id` to `(words, numbers)` in NumPy."""
        if perm_id == 0:
            return words.copy(), numbers.copy()
        new_words = self.word_remap[perm_id, words]
        new_numbers = numbers.copy()
        if len(array_starts) > 0:
            inv = self.inv_perms[perm_id]
            idx = array_starts[:, None] + np.arange(5, dtype=np.int64)[None, :]
            src = array_starts[:, None] + inv[None, :]
            new_numbers[idx] = numbers[src]
        return new_words, new_numbers


_WUBRG_SYMMETRY_CACHE: dict[int, WubrgTokenSymmetry] = {}


def wubrg_token_symmetry(catalog: ProgramCatalog | None = None) -> WubrgTokenSymmetry:
    """Build the exact `5! = 120` WUBRG token symmetry table for `ProgramCatalog`."""
    cat = program_catalog() if catalog is None else catalog
    cached = _WUBRG_SYMMETRY_CACHE.get(id(cat))
    if cached is not None:
        return cached
    vocab_size = len(cat.words)
    base = np.arange(vocab_size, dtype=np.int64)
    word_remap = np.broadcast_to(base, (NUM_WUBRG_PERMS, vocab_size)).copy()

    color_groups: list[tuple[int, int, int, int, int]] = []
    # 1. Variant tokens: Color::White..Color::Green
    variant_kind = TOKEN_KINDS["variant"]
    variant_ids = [
        cat.words.get((variant_kind, int(managym.catalog_token_value(f"Color::{c}"))))
        for c in WUBRG_COLORS
    ]
    if all(idx is not None for idx in variant_ids):
        color_groups.append(tuple(int(idx) for idx in variant_ids))  # type: ignore[arg-type]

    # 2. Text tokens: Plains..Forest
    text_kind = TOKEN_KINDS["text"]
    basic_ids = [
        cat.words.get((text_kind, int(managym.catalog_token_value(b))))
        for b in WUBRG_BASICS
    ]
    if all(idx is not None for idx in basic_ids):
        color_groups.append(tuple(int(idx) for idx in basic_ids))  # type: ignore[arg-type]

    inv_perms = np.zeros((NUM_WUBRG_PERMS, 5), dtype=np.int64)
    for perm_id, perm in enumerate(WUBRG_PERMS):
        for old_c, new_c in enumerate(perm):
            inv_perms[perm_id, new_c] = old_c
        for group in color_groups:
            for old_c, new_c in enumerate(perm):
                word_remap[perm_id, group[old_c]] = group[new_c]

    field_kind = TOKEN_KINDS["field"]
    struct_kind = TOKEN_KINDS["structure"]
    int_kind = TOKEN_KINDS["integer"]

    array_field_words = frozenset(
        cat.words[(field_kind, int(managym.catalog_token_value(name)))]
        for name in ("cost", "phyrexian", "mana")
        if (field_kind, int(managym.catalog_token_value(name))) in cat.words
    )
    open_bracket_word = cat.words[(struct_kind, int(managym.catalog_token_value("[")))]
    int_word = cat.words[(int_kind, 0)]

    word_remap.setflags(write=False)
    inv_perms.setflags(write=False)
    result = WubrgTokenSymmetry(
        word_remap=word_remap,
        inv_perms=inv_perms,
        array_field_words=array_field_words,
        open_bracket_word=open_bracket_word,
        int_word=int_word,
    )
    _WUBRG_SYMMETRY_CACHE[id(cat)] = result
    return result


# ---------------------------------------------------------------------------
# 21D deck_stats + colored_sources (diagnostic yardstick & Check 4 ONLY)


def _extract_mana_sources(definition: Mapping[str, object]) -> np.ndarray:
    sources = np.zeros(6, dtype=np.float32)
    for ability in definition.get("mana_abilities") or ():
        if not isinstance(ability, Mapping):
            continue
        mana = ability.get("mana")
        if isinstance(mana, Mapping):
            vec = mana.get("mana")
            if isinstance(vec, Sequence) and len(vec) >= 6:
                for i in range(6):
                    if vec[i] > 0:
                        sources[i] = 1.0
    text = str(definition.get("text_box") or "")
    lower = text.lower()
    for output in re.findall(r"\badd ([^.;\n]+)", lower):
        for symbol in re.findall(r"\{([WUBRGC])\}", output.upper()):
            sources[_COLOR_INDEX[symbol]] = 1.0
        if (
            "mana of any color" in output
            or "mana of any one color" in output
            or "mana of any combination" in output
        ):
            sources[:5] = 1.0
    if "search your library for a basic land" in lower or (
        "search your library for up to two basic land" in lower
    ):
        sources[:5] = 1.0
    return sources


@cache
def catalog_card_features_21d() -> np.ndarray:
    """21D per-card heuristic features `[num_defs, 21]` for the diagnostic yardstick."""
    definitions = json.loads(managym.card_definitions_json())
    table = np.zeros((len(definitions), CARD_FEATURE_DIM_21D), dtype=np.float32)
    pip_index = {"White": 0, "Blue": 1, "Black": 2, "Red": 3, "Green": 4}
    for row, definition in zip(table, definitions, strict=True):
        types = definition["types"].get("types", ())
        is_land = "Land" in types
        row[5] = 1.0 if is_land else 0.0
        row[6] = 1.0 if "Creature" in types else 0.0
        row[7] = 1.0 if ("Instant" in types or "Sorcery" in types) else 0.0
        if not is_land:
            cost = definition.get("mana_cost") or {}
            bucket = min(5, max(1, cost.get("mana_value", 0))) - 1
            row[8 + bucket] = 1.0
            if cost:
                row[:5] = cost["cost"][:5]
                for pair in cost.get("hybrid", ()):
                    for color in pair:
                        if color in pip_index:
                            row[pip_index[color]] += 0.5
                for color in cost.get("monocolored_hybrid") or ():
                    if color in pip_index:
                        row[pip_index[color]] += 0.5
            if not row[:5].any():
                for color in definition.get("color_override") or ():
                    if color in pip_index:
                        row[pip_index[color]] = 1.0
        sources = _extract_mana_sources(definition)
        row[len(STATS_NAMES) : len(STATS_NAMES) + 6] = sources
        is_basic = "basic" in (definition.get("supertypes") or ())
        row[len(STATS_NAMES) + 6] = 1.0 if is_basic else 0.0
        row[len(STATS_NAMES) + 7] = 1.0 if sources[:5].sum() >= 2.0 else 0.0
    table.flags.writeable = False
    return table


def card_stats_and_sources_21d(cards: FormatCards) -> np.ndarray:
    """Per-card 21D `deck_stats + colored_sources` aligned to `FormatCards`."""
    out = catalog_card_features_21d()[cards.columns].copy()
    out.flags.writeable = False
    return out


def summarize_deck_20d(cards: FormatCards, decks: np.ndarray) -> np.ndarray:
    """20D deck summary (13D `deck_stats.summarize` + 6D sources + fixing)."""
    base = summarize(deck_stats(cards), decks)
    feat = card_stats_and_sources_21d(cards)
    full = decks.astype(np.float32, copy=False)
    sources = (full @ feat[:, len(STATS_NAMES) : len(STATS_NAMES) + 6]) / 17.0
    fixing = (full @ feat[:, len(STATS_NAMES) + 7 : len(STATS_NAMES) + 8]) / 17.0
    return np.concatenate((base, sources, fixing), axis=-1).astype(np.float32)


# ---------------------------------------------------------------------------
# Unseen Standard + Cube functional role benchmark (Check 4 — Bitter-Lesson test)


def read_cube_staple_names(path: Path) -> tuple[str, ...]:
    """Read card names from `.lf/wave/coverage/targets/cube-staples.tsv`."""
    if not path.is_file():
        return ()
    names: list[str] = []
    for raw in path.read_text(encoding="utf-8").splitlines():
        line = raw.strip()
        if not line or line.startswith("#") or line.lower().startswith("name\t"):
            continue
        first = line.split("\t", 1)[0].strip()
        if first:
            names.append(first)
    return tuple(dict.fromkeys(names))


def _classify_functional_role(definition: Mapping[str, object]) -> RoleName | None:
    types = set(definition.get("types", {}).get("types", ()))  # type: ignore[union-attr]
    if "Land" in types:
        return None
    text = str(definition.get("text_box") or "").lower()
    is_instant = "Instant" in types
    is_sorcery = "Sorcery" in types
    is_creature = "Creature" in types
    if (
        "destroy all" in text
        or "exile all" in text
        or "each creature gets -" in text
        or ("deals " in text and "damage to each creature" in text)
    ):
        return "sweeper"
    if (
        "search your library for a basic land" in text
        or "search your library for up to two basic land" in text
        or (
            not is_instant and not is_sorcery and bool(definition.get("mana_abilities"))
        )
    ):
        return "ramp"
    if is_instant and (
        ("target creature gets +" in text and "until end of turn" in text)
        or ("gains indestructible until end of turn" in text)
        or ("gains hexproof until end of turn" in text)
    ):
        return "trick"
    if (is_instant or is_sorcery) and (
        "destroy target" in text
        or "exile target" in text
        or ("deals " in text and "damage to target" in text)
        or "target creature gets -" in text
        or "return target creature" in text
    ):
        return "removal"
    if (is_instant or is_sorcery or is_creature) and (
        "draw a card" in text and "draw two" not in text and "draw three" not in text
    ):
        return "cantrip"
    return None


def unseen_role_examples(
    unseen_sets: Sequence[str],
    excluded_sets: Sequence[str],
    *,
    cube_path: Path | None = None,
) -> list[tuple[int, str, RoleName]]:
    """Return `(card_def_id, name, role)` on unseen Standard + Cube cards."""
    excluded_ids: set[int] = set()
    for set_code in excluded_sets:
        for row in managym.set_cards([set_code.lower()]):
            if row["eligibility"] == "eligible":
                excluded_ids.add(int(row["card_def_id"]))

    by_name, _, _ = catalog_card_index()
    candidate_ids: set[int] = set()
    for set_code in unseen_sets:
        for row in managym.set_cards([set_code.lower()]):
            if row["eligibility"] == "eligible" and row.get("kind") == "card":
                cid = int(row["card_def_id"])
                if cid not in excluded_ids:
                    candidate_ids.add(cid)

    if cube_path is not None:
        for name in read_cube_staple_names(cube_path):
            cid = by_name.get(name)
            if cid is not None and cid not in excluded_ids:
                candidate_ids.add(cid)

    definitions = json.loads(managym.card_definitions_json())
    out: list[tuple[int, str, RoleName]] = []
    for cid in sorted(candidate_ids):
        defn = definitions[cid]
        role = _classify_functional_role(defn)
        if role is not None:
            out.append((cid, str(defn.get("name", f"def-{cid}")), role))
    return out


def role_coherence_metrics(
    embeddings: np.ndarray,
    labels: Sequence[RoleName],
    *,
    folds: int = 5,
    l2: float = 1.0,
) -> dict[str, float]:
    """Stratified k-fold ridge linear-probe Macro-F1 + representation collapse diagnostics."""
    if len(embeddings) != len(labels) or len(labels) < folds:
        return {"macro_f1": 0.0, "accuracy": 0.0, "effective_rank": 0.0}
    x = np.asarray(embeddings, dtype=np.float64)
    mean = x.mean(axis=0, keepdims=True)
    std = x.std(axis=0, keepdims=True).clip(min=1e-6)
    x_norm = (x - mean) / std
    # Effective rank (Roy & Vetterli) of centered embeddings.
    _, svals, _ = np.linalg.svd(x_norm, full_matrices=False)
    p = (svals**2) / max(float(np.sum(svals**2)), 1e-12)
    p = p[p > 1e-12]
    eff_rank = float(np.exp(-np.sum(p * np.log(p))))

    classes = sorted(set(labels))
    cls_to_idx = {c: i for i, c in enumerate(classes)}
    y = np.asarray([cls_to_idx[c] for c in labels], dtype=np.int64)
    n_classes = len(classes)

    # Deterministic stratified fold assignment.
    fold_ids = np.zeros(len(y), dtype=np.int64)
    for c_idx in range(n_classes):
        members = np.flatnonzero(y == c_idx)
        for rank, idx in enumerate(members):
            fold_ids[idx] = rank % folds

    preds = np.zeros(len(y), dtype=np.int64)
    d = x_norm.shape[1]
    eye = l2 * np.eye(d + 1, dtype=np.float64)
    eye[-1, -1] = 0.0
    x_aug = np.concatenate((x_norm, np.ones((len(y), 1), dtype=np.float64)), axis=1)

    for f in range(folds):
        tr = fold_ids != f
        te = fold_ids == f
        if not np.any(te) or not np.any(tr):
            continue
        y_onehot = np.zeros((int(np.sum(tr)), n_classes), dtype=np.float64)
        y_onehot[np.arange(len(y_onehot)), y[tr]] = 1.0
        xt = x_aug[tr]
        w = np.linalg.solve(xt.T @ xt + eye, xt.T @ y_onehot)
        preds[te] = np.argmax(x_aug[te] @ w, axis=1)

    f1s: list[float] = []
    for c_idx in range(n_classes):
        tp = int(np.sum((preds == c_idx) & (y == c_idx)))
        fp = int(np.sum((preds == c_idx) & (y != c_idx)))
        fn = int(np.sum((preds != c_idx) & (y == c_idx)))
        denom = 2 * tp + fp + fn
        f1s.append(0.0 if denom == 0 else (2.0 * tp) / denom)
    return {
        "macro_f1": float(np.mean(f1s)),
        "accuracy": float(np.mean(preds == y)),
        "effective_rank": eff_rank,
        "count": float(len(y)),
        "class_counts": float(min(Counter(labels).values())),
    }
