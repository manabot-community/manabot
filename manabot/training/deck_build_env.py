"""Torch-free two-stage Limited deckbuilding environment, evolutionary operators, and WUBRG symmetry.

Data flow:
- `PoolBuildInfo` indexes one Limited pool's distinct nonbasic cards and copy counts,
  strictly separated from the 5 unlimited basic lands (`Plains..Forest`).
- `TwoStageLimitedBuildBatch` enforces two-stage legal deck construction:
  Stage 1 selects `N_nb` nonbasics from the pool (`min_nonbasics <= N_nb <= max_nonbasics`),
  and Stage 2 allocates `K_basics = 40 - N_nb` basic lands across WUBRG, checking every
  deck against `managym.format.Limited().available`, `can_stop`, `Limited().legal`, and
  `managym.check_decks` so greedy decoding never floods basics and `stop@40 = 100%`.
- `DeckSpec` and domain-general mutation/crossover operators (`mutate_spell_swap`,
  `mutate_mana_and_curve`, `mutate_sparse_basics`, `crossover_decks`, `random_exploratory_deck`)
  operate purely on legal pool/basic indices with zero card features or human decklists.
- `WubrgTokenSymmetry` builds exact `5! = 120` color-permutation tables over `CatalogTokens`.
- `deck_diagnostics`, `catalog_card_features_21d`, and functional-role probes are strictly
  diagnostic/evaluation instruments (never fed into the purely-learned `CatalogTokens` arms).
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
from manabot.belief.deck_stats import STATS_NAMES
from manabot.policy.input import ProgramCatalog, program_catalog
from manabot.pools import Pool, Population
from manabot.semantic.learning import TOKEN_KINDS
import managym

WUBRG_COLORS: tuple[str, ...] = ("White", "Blue", "Black", "Red", "Green")
WUBRG_BASICS: tuple[str, ...] = ("Plains", "Island", "Swamp", "Mountain", "Forest")
WUBRG_PERMS: tuple[tuple[int, int, int, int, int], ...] = tuple(permutations(range(5)))
NUM_WUBRG_PERMS = len(WUBRG_PERMS)  # 5! = 120

TARGET_DECK_SIZE = 40
DEFAULT_MIN_NONBASICS = 20
DEFAULT_MAX_NONBASICS = 32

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
        raw = pool.cards
    elif isinstance(pool, Mapping):
        raw = pool
    else:
        raw = dict(pool)
    basics = set(WUBRG_BASICS)
    return {
        str(k): int(v) for k, v in raw.items() if int(v) > 0 and str(k) not in basics
    }


def allocate_basics_largest_remainder(
    probs: np.ndarray, total_basics: int
) -> np.ndarray:
    """Deterministically convert WUBRG probabilities `[..., 5]` to integer counts summing to `total_basics`."""
    p = np.asarray(probs, dtype=np.float64)
    p = np.maximum(p, 0.0)
    s = p.sum(axis=-1, keepdims=True)
    p = np.where(s > 0.0, p / np.maximum(s, 1e-12), 0.2)
    single = p.ndim == 1
    if single:
        p = p[None, :]
    exact = p * float(total_basics)
    floors = np.floor(exact).astype(np.int64)
    rem = exact - floors
    out = floors.copy()
    for i in range(out.shape[0]):
        need = int(total_basics - out[i].sum())
        if need > 0:
            order = np.argsort(-rem[i], kind="stable")
            for idx in order[:need]:
                out[i, idx] += 1
        elif need < 0:
            order = np.argsort(rem[i], kind="stable")
            for idx in order[:-need]:
                if out[i, idx] > 0:
                    out[i, idx] -= 1
    return out[0] if single else out


# ---------------------------------------------------------------------------
# Compact pool & 40-card deck representation (pure indices, zero card features)


@dataclass(frozen=True)
class PoolBuildInfo:
    """Canonical nonbasic candidate index for one Limited pool."""

    pool_id: str
    nonbasic_names: tuple[str, ...]
    nonbasic_def_ids: tuple[int, ...]
    nonbasic_caps: tuple[int, ...]  # available copies in pool
    pool_cards: dict[str, int]
    total_nonbasics: int

    @classmethod
    def from_pool(
        cls,
        pool: Pool | managym.CardPool | Mapping[str, int],
        *,
        pool_id: str | None = None,
    ) -> "PoolBuildInfo":
        by_name, _, _ = catalog_card_index()
        basics = set(WUBRG_BASICS)
        cards = pool_to_counts(pool)
        names: list[str] = []
        def_ids: list[int] = []
        caps: list[int] = []
        for name in sorted(cards):
            cnt = int(cards[name])
            if cnt <= 0 or name in basics:
                continue
            cid = by_name.get(name)
            if cid is None:
                raise ValueError(f"unsupported card in pool: {name!r}")
            names.append(name)
            def_ids.append(cid)
            caps.append(cnt)
        pid = (
            pool_id
            if pool_id is not None
            else (pool.id if isinstance(pool, Pool) else "pool")
        )
        return cls(
            pool_id=pid,
            nonbasic_names=tuple(names),
            nonbasic_def_ids=tuple(def_ids),
            nonbasic_caps=tuple(caps),
            pool_cards=cards,
            total_nonbasics=int(sum(caps)),
        )


@dataclass(frozen=True)
class DeckSpec:
    """Compact 40-card legal build over a `PoolBuildInfo` (nonbasic counts + 5 WUBRG basics)."""

    nonbasic_counts: tuple[int, ...]
    basic_counts: tuple[int, int, int, int, int]

    @property
    def num_nonbasics(self) -> int:
        return int(sum(self.nonbasic_counts))

    @property
    def num_basics(self) -> int:
        return int(sum(self.basic_counts))

    @property
    def total_cards(self) -> int:
        return self.num_nonbasics + self.num_basics


def deck_spec_from_human_build(
    pool_info: PoolBuildInfo,
    human_build: Mapping[str, int],
    *,
    min_nonbasics: int = DEFAULT_MIN_NONBASICS,
    max_nonbasics: int = DEFAULT_MAX_NONBASICS,
) -> DeckSpec | None:
    """Convert a `Pool.human_build` into a `DeckSpec` if within nonbasic bounds with >=1 basic."""
    name_to_idx = {name: i for i, name in enumerate(pool_info.nonbasic_names)}
    nb = [0] * len(pool_info.nonbasic_names)
    bas = [0, 0, 0, 0, 0]
    basic_idx = {name: i for i, name in enumerate(WUBRG_BASICS)}
    for name, cnt in human_build.items():
        c = int(cnt)
        if c <= 0:
            continue
        if name in basic_idx:
            bas[basic_idx[name]] += c
        else:
            idx = name_to_idx.get(name)
            if idx is None or c > pool_info.nonbasic_caps[idx]:
                return None
            nb[idx] = c
    n_nb = sum(nb)
    n_bas = sum(bas)
    eff_max = min(max_nonbasics, pool_info.total_nonbasics)
    eff_min = min(min_nonbasics, eff_max)
    if not (eff_min <= n_nb <= eff_max) or n_bas <= 0:
        return None
    return DeckSpec(
        nonbasic_counts=tuple(nb),
        basic_counts=(bas[0], bas[1], bas[2], bas[3], bas[4]),
    )


def deck_spec_to_deck(
    pool_info: PoolBuildInfo, spec: DeckSpec, *, verify: bool = True
) -> managym.Deck:
    """Materialize a `DeckSpec` into a legal `managym.Deck` checked by `Limited` and engine."""
    main: dict[str, int] = {}
    for name, cnt, cap in zip(
        pool_info.nonbasic_names,
        spec.nonbasic_counts,
        pool_info.nonbasic_caps,
        strict=True,
    ):
        if cnt < 0 or cnt > cap:
            raise ValueError(f"{name}: count {cnt} exceeds pool cap {cap}")
        if cnt > 0:
            main[name] = int(cnt)
    for b_name, cnt in zip(WUBRG_BASICS, spec.basic_counts, strict=True):
        if cnt < 0:
            raise ValueError(f"{b_name}: negative basic count {cnt}")
        if cnt > 0:
            main[b_name] = int(cnt)
    side = {
        name: cnt - main.get(name, 0)
        for name, cnt in pool_info.pool_cards.items()
        if cnt > main.get(name, 0)
    }
    deck_obj = managym.Deck(main, side)
    if verify:
        issues = unscoped_limited().issues(
            deck_obj, pool=managym.CardPool(pool_info.pool_cards)
        )
        if issues:
            raise ValueError(f"illegal Limited deck: {issues}")
        deck_issues = managym.check_decks([deck_obj])[0]
        if deck_issues:
            raise ValueError(f"engine rejected built deck: {deck_issues[0].message}")
    return deck_obj


# ---------------------------------------------------------------------------
# Purely domain-general evolutionary & local swap operators (ZERO card features)


def _sample_sparse_basics(
    total_basics: int,
    rng: np.random.Generator,
    *,
    num_active: int | None = None,
) -> tuple[int, int, int, int, int]:
    """Allocate `total_basics` onto a random 2- or 3-basic subset via Dirichlet."""
    if total_basics <= 0:
        return (0, 0, 0, 0, 0)
    k = int(num_active) if num_active is not None else int(rng.choice([2, 2, 2, 3]))
    k = max(1, min(5, k))
    active = rng.choice(5, size=k, replace=False)
    weights = rng.dirichlet(np.full(k, 2.5, dtype=np.float64))
    probs = np.zeros(5, dtype=np.float64)
    probs[active] = weights
    counts = allocate_basics_largest_remainder(probs, total_basics)
    return (
        int(counts[0]),
        int(counts[1]),
        int(counts[2]),
        int(counts[3]),
        int(counts[4]),
    )


def _adjust_nonbasics_to_target(
    nb: list[int],
    caps: tuple[int, ...],
    target_nb: int,
    rng: np.random.Generator,
) -> list[int]:
    """Add or remove random legal nonbasic copies until `sum(nb) == target_nb`."""
    cur = sum(nb)
    while cur < target_nb:
        addable = [
            i for i, (c, cap) in enumerate(zip(nb, caps, strict=True)) if c < cap
        ]
        if not addable:
            break
        nb[int(addable[int(rng.integers(0, len(addable)))])] += 1
        cur += 1
    while cur > target_nb:
        removable = [i for i, c in enumerate(nb) if c > 0]
        if not removable:
            break
        nb[int(removable[int(rng.integers(0, len(removable)))])] -= 1
        cur -= 1
    return nb


def random_exploratory_deck(
    pool_info: PoolBuildInfo,
    rng: np.random.Generator,
    *,
    min_nonbasics: int = 22,
    max_nonbasics: int = 27,
) -> DeckSpec:
    """Sample a legal 40-card exploratory deck with sparse 2-3 basic land allocation."""
    eff_max = min(max_nonbasics, pool_info.total_nonbasics, TARGET_DECK_SIZE - 1)
    eff_min = min(min_nonbasics, eff_max)
    n_nb = int(rng.integers(eff_min, eff_max + 1))
    nb = _adjust_nonbasics_to_target(
        [0] * len(pool_info.nonbasic_caps), pool_info.nonbasic_caps, n_nb, rng
    )
    k_basics = TARGET_DECK_SIZE - sum(nb)
    basics = _sample_sparse_basics(k_basics, rng)
    return DeckSpec(nonbasic_counts=tuple(nb), basic_counts=basics)


def mutate_spell_swap(
    pool_info: PoolBuildInfo,
    spec: DeckSpec,
    rng: np.random.Generator,
    *,
    min_swaps: int = 1,
    max_swaps: int = 4,
) -> DeckSpec:
    """Swap `k` nonbasics between maindeck and sideboard, keeping basics fixed."""
    nb = list(spec.nonbasic_counts)
    caps = pool_info.nonbasic_caps
    k = int(rng.integers(min_swaps, max_swaps + 1))
    for _ in range(k):
        in_idx = [i for i, c in enumerate(nb) if c > 0]
        out_idx = [
            i for i, (c, cap) in enumerate(zip(nb, caps, strict=True)) if c < cap
        ]
        if not in_idx or not out_idx:
            break
        rem = int(in_idx[int(rng.integers(0, len(in_idx)))])
        # Avoid swapping a card directly back with itself if other options exist.
        add_pool = [i for i in out_idx if i != rem] or out_idx
        add = int(add_pool[int(rng.integers(0, len(add_pool)))])
        nb[rem] -= 1
        nb[add] += 1
    return DeckSpec(nonbasic_counts=tuple(nb), basic_counts=spec.basic_counts)


def mutate_mana_and_curve(
    pool_info: PoolBuildInfo,
    spec: DeckSpec,
    rng: np.random.Generator,
    *,
    min_nonbasics: int = DEFAULT_MIN_NONBASICS,
    max_nonbasics: int = DEFAULT_MAX_NONBASICS,
) -> DeckSpec:
    """Perturb land/spell split (`+-0..2`) and rebalance or prune WUBRG basics."""
    nb = list(spec.nonbasic_counts)
    bas = list(spec.basic_counts)
    eff_max = min(max_nonbasics, pool_info.total_nonbasics, TARGET_DECK_SIZE - 1)
    eff_min = min(min_nonbasics, eff_max)

    delta = int(rng.choice([-2, -1, 0, 0, 1, 2]))
    target_nb = int(np.clip(sum(nb) + delta, eff_min, eff_max))
    nb = _adjust_nonbasics_to_target(nb, pool_info.nonbasic_caps, target_nb, rng)
    target_bas = TARGET_DECK_SIZE - sum(nb)

    # Adjust total basics to match `target_bas`.
    while sum(bas) < target_bas:
        nonzero = [i for i, c in enumerate(bas) if c > 0]
        idx = (
            int(nonzero[int(rng.integers(0, len(nonzero)))])
            if (nonzero and rng.random() < 0.8)
            else int(rng.integers(0, 5))
        )
        bas[idx] += 1
    while sum(bas) > target_bas:
        nonzero = [i for i, c in enumerate(bas) if c > 0]
        if not nonzero:
            break
        bas[int(nonzero[int(rng.integers(0, len(nonzero)))])] -= 1

    # Either prune a small basic color to 0 (encouraging clean 2-color mana) or shift 1..4 basics.
    nonzero = [i for i, c in enumerate(bas) if c > 0]
    if len(nonzero) >= 3 and rng.random() < 0.45:
        smallest = min(nonzero, key=lambda i: bas[i])
        amt = bas[smallest]
        bas[smallest] = 0
        others = [i for i in nonzero if i != smallest]
        for _ in range(amt):
            bas[int(others[int(rng.integers(0, len(others)))])] += 1
    elif nonzero:
        shifts = int(rng.integers(1, min(5, max(2, target_bas))))
        for _ in range(shifts):
            src_pool = [i for i, c in enumerate(bas) if c > 0]
            if not src_pool:
                break
            src = int(src_pool[int(rng.integers(0, len(src_pool)))])
            dst_pool = [i for i in range(5) if i != src]
            dst = int(dst_pool[int(rng.integers(0, len(dst_pool)))])
            bas[src] -= 1
            bas[dst] += 1

    return DeckSpec(
        nonbasic_counts=tuple(nb),
        basic_counts=(bas[0], bas[1], bas[2], bas[3], bas[4]),
    )


def mutate_sparse_basics(
    pool_info: PoolBuildInfo,
    spec: DeckSpec,
    rng: np.random.Generator,
    *,
    min_nonbasics: int = DEFAULT_MIN_NONBASICS,
    max_nonbasics: int = DEFAULT_MAX_NONBASICS,
) -> DeckSpec:
    """Re-concentrate basics onto 2-3 colors + swap 2..5 nonbasics (escapes 5-color traps)."""
    swapped = mutate_spell_swap(pool_info, spec, rng, min_swaps=2, max_swaps=5)
    eff_max = min(max_nonbasics, pool_info.total_nonbasics, TARGET_DECK_SIZE - 1)
    eff_min = min(min_nonbasics, eff_max)
    delta = int(rng.choice([-1, 0, 0, 1]))
    target_nb = int(np.clip(swapped.num_nonbasics + delta, eff_min, eff_max))
    nb = _adjust_nonbasics_to_target(
        list(swapped.nonbasic_counts), pool_info.nonbasic_caps, target_nb, rng
    )
    k_basics = TARGET_DECK_SIZE - sum(nb)
    basics = _sample_sparse_basics(k_basics, rng)
    return DeckSpec(nonbasic_counts=tuple(nb), basic_counts=basics)


def crossover_decks(
    pool_info: PoolBuildInfo,
    parent_a: DeckSpec,
    parent_b: DeckSpec,
    rng: np.random.Generator,
    *,
    min_nonbasics: int = DEFAULT_MIN_NONBASICS,
    max_nonbasics: int = DEFAULT_MAX_NONBASICS,
) -> DeckSpec:
    """Combine two builds on the same pool: preserve shared nonbasics and blend basics."""
    nb = [
        min(a, b)
        for a, b in zip(parent_a.nonbasic_counts, parent_b.nonbasic_counts, strict=True)
    ]
    diff_slots: list[int] = []
    for i, (a, b) in enumerate(
        zip(parent_a.nonbasic_counts, parent_b.nonbasic_counts, strict=True)
    ):
        for _ in range(abs(a - b)):
            diff_slots.append(i)
    rng.shuffle(diff_slots)
    eff_max = min(max_nonbasics, pool_info.total_nonbasics, TARGET_DECK_SIZE - 1)
    eff_min = min(min_nonbasics, eff_max)
    target_nb = int(
        np.clip(
            parent_a.num_nonbasics if rng.random() < 0.5 else parent_b.num_nonbasics,
            eff_min,
            eff_max,
        )
    )
    for i in diff_slots:
        if sum(nb) >= target_nb:
            break
        if nb[i] < pool_info.nonbasic_caps[i]:
            nb[i] += 1
    nb = _adjust_nonbasics_to_target(nb, pool_info.nonbasic_caps, target_nb, rng)
    k_basics = TARGET_DECK_SIZE - sum(nb)
    w = float(rng.uniform(0.25, 0.75))
    blended = w * np.asarray(parent_a.basic_counts, dtype=np.float64) + (
        1.0 - w
    ) * np.asarray(parent_b.basic_counts, dtype=np.float64)
    counts = allocate_basics_largest_remainder(blended, k_basics)
    return DeckSpec(
        nonbasic_counts=tuple(nb),
        basic_counts=(
            int(counts[0]),
            int(counts[1]),
            int(counts[2]),
            int(counts[3]),
            int(counts[4]),
        ),
    )


# ---------------------------------------------------------------------------
# Batched two-stage Limited deck construction environment (`Limited.available` / `can_stop`)


@dataclass
class TwoStageLimitedBuildBatch:
    """Vectorized two-stage Limited builder strictly backed by `managym.format.Limited`.

    Stage 1 candidates occupy `0..max_nonbasics-1` (NEVER containing basic lands!).
    Stage 2 allocates exact `K_basics = 40 - n_nb` copies of the 5 basic lands
    (`Plains..Forest`), stepping through `Limited().available` and `can_stop`
    so every constructed deck hits exact 40 cards (`stop@40 = 100%`) and passes
    `Limited().legal` + `managym.check_decks`.
    """

    batch_size: int
    max_candidates: int  # max distinct nonbasics across rows
    min_nonbasics: int
    max_nonbasics: int
    target_deck_size: int
    # Per-row pool metadata
    pool_infos: tuple[PoolBuildInfo, ...]
    # Nonbasic candidate arrays `[B, M_nb]`
    cand_def_ids: np.ndarray  # int64 [B, M_nb]
    cand_valid: np.ndarray  # bool [B, M_nb]
    cand_caps: np.ndarray  # int32 [B, M_nb]
    # Dense catalog-indexed arrays for exact `Limited().available` calls
    pools_dense: np.ndarray  # int32 [B, num_defs]
    decks_dense: np.ndarray  # int32 [B, num_defs]
    # Stage 1 dynamic state
    in_deck_nb: np.ndarray  # int32 [B, M_nb]
    nb_sizes: np.ndarray  # int32 [B]
    stage1_done: np.ndarray  # bool [B]
    # Stage 2 basic land counts `[B, 5]`
    basic_counts: np.ndarray  # int32 [B, 5]
    # Distinct catalog definition IDs across the batch (5 basics first at `0..4`, then nonbasics)
    unique_def_ids: tuple[int, ...]
    cand_unique_idx: np.ndarray  # int64 [B, M_nb]

    @classmethod
    def from_pools(
        cls,
        pools: Sequence[Pool | managym.CardPool | Mapping[str, int] | PoolBuildInfo],
        *,
        min_nonbasics: int = DEFAULT_MIN_NONBASICS,
        max_nonbasics: int = DEFAULT_MAX_NONBASICS,
        target_deck_size: int = TARGET_DECK_SIZE,
    ) -> "TwoStageLimitedBuildBatch":
        if not pools:
            raise ValueError("TwoStageLimitedBuildBatch requires at least one pool")
        if target_deck_size != 40:
            raise ValueError("Limited decks must target 40 cards")
        _, _, num_defs = catalog_card_index()
        basics = basic_land_def_ids()

        infos = tuple(
            p if isinstance(p, PoolBuildInfo) else PoolBuildInfo.from_pool(p)
            for p in pools
        )
        batch_size = len(infos)
        pools_dense = np.zeros((batch_size, num_defs), dtype=np.int32)
        unique_map: dict[int, int] = {}
        for def_id in basics:
            unique_map[def_id] = len(unique_map)

        for b, info in enumerate(infos):
            for def_id, cap in zip(
                info.nonbasic_def_ids, info.nonbasic_caps, strict=True
            ):
                pools_dense[b, def_id] += cap
                unique_map.setdefault(def_id, len(unique_map))

        max_cands = max(1, max(len(info.nonbasic_def_ids) for info in infos))
        cand_def_ids = np.full((batch_size, max_cands), -1, dtype=np.int64)
        cand_valid = np.zeros((batch_size, max_cands), dtype=bool)
        cand_caps = np.zeros((batch_size, max_cands), dtype=np.int32)
        cand_unique_idx = np.zeros((batch_size, max_cands), dtype=np.int64)

        for b, info in enumerate(infos):
            for m, (def_id, cap) in enumerate(
                zip(info.nonbasic_def_ids, info.nonbasic_caps, strict=True)
            ):
                cand_def_ids[b, m] = def_id
                cand_valid[b, m] = True
                cand_caps[b, m] = cap
                cand_unique_idx[b, m] = unique_map[def_id]

        return cls(
            batch_size=batch_size,
            max_candidates=max_cands,
            min_nonbasics=min_nonbasics,
            max_nonbasics=max_nonbasics,
            target_deck_size=target_deck_size,
            pool_infos=infos,
            cand_def_ids=cand_def_ids,
            cand_valid=cand_valid,
            cand_caps=cand_caps,
            pools_dense=pools_dense,
            decks_dense=np.zeros((batch_size, num_defs), dtype=np.int32),
            in_deck_nb=np.zeros((batch_size, max_cands), dtype=np.int32),
            nb_sizes=np.zeros(batch_size, dtype=np.int32),
            stage1_done=np.zeros(batch_size, dtype=bool),
            basic_counts=np.zeros((batch_size, 5), dtype=np.int32),
            unique_def_ids=tuple(unique_map.keys()),
            cand_unique_idx=cand_unique_idx,
        )

    def stage1_legal_state(
        self,
    ) -> tuple[np.ndarray, np.ndarray, np.ndarray, np.ndarray]:
        """Return `(cand_remaining [B,M], card_mask [B,M], can_stop_nb [B], must_stop_nb [B])`.

        Queries `managym.format.Limited().available` on every step so every nonbasic
        selection respects pool multiplicity limits.
        """
        avail_dense, _ = unscoped_limited().available(
            self.decks_dense, max_cards=self.target_deck_size, pools=self.pools_dense
        )
        safe_ids = np.where(self.cand_valid, self.cand_def_ids, 0)
        rows = np.arange(self.batch_size)[:, None]
        cand_remaining = np.where(
            self.cand_valid, avail_dense[rows, safe_ids], 0
        ).astype(np.int32)
        cand_remaining = np.where(self.stage1_done[:, None], 0, cand_remaining)

        card_mask = (cand_remaining > 0) & (~self.stage1_done[:, None])
        has_any_card = np.any(card_mask, axis=1)
        at_min = self.nb_sizes >= self.min_nonbasics
        at_max = self.nb_sizes >= self.max_nonbasics
        must_stop_nb = (~self.stage1_done) & (at_max | (~has_any_card))
        can_stop_nb = (~self.stage1_done) & (at_min | must_stop_nb)
        return cand_remaining, card_mask, can_stop_nb, must_stop_nb

    def step_stage1(self, stop_flags: np.ndarray, card_actions: np.ndarray) -> None:
        """Apply one Stage 1 step (`stop_flags[b]=True` ends Stage 1, else adds nonbasic `card_actions[b]`)."""
        stops = np.asarray(stop_flags, dtype=bool)
        acts = np.asarray(card_actions, dtype=np.int64)
        for b in range(self.batch_size):
            if self.stage1_done[b]:
                continue
            if stops[b]:
                self.stage1_done[b] = True
                continue
            act = int(acts[b])
            if not (0 <= act < self.max_candidates and self.cand_valid[b, act]):
                raise ValueError(f"row {b}: invalid Stage 1 nonbasic action {act}")
            if self.in_deck_nb[b, act] >= self.cand_caps[b, act]:
                raise ValueError(f"row {b}: exceeded pool cap on nonbasic {act}")
            def_id = int(self.cand_def_ids[b, act])
            self.decks_dense[b, def_id] += 1
            self.in_deck_nb[b, act] += 1
            self.nb_sizes[b] += 1

    def apply_stage2_basics(self, basic_counts: np.ndarray) -> None:
        """Apply exact Stage 2 basic-land counts `[B, 5]` and verify `Limited.available`/`can_stop`."""
        counts = np.asarray(basic_counts, dtype=np.int32)
        if counts.shape != (self.batch_size, 5):
            raise ValueError(
                f"expected basic_counts shape ({self.batch_size}, 5), got {counts.shape}"
            )
        basics = basic_land_def_ids()
        limited = unscoped_limited()
        for b in range(self.batch_size):
            expected_basics = self.target_deck_size - int(self.nb_sizes[b])
            if int(counts[b].sum()) != expected_basics or bool(np.any(counts[b] < 0)):
                raise ValueError(
                    f"row {b}: basic counts {counts[b].tolist()} must be >=0 and sum to {expected_basics}"
                )
            for c_idx, def_id in enumerate(basics):
                n_add = int(counts[b, c_idx])
                if n_add > 0:
                    self.decks_dense[b, def_id] += n_add
            self.basic_counts[b] = counts[b]
        _, can_stop = limited.available(
            self.decks_dense, max_cards=self.target_deck_size, pools=self.pools_dense
        )
        if not bool(np.all(can_stop)):
            bad = np.flatnonzero(~np.asarray(can_stop, dtype=bool)).tolist()
            raise ValueError(
                f"Stage 2 decks failed Limited.available can_stop on rows {bad}"
            )

    def to_specs(self) -> list[DeckSpec]:
        specs: list[DeckSpec] = []
        for b, info in enumerate(self.pool_infos):
            m = len(info.nonbasic_def_ids)
            nb = tuple(int(self.in_deck_nb[b, i]) for i in range(m))
            bc = tuple(int(self.basic_counts[b, c]) for c in range(5))
            specs.append(
                DeckSpec(
                    nonbasic_counts=nb,
                    basic_counts=(bc[0], bc[1], bc[2], bc[3], bc[4]),
                )
            )
        return specs

    def to_decks(self, *, verify: bool = True) -> list[managym.Deck]:
        """Materialize all rows into admitted 40-card `managym.Deck` objects."""
        limited = unscoped_limited()
        if verify:
            legal = limited.legal(self.decks_dense, pools=self.pools_dense)
            if not bool(np.all(legal)):
                bad = np.flatnonzero(~legal).tolist()
                raise ValueError(f"illegal Limited decks produced on rows {bad}")
        decks = [
            deck_spec_to_deck(info, spec, verify=False)
            for info, spec in zip(self.pool_infos, self.to_specs(), strict=True)
        ]
        if verify:
            issues = managym.check_decks(decks)
            bad_issues = [(i, iss) for i, iss in enumerate(issues) if iss]
            if bad_issues:
                first_i, first_iss = bad_issues[0]
                raise ValueError(
                    f"engine rejected built deck {first_i}: {first_iss[0].message}"
                )
        return decks


# ---------------------------------------------------------------------------
# Per-set self-play EliteDeckBuffer (ZERO human decklists)


@dataclass
class EliteDeckBuffer:
    """Per-set bounded FIFO ring buffer of self-play tournament winning decks."""

    populations: tuple[Population, ...]
    capacity_per_set: int = 128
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
        tag_prefix: str = "elite",
    ) -> int:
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
            bucket.append(
                (f"{tag_prefix}:{population.lower()}:{self._total_added}", deck_obj)
            )
            added += 1
        return added

    def sample(
        self, population: Population, rng: np.random.Generator
    ) -> managym.Deck | None:
        bucket = self._decks[population]
        if not bucket:
            return None
        return bucket[int(rng.integers(0, len(bucket)))][1]

    def count(self, population: Population | None = None) -> int:
        if population is not None:
            return len(self._decks[population])
        return sum(len(q) for q in self._decks.values())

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
    def from_state(cls, payload: Mapping[str, Any]) -> "EliteDeckBuffer":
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


# ---------------------------------------------------------------------------
# Exact 5! WUBRG color-permutation symmetry across CatalogTokens


@dataclass(frozen=True)
class WubrgTokenSymmetry:
    """Exact `5! = 120` WUBRG color-permutation tables for `ProgramCatalog`."""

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
    variant_kind = TOKEN_KINDS["variant"]
    variant_ids = [
        cat.words.get((variant_kind, int(managym.catalog_token_value(f"Color::{c}"))))
        for c in WUBRG_COLORS
    ]
    if all(idx is not None for idx in variant_ids):
        color_groups.append(tuple(int(idx) for idx in variant_ids))  # type: ignore[arg-type]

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
# Diagnostics & Check 3 representation probes (NEVER fed to purely-learned models)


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
    """21D per-card features `[num_defs, 21]` strictly for diagnostics & Check 3 yardstick."""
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
    out = catalog_card_features_21d()[cards.columns].copy()
    out.flags.writeable = False
    return out


def deck_diagnostics(decks: Sequence[managym.Deck]) -> dict[str, float]:
    """Compute deck-structure and mana-source-to-pip alignment diagnostics (logging only)."""
    if not decks:
        return {}
    by_name, _, _ = catalog_card_index()
    feats = catalog_card_features_21d()
    src_off = len(STATS_NAMES)
    basics_set = set(WUBRG_BASICS)

    sizes: list[int] = []
    lands: list[int] = []
    basics: list[int] = []
    colors_used: list[int] = []
    pip_cosines: list[float] = []
    pip_l1_aligns: list[float] = []
    pip_covered_3src: list[float] = []
    stop_40 = 0

    for d in decks:
        total = sum(d.main.values())
        sizes.append(total)
        if total == 40:
            stop_40 += 1
        land_n = 0
        basic_n = 0
        pips = np.zeros(5, dtype=np.float64)
        sources = np.zeros(5, dtype=np.float64)
        for name, cnt in d.main.items():
            if name in basics_set:
                basic_n += cnt
            cid = by_name.get(name)
            if cid is None:
                continue
            row = feats[cid]
            sources += row[src_off : src_off + 5] * cnt
            if row[5] > 0.5:
                land_n += cnt
            else:
                pips += row[:5] * cnt
        lands.append(land_n)
        basics.append(basic_n)
        colors_used.append(int(np.sum(pips > 0.0)))
        pip_sum = float(pips.sum())
        src_sum = float(sources.sum())
        if pip_sum > 0.0 and src_sum > 0.0:
            p_norm = pips / pip_sum
            s_norm = sources / src_sum
            denom = float(np.linalg.norm(p_norm) * np.linalg.norm(s_norm))
            pip_cosines.append(float(np.dot(p_norm, s_norm) / max(denom, 1e-12)))
            pip_l1_aligns.append(float(1.0 - 0.5 * np.abs(p_norm - s_norm).sum()))
            covered = float(pips[sources >= 3.0].sum()) / pip_sum
            pip_covered_3src.append(covered)
        else:
            pip_cosines.append(0.0)
            pip_l1_aligns.append(0.0)
            pip_covered_3src.append(0.0)

    return {
        "build/mean_deck_size": float(np.mean(sizes)),
        "build/stop_at_40_rate": float(stop_40 / len(decks)),
        "build/mean_land_count": float(np.mean(lands)),
        "build/mean_basic_count": float(np.mean(basics)),
        "build/mean_spell_colors": float(np.mean(colors_used)),
        "build/mana_pip_cosine": float(np.mean(pip_cosines)),
        "build/mana_pip_l1_align": float(np.mean(pip_l1_aligns)),
        "build/pip_covered_3src_rate": float(np.mean(pip_covered_3src)),
    }


def read_cube_staple_names(path: Path) -> tuple[str, ...]:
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
    """Stratified k-fold ridge linear-probe Macro-F1 + effective-rank diagnostics."""
    if len(embeddings) != len(labels) or len(labels) < folds:
        return {"macro_f1": 0.0, "accuracy": 0.0, "effective_rank": 0.0}
    x = np.asarray(embeddings, dtype=np.float64)
    mean = x.mean(axis=0, keepdims=True)
    std = x.std(axis=0, keepdims=True).clip(min=1e-6)
    x_norm = (x - mean) / std
    _, svals, _ = np.linalg.svd(x_norm, full_matrices=False)
    p = (svals**2) / max(float(np.sum(svals**2)), 1e-12)
    p = p[p > 1e-12]
    eff_rank = float(np.exp(-np.sum(p * np.log(p))))

    classes = sorted(set(labels))
    cls_to_idx = {c: i for i, c in enumerate(classes)}
    y = np.asarray([cls_to_idx[c] for c in labels], dtype=np.int64)
    n_classes = len(classes)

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
