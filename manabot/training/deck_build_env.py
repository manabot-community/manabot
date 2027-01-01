"""Torch-free Limited deckbuilding environment, macro-profile targets, and diagnostics.

Data flow:
- `PoolBuildInfo` indexes one Limited pool's distinct nonbasic cards and copy counts,
  strictly separated from the 5 unlimited basic lands (`Plains..Forest`).
- `COLOR_PLANS` defines 26 canonical WUBRG color-plan subsets (Rung 0 training target).
- `infer_deck_macro_profile` extracts a 14D continuous macro-profile vector (5D WUBRG
  pip share + 1D total land fraction + 5D MV curve mix + 3D type mix) used strictly as
  Rung 1 training supervision and Rung 2 latent-plan linear-probe evaluation (NEVER fed
  as model input at inference).
- `TwoStageLimitedBuildBatch` enforces legal 40-card Limited construction via
  `managym.format.Limited().available`, `can_stop`, `Limited().legal`, and `check_decks`:
  Stage 1 selects `N_nb` nonbasics (`min_nonbasics <= N_nb <= max_nonbasics`),
  and Stage 2 allocates `K_basics = 40 - N_nb` basic lands across WUBRG (`stop@40 = 100%`).
- Zero-human exploratory operators (`sample_two_color_core_deck`, `mutate_spell_swap`,
  `mutate_mana_and_curve`, `crossover_decks`) support Phase B ExIt self-play.
- `deck_diagnostics`, `linear_probe_latent_z`, `catalog_card_features_21d`, and
  functional-role probes are strictly evaluation/diagnostic instruments.
"""

from __future__ import annotations

from collections import Counter, deque
from collections.abc import Mapping, Sequence
from dataclasses import dataclass, field
from functools import cache
from itertools import combinations, permutations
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
WUBRG_LETTERS: tuple[str, ...] = ("W", "U", "B", "R", "G")
WUBRG_BASICS: tuple[str, ...] = ("Plains", "Island", "Swamp", "Mountain", "Forest")
BASIC_SET: frozenset[str] = frozenset(WUBRG_BASICS)
WUBRG_PERMS: tuple[tuple[int, int, int, int, int], ...] = tuple(permutations(range(5)))
NUM_WUBRG_PERMS = len(WUBRG_PERMS)  # 5! = 120

_COLOR_NAME_TO_IDX: dict[str, int] = {c: i for i, c in enumerate(WUBRG_COLORS)}
_COLOR_LETTER_TO_IDX: dict[str, int] = {c: i for i, c in enumerate(WUBRG_LETTERS)}

# 26 canonical color plans: 5 mono + 10 pairs + 10 triples (2c+splash) + 1 4+/5-color.
COLOR_PLANS: tuple[tuple[int, ...], ...] = (
    *((c,) for c in range(5)),
    *combinations(range(5), 2),
    *combinations(range(5), 3),
    (0, 1, 2, 3, 4),
)
NUM_COLOR_PLANS = len(COLOR_PLANS)  # 26
COLOR_PLAN_TO_IDX: dict[frozenset[int], int] = {
    frozenset(plan): idx for idx, plan in enumerate(COLOR_PLANS)
}
COLOR_PLAN_MASKS = np.zeros((NUM_COLOR_PLANS, 5), dtype=np.float32)
COLOR_PLAN_SIZES = np.zeros(NUM_COLOR_PLANS, dtype=np.int64)
for _plan_idx, _plan in enumerate(COLOR_PLANS):
    for _c in _plan:
        COLOR_PLAN_MASKS[_plan_idx, _c] = 1.0
    COLOR_PLAN_SIZES[_plan_idx] = len(_plan)
COLOR_PLAN_MASKS.setflags(write=False)
COLOR_PLAN_SIZES.setflags(write=False)

# 14D continuous macro-profile layout (Rung 1 target + Rung 2 linear probe):
# [0..4] WUBRG spell-pip share (simplex)
# [5]    total land fraction: (total_lands - 12.0) / 10.0 clipped to [0, 1]
# [6..10] 5-bucket MV mix: [MV<=1, MV==2, MV==3, MV==4, MV>=5] (simplex)
# [11..13] 3-bucket type mix: [Creature, Instant/Sorcery, Other nonland perm] (simplex)
MACRO_PROFILE_DIM = 14
PROFILE_COLOR_SLICE = slice(0, 5)
PROFILE_LAND_IDX = 5
PROFILE_CURVE_SLICE = slice(6, 11)
PROFILE_TYPE_SLICE = slice(11, 14)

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


# ---------------------------------------------------------------------------
# Printed rules facts per card (used ONLY for diagnostics, supervision targets,
# and zero-human exploratory candidate generation — NEVER fed to neural models)


@dataclass(frozen=True)
class CardRulesFacts:
    """Printed rules facts for one catalog card (zero card-power signal)."""

    name: str
    def_id: int
    is_land: bool
    is_basic: bool
    is_creature: bool
    is_spell_nonperm: bool  # Instant or Sorcery
    mana_value: int
    all_pips: tuple[float, float, float, float, float]
    required_pips: tuple[float, float, float, float, float]
    required_colors: frozenset[int]
    hybrid_groups: tuple[frozenset[int], ...]
    produced_colors: tuple[bool, bool, bool, bool, bool]
    is_fixing: bool

    def castable_in(self, allowed: frozenset[int] | set[int]) -> bool:
        if not self.required_colors.issubset(allowed):
            return False
        return all(bool(group & allowed) for group in self.hybrid_groups)

    def off_color_pips(self, allowed: frozenset[int] | set[int]) -> float:
        total = sum(
            self.required_pips[c]
            for c in range(5)
            if c not in allowed and self.required_pips[c] > 0.0
        )
        for group in self.hybrid_groups:
            if not (group & allowed):
                total += 1.0
        return total


def _extract_produced_colors(definition: Mapping[str, Any]) -> tuple[bool, ...]:
    sources = [False, False, False, False, False]
    for ability in definition.get("mana_abilities") or ():
        if not isinstance(ability, Mapping):
            continue
        mana = ability.get("mana")
        if isinstance(mana, Mapping):
            vec = mana.get("mana")
            if isinstance(vec, Sequence) and len(vec) >= 5:
                for i in range(5):
                    if vec[i] > 0:
                        sources[i] = True
    text = str(definition.get("text_box") or "")
    lower = text.lower()
    for output in re.findall(r"\badd ([^.;\n]+)", lower):
        for symbol in re.findall(r"\{([WUBRG])\}", output.upper()):
            sources[_COLOR_LETTER_TO_IDX[symbol]] = True
        if (
            "mana of any color" in output
            or "mana of any one color" in output
            or "mana of any combination" in output
        ):
            sources = [True, True, True, True, True]
    if "search your library for a basic land" in lower or (
        "search your library for up to two basic land" in lower
    ):
        sources = [True, True, True, True, True]
    return tuple(sources)


@cache
def catalog_card_rules_facts() -> tuple[dict[str, CardRulesFacts], dict[int, CardRulesFacts]]:
    """Cached printed-rules facts indexed by name and by `card_def_id`."""
    definitions = json.loads(managym.card_definitions_json())
    by_name_id, _, _ = catalog_card_index()
    by_name: dict[str, CardRulesFacts] = {}
    by_id: dict[int, CardRulesFacts] = {}
    for name, cid in by_name_id.items():
        defn = definitions[cid]
        types = set((defn.get("types") or {}).get("types", ()))
        is_land = "Land" in types
        is_basic = "basic" in (defn.get("supertypes") or ()) or name in BASIC_SET
        is_creature = "Creature" in types
        is_spell_nonperm = ("Instant" in types) or ("Sorcery" in types)
        all_pips = [0.0, 0.0, 0.0, 0.0, 0.0]
        req_pips = [0.0, 0.0, 0.0, 0.0, 0.0]
        req_colors: set[int] = set()
        hybrid_groups: list[frozenset[int]] = []
        mana_value = 0
        if not is_land:
            cost = defn.get("mana_cost") or {}
            mana_value = int(cost.get("mana_value", 0))
            vec = cost.get("cost") or (0, 0, 0, 0, 0)
            for i in range(5):
                if vec[i] > 0:
                    all_pips[i] += float(vec[i])
                    req_pips[i] += float(vec[i])
                    req_colors.add(i)
            for pair in cost.get("hybrid") or ():
                group = frozenset(
                    _COLOR_NAME_TO_IDX[c] for c in pair if c in _COLOR_NAME_TO_IDX
                )
                if group:
                    hybrid_groups.append(group)
                    for idx in group:
                        all_pips[idx] += 0.5
            for color in cost.get("monocolored_hybrid") or ():
                if color in _COLOR_NAME_TO_IDX:
                    all_pips[_COLOR_NAME_TO_IDX[color]] += 0.5
            if not any(all_pips):
                for color in defn.get("color_override") or ():
                    if color in _COLOR_NAME_TO_IDX:
                        idx = _COLOR_NAME_TO_IDX[color]
                        all_pips[idx] = 1.0
                        req_pips[idx] = 1.0
                        req_colors.add(idx)
        produced = _extract_produced_colors(defn)
        facts = CardRulesFacts(
            name=name,
            def_id=cid,
            is_land=is_land,
            is_basic=is_basic,
            is_creature=is_creature,
            is_spell_nonperm=is_spell_nonperm,
            mana_value=mana_value,
            all_pips=(all_pips[0], all_pips[1], all_pips[2], all_pips[3], all_pips[4]),
            required_pips=(
                req_pips[0],
                req_pips[1],
                req_pips[2],
                req_pips[3],
                req_pips[4],
            ),
            required_colors=frozenset(req_colors),
            hybrid_groups=tuple(hybrid_groups),
            produced_colors=(
                produced[0],
                produced[1],
                produced[2],
                produced[3],
                produced[4],
            ),
            is_fixing=sum(produced) >= 2,
        )
        by_name[name] = facts
        by_id[cid] = facts
    return by_name, by_id


def pool_to_counts(pool: Pool | managym.CardPool | Mapping[str, int]) -> dict[str, int]:
    """Extract nonbasic card counts from a `Pool`, `CardPool`, or name->count mapping."""
    raw = pool.cards if isinstance(pool, (Pool, managym.CardPool)) else pool
    return {
        str(k): int(v) for k, v in raw.items() if int(v) > 0 and str(k) not in BASIC_SET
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
    nonbasic_caps: tuple[int, ...]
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
        cards = pool_to_counts(pool)
        names: list[str] = []
        def_ids: list[int] = []
        caps: list[int] = []
        for name in sorted(cards):
            cnt = int(cards[name])
            if cnt <= 0 or name in BASIC_SET:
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


def infer_deck_color_plan(pool_info: PoolBuildInfo, spec: DeckSpec) -> int:
    """Infer the canonical `0..25` color-plan label for a target `DeckSpec` (Rung 0 supervision)."""
    _, by_id = catalog_card_rules_facts()
    req_pips = np.zeros(5, dtype=np.float64)
    all_pips = np.zeros(5, dtype=np.float64)
    for cid, cnt in zip(pool_info.nonbasic_def_ids, spec.nonbasic_counts, strict=True):
        if cnt <= 0:
            continue
        facts = by_id.get(cid)
        if facts is None or facts.is_land:
            continue
        for c in range(5):
            req_pips[c] += facts.required_pips[c] * cnt
            all_pips[c] += facts.all_pips[c] * cnt

    active = {
        c
        for c in range(5)
        if spec.basic_counts[c] > 0 or req_pips[c] >= 2.0
    }
    if not active:
        active = {c for c in range(5) if req_pips[c] > 0.0}
    if not active:
        active = {c for c in range(5) if all_pips[c] > 0.0}
    if not active:
        return COLOR_PLAN_TO_IDX[frozenset((0, 1))]
    if len(active) >= 4:
        return NUM_COLOR_PLANS - 1
    return COLOR_PLAN_TO_IDX[frozenset(active)]


def infer_deck_macro_profile(pool_info: PoolBuildInfo, spec: DeckSpec) -> np.ndarray:
    """Extract continuous 14D macro-profile target for a target `DeckSpec`.

    Layout (`float32[14]`):
    - `[0:5]`: soft WUBRG spell-pip share (falling back to basic share if colorless)
    - `[5]`: total land fraction `(total_lands - 12.0) / 10.0` clipped to `[0, 1]`
    - `[6:11]`: 5-bucket MV mix of nonland spells (`<=1, 2, 3, 4, >=5`)
    - `[11:14]`: 3-bucket type mix of nonland spells (`Creature, Instant/Sorcery, Other perm`)

    Used strictly for Rung 1 training supervision and Rung 2 linear-probe diagnostics;
    NEVER passed as an input feature at inference.
    """
    _, by_id = catalog_card_rules_facts()
    pips = np.zeros(5, dtype=np.float64)
    curve = np.zeros(5, dtype=np.float64)
    types = np.zeros(3, dtype=np.float64)
    total_lands = float(spec.num_basics)
    req_colors: set[int] = set()

    for cid, cnt in zip(pool_info.nonbasic_def_ids, spec.nonbasic_counts, strict=True):
        if cnt <= 0:
            continue
        facts = by_id.get(cid)
        if facts is None:
            continue
        if facts.is_land:
            total_lands += float(cnt)
            continue
        req_colors.update(facts.required_colors)
        for c in range(5):
            pips[c] += facts.required_pips[c] * cnt
        mv_bucket = min(5, max(1, facts.mana_value)) - 1
        curve[mv_bucket] += float(cnt)
        if facts.is_creature:
            types[0] += float(cnt)
        elif facts.is_spell_nonperm:
            types[1] += float(cnt)
        else:
            types[2] += float(cnt)

    # Resolve hybrid pips onto active required colors when present.
    for cid, cnt in zip(pool_info.nonbasic_def_ids, spec.nonbasic_counts, strict=True):
        if cnt <= 0:
            continue
        facts = by_id.get(cid)
        if facts is None or facts.is_land:
            continue
        for group in facts.hybrid_groups:
            overlap = group & req_colors
            targets = overlap if overlap else group
            share = 1.0 / len(targets)
            for c in targets:
                pips[c] += share * cnt

    out = np.zeros(MACRO_PROFILE_DIM, dtype=np.float32)
    pip_sum = float(pips.sum())
    if pip_sum > 0.0:
        out[PROFILE_COLOR_SLICE] = (pips / pip_sum).astype(np.float32)
    elif spec.num_basics > 0:
        out[PROFILE_COLOR_SLICE] = (
            np.asarray(spec.basic_counts, dtype=np.float64) / float(spec.num_basics)
        ).astype(np.float32)
    else:
        out[PROFILE_COLOR_SLICE] = 0.2

    out[PROFILE_LAND_IDX] = float(np.clip((total_lands - 12.0) / 10.0, 0.0, 1.0))

    curve_sum = float(curve.sum())
    out[PROFILE_CURVE_SLICE] = (
        (curve / curve_sum).astype(np.float32)
        if curve_sum > 0.0
        else np.full(5, 0.2, dtype=np.float32)
    )
    type_sum = float(types.sum())
    out[PROFILE_TYPE_SLICE] = (
        (types / type_sum).astype(np.float32)
        if type_sum > 0.0
        else np.full(3, 1.0 / 3.0, dtype=np.float32)
    )
    return out


def nonbasic_jaccard_distance(a: DeckSpec, b: DeckSpec) -> float:
    """Multiset distance between builds of the same pool, counting duplicate copies."""
    union = sum(
        max(x, y) for x, y in zip(a.nonbasic_counts, b.nonbasic_counts, strict=True)
    )
    intersection = a.num_nonbasics + b.num_nonbasics - union
    return 1.0 - intersection / union if union else 0.0


def mode_diversity_metrics(
    pool_info: PoolBuildInfo, specs: Sequence[DeckSpec]
) -> dict[str, float]:
    """Within-pool diversity. TV and Jaccard are pair means, count spreads are ranges."""
    profiles = np.stack([infer_deck_macro_profile(pool_info, s) for s in specs])
    colors = profiles[:, PROFILE_COLOR_SLICE]
    pairs = list(combinations(range(len(specs)), 2))
    denom = max(1, len(pairs))
    _, by_id = catalog_card_rules_facts()
    facts = [by_id[cid] for cid in pool_info.nonbasic_def_ids]
    copies = np.asarray([s.nonbasic_counts for s in specs])
    lands = copies @ [f.is_land for f in facts] + [s.num_basics for s in specs]
    creatures = copies @ [f.is_creature and not f.is_land for f in facts]

    def mean_tv(rows: np.ndarray) -> float:
        return sum(float(np.abs(rows[i] - rows[j]).sum()) for i, j in pairs) / (
            2 * denom
        )

    primary = {
        tuple(sorted(int(i) for i in np.argsort(-row, kind="stable")[:2] if row[i] > 0))
        for row in colors
    }
    return {
        "pairwise_jaccard_dist": sum(
            nonbasic_jaccard_distance(specs[i], specs[j]) for i, j in pairs
        )
        / denom,
        "unique_deck_ratio": len(set(specs)) / len(specs),
        "wubrg_tv": mean_tv(colors),
        "distinct_primary_pairs": float(len(primary)),
        "curve_tv": mean_tv(profiles[:, PROFILE_CURVE_SLICE]),
        "land_spread": float(np.ptp(lands)),
        "creature_spread": float(np.ptp(creatures)),
    }


def linear_probe_latent_z(
    z_vectors: np.ndarray,
    profile_targets: np.ndarray,
    *,
    folds: int = 5,
    l2: float = 1.0,
) -> dict[str, float]:
    """K-fold ridge linear probe measuring how much of colors/lands/curve/types `z_deck` discovers."""
    z = np.asarray(z_vectors, dtype=np.float64)
    y = np.asarray(profile_targets, dtype=np.float64)
    n = len(z)
    if n < max(folds, 4) or z.ndim != 2 or y.shape != (n, MACRO_PROFILE_DIM):
        return {
            "z_probe/r2_colors": 0.0,
            "z_probe/r2_lands": 0.0,
            "z_probe/r2_curve": 0.0,
            "z_probe/r2_types": 0.0,
            "z_probe/r2_creatures": 0.0,
            "z_probe/r2_overall": 0.0,
            "z_probe/active_dims_std01": 0.0,
            "z_probe/effective_rank": 0.0,
        }

    dim_std = z.std(axis=0)
    active_dims = float(np.sum(dim_std > 0.1))
    z_centered = z - z.mean(axis=0, keepdims=True)
    _, svals, _ = np.linalg.svd(z_centered, full_matrices=False)
    p = (svals**2) / max(float(np.sum(svals**2)), 1e-12)
    p = p[p > 1e-12]
    eff_rank = float(np.exp(-np.sum(p * np.log(p)))) if len(p) else 0.0

    z_norm = z_centered / dim_std.clip(min=1e-6)
    d = z_norm.shape[1]
    z_aug = np.concatenate((z_norm, np.ones((n, 1), dtype=np.float64)), axis=1)
    eye = l2 * np.eye(d + 1, dtype=np.float64)
    eye[-1, -1] = 0.0

    preds = np.zeros_like(y)
    fold_ids = np.arange(n) % folds
    for f in range(folds):
        tr = fold_ids != f
        te = fold_ids == f
        if not np.any(tr) or not np.any(te):
            continue
        zt = z_aug[tr]
        w = np.linalg.solve(zt.T @ zt + eye, zt.T @ y[tr])
        preds[te] = z_aug[te] @ w

    def _slice_r2(sl: slice | int) -> float:
        yt = y[:, sl]
        yp = preds[:, sl]
        ss_res = float(np.sum((yt - yp) ** 2))
        ss_tot = float(np.sum((yt - yt.mean(axis=0, keepdims=True)) ** 2))
        if ss_tot < 1e-10:
            return 0.0
        return float(1.0 - ss_res / ss_tot)

    return {
        "z_probe/r2_colors": _slice_r2(PROFILE_COLOR_SLICE),
        "z_probe/r2_lands": _slice_r2(PROFILE_LAND_IDX),
        "z_probe/r2_curve": _slice_r2(PROFILE_CURVE_SLICE),
        "z_probe/r2_types": _slice_r2(PROFILE_TYPE_SLICE),
        "z_probe/r2_creatures": _slice_r2(PROFILE_TYPE_SLICE.start),
        "z_probe/r2_overall": _slice_r2(slice(0, MACRO_PROFILE_DIM)),
        "z_probe/active_dims_std01": active_dims,
        "z_probe/effective_rank": eff_rank,
    }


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
    if n_nb + n_bas != TARGET_DECK_SIZE:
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
# Zero-human 2-color-core exploratory seeding & search operators (Phase B ExIt)


def allocate_pip_aligned_basics(
    pool_info: PoolBuildInfo,
    nonbasic_counts: Sequence[int],
    total_basics: int,
    *,
    allowed_colors: frozenset[int] | None = None,
    splash_color: int | None = None,
) -> tuple[int, int, int, int, int]:
    """Allocate `total_basics` across WUBRG proportionally to selected nonbasics' pips (search-only)."""
    if total_basics <= 0:
        return (0, 0, 0, 0, 0)
    _, by_id = catalog_card_rules_facts()
    pips = np.zeros(5, dtype=np.float64)
    nb_sources = np.zeros(5, dtype=np.float64)
    for cid, cnt in zip(pool_info.nonbasic_def_ids, nonbasic_counts, strict=True):
        if cnt <= 0:
            continue
        facts = by_id.get(cid)
        if facts is None:
            continue
        if facts.is_land:
            for c in range(5):
                if facts.produced_colors[c]:
                    nb_sources[c] += cnt
            continue
        if allowed_colors is None:
            for c in range(5):
                pips[c] += facts.required_pips[c] * cnt
            for group in facts.hybrid_groups:
                share = 1.0 / len(group)
                for c in group:
                    pips[c] += share * cnt
        else:
            for c in range(5):
                pips[c] += facts.required_pips[c] * cnt
            for group in facts.hybrid_groups:
                in_allowed = group & allowed_colors
                targets = in_allowed if in_allowed else group
                share = 1.0 / len(targets)
                for c in targets:
                    pips[c] += share * cnt

    basics = [0, 0, 0, 0, 0]
    remaining = int(total_basics)

    if splash_color is not None and pips[splash_color] > 0.0:
        need = max(0, min(3, int(round(3.0 - nb_sources[splash_color]))))
        if need == 0 and nb_sources[splash_color] < 2.0:
            need = 1
        take = min(remaining, need)
        basics[splash_color] += take
        remaining -= take

    active_colors = [c for c in range(5) if pips[c] > 0.0]
    for c in sorted(active_colors, key=lambda idx: -pips[idx]):
        if remaining <= 0:
            break
        if c == splash_color:
            continue
        if basics[c] == 0 and nb_sources[c] < 2.0:
            basics[c] += 1
            remaining -= 1

    if remaining > 0:
        weights = pips.copy()
        if (
            splash_color is not None
            and (basics[splash_color] + nb_sources[splash_color]) >= 3.0
        ):
            weights[splash_color] = 0.0
        if weights.sum() <= 0.0:
            weights = pips.copy()
        if weights.sum() <= 0.0:
            weights = np.ones(5, dtype=np.float64)
        extra = allocate_basics_largest_remainder(weights, remaining)
        for c in range(5):
            basics[c] += int(extra[c])

    return (basics[0], basics[1], basics[2], basics[3], basics[4])


def rank_pool_two_color_cores(
    pool_info: PoolBuildInfo,
) -> list[tuple[tuple[int, int], int]]:
    """Rank all 10 two-color pairs by count of castable nonland spells in the pool."""
    _, by_id = catalog_card_rules_facts()
    ranked: list[tuple[tuple[int, int], int]] = []
    for pair in combinations(range(5), 2):
        allowed = frozenset(pair)
        castable = 0
        for cid, cap in zip(
            pool_info.nonbasic_def_ids, pool_info.nonbasic_caps, strict=True
        ):
            facts = by_id.get(cid)
            if facts is not None and not facts.is_land and facts.castable_in(allowed):
                castable += cap
        ranked.append((pair, castable))
    ranked.sort(key=lambda item: (-item[1], item[0]))
    return ranked


def _adjust_nonbasics_to_target(
    nb: list[int],
    caps: tuple[int, ...],
    target_nb: int,
    rng: np.random.Generator,
) -> list[int]:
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


def sample_two_color_core_deck(
    pool_info: PoolBuildInfo,
    rng: np.random.Generator,
    *,
    core_rank: int | None = None,
    max_core_rank: int = 3,
    allow_splash: bool = True,
    total_lands: int | None = None,
    low_curve_bias: bool = False,
    min_nonbasics: int = DEFAULT_MIN_NONBASICS,
    max_nonbasics: int = DEFAULT_MAX_NONBASICS,
) -> DeckSpec:
    """Sample a legal 40-card 2-color (or fixing-supported splash) deck using zero human data."""
    _, by_id = catalog_card_rules_facts()
    ranked = rank_pool_two_color_cores(pool_info)
    viable = [item for item in ranked if item[1] >= 16]
    if not viable:
        viable = ranked[:3]
    if core_rank is not None:
        pair = viable[min(core_rank, len(viable) - 1)][0]
    else:
        if max_core_rank < 1:
            raise ValueError("max_core_rank must be positive")
        top_k = viable[:max_core_rank]
        # Preserve the Draft distribution and sample wider Sealed slates uniformly.
        probs = (
            np.array([0.55, 0.30, 0.15][: len(top_k)], dtype=np.float64)
            if max_core_rank <= 3
            else np.ones(len(top_k), dtype=np.float64)
        )
        probs /= probs.sum()
        pair = top_k[int(rng.choice(len(top_k), p=probs))][0]

    splash_color: int | None = None
    if allow_splash and rng.random() < 0.20:
        pair_set = frozenset(pair)
        splash_cands: list[int] = []
        for c in range(5):
            if c in pair_set:
                continue
            fixing = sum(
                cap
                for cid, cap in zip(
                    pool_info.nonbasic_def_ids, pool_info.nonbasic_caps, strict=True
                )
                if (f := by_id.get(cid)) is not None
                and f.is_land
                and f.produced_colors[c]
                and any(f.produced_colors[p] for p in pair)
            )
            if fixing >= 1:
                splash_cands.append(c)
        if splash_cands:
            splash_color = int(splash_cands[int(rng.integers(0, len(splash_cands)))])

    allowed = frozenset((*pair, splash_color) if splash_color is not None else pair)
    lands_target = (
        int(total_lands)
        if total_lands is not None
        else int(rng.choice([16, 17, 17, 17, 18]))
    )
    eff_max_nb = min(max_nonbasics, pool_info.total_nonbasics, TARGET_DECK_SIZE - 1)
    eff_min_nb = min(min_nonbasics, eff_max_nb)

    nb_counts = [0] * len(pool_info.nonbasic_def_ids)
    land_slots: list[tuple[int, int]] = []
    for idx, (cid, cap) in enumerate(
        zip(pool_info.nonbasic_def_ids, pool_info.nonbasic_caps, strict=True)
    ):
        facts = by_id.get(cid)
        if facts is None or not facts.is_land:
            continue
        matched = sum(1 for c in allowed if facts.produced_colors[c])
        helps_splash = splash_color is not None and facts.produced_colors[splash_color]
        if matched >= 2 or (helps_splash and matched >= 1) or (matched >= 1 and rng.random() < 0.65):
            priority = matched + (2 if helps_splash else 0)
            for _ in range(cap):
                land_slots.append((priority, idx))
    land_slots.sort(key=lambda item: -item[0])
    max_nb_lands = min(4, max(0, lands_target - 8))
    nb_lands_chosen = 0
    for _, idx in land_slots[:max_nb_lands]:
        nb_counts[idx] += 1
        nb_lands_chosen += 1

    target_spells = int(
        np.clip(
            (TARGET_DECK_SIZE - lands_target) + nb_lands_chosen,
            eff_min_nb,
            eff_max_nb,
        )
        - nb_lands_chosen
    )
    target_spells = max(1, target_spells)

    castable_low: list[int] = []
    castable_mid: list[int] = []
    castable_hi: list[int] = []
    fallback: list[tuple[float, int]] = []
    for idx, (cid, cap) in enumerate(
        zip(pool_info.nonbasic_def_ids, pool_info.nonbasic_caps, strict=True)
    ):
        facts = by_id.get(cid)
        if facts is None or facts.is_land:
            continue
        if facts.castable_in(allowed):
            bucket = (
                castable_low
                if facts.mana_value <= 2
                else (castable_mid if facts.mana_value <= 4 else castable_hi)
            )
            bucket.extend([idx] * cap)
        else:
            off = facts.off_color_pips(allowed)
            for _ in range(cap):
                fallback.append((off, idx))

    picked_spells: list[int] = []
    if low_curve_bias or rng.random() < 0.35:
        rng.shuffle(castable_low)
        rng.shuffle(castable_mid)
        rng.shuffle(castable_hi)
        want_low = int(round(target_spells * 0.48))
        want_mid = int(round(target_spells * 0.38))
        want_hi = max(0, target_spells - want_low - want_mid)
        picked_spells.extend(castable_low[:want_low])
        picked_spells.extend(castable_mid[:want_mid])
        picked_spells.extend(castable_hi[:want_hi])
        leftover = (
            castable_low[want_low:] + castable_mid[want_mid:] + castable_hi[want_hi:]
        )
        rng.shuffle(leftover)
        if len(picked_spells) < target_spells:
            picked_spells.extend(leftover[: target_spells - len(picked_spells)])
    else:
        all_castable = castable_low + castable_mid + castable_hi
        rng.shuffle(all_castable)
        picked_spells.extend(all_castable[:target_spells])

    if len(picked_spells) < target_spells and fallback:
        fallback.sort(key=lambda item: item[0])
        picked_spells.extend(idx for _, idx in fallback[: target_spells - len(picked_spells)])

    for idx in picked_spells:
        nb_counts[idx] += 1

    nb_counts = _adjust_nonbasics_to_target(
        nb_counts,
        pool_info.nonbasic_caps,
        int(np.clip(sum(nb_counts), eff_min_nb, eff_max_nb)),
        rng,
    )
    k_basics = TARGET_DECK_SIZE - sum(nb_counts)
    basics = allocate_pip_aligned_basics(
        pool_info,
        nb_counts,
        k_basics,
        allowed_colors=allowed,
        splash_color=splash_color,
    )
    return DeckSpec(nonbasic_counts=tuple(nb_counts), basic_counts=basics)


def mutate_spell_swap(
    pool_info: PoolBuildInfo,
    spec: DeckSpec,
    rng: np.random.Generator,
    *,
    min_swaps: int = 1,
    max_swaps: int = 4,
    prefer_on_color: bool = False,
    reallocate_basics: bool = False,
) -> DeckSpec:
    """Swap `k` nonbasics between maindeck and sideboard."""
    nb = list(spec.nonbasic_counts)
    caps = pool_info.nonbasic_caps
    allowed: frozenset[int] | None = None
    _, by_id = catalog_card_rules_facts()
    if prefer_on_color:
        active = {c for c, cnt in enumerate(spec.basic_counts) if cnt > 0}
        if active:
            allowed = frozenset(active)

    k = int(rng.integers(min_swaps, max_swaps + 1))
    for _ in range(k):
        in_idx = [i for i, c in enumerate(nb) if c > 0]
        out_idx = [
            i for i, (c, cap) in enumerate(zip(nb, caps, strict=True)) if c < cap
        ]
        if not in_idx or not out_idx:
            break
        rem = int(in_idx[int(rng.integers(0, len(in_idx)))])
        add_pool = [i for i in out_idx if i != rem] or out_idx
        if allowed is not None and rng.random() < 0.80:
            on_color = [
                i
                for i in add_pool
                if (f := by_id.get(pool_info.nonbasic_def_ids[i])) is not None
                and (
                    (not f.is_land and f.castable_in(allowed))
                    or (f.is_land and any(f.produced_colors[c] for c in allowed))
                )
            ]
            if on_color:
                add_pool = on_color
        add = int(add_pool[int(rng.integers(0, len(add_pool)))])
        nb[rem] -= 1
        nb[add] += 1

    if reallocate_basics:
        k_bas = TARGET_DECK_SIZE - sum(nb)
        basics = allocate_pip_aligned_basics(
            pool_info, nb, k_bas, allowed_colors=allowed
        )
        return DeckSpec(nonbasic_counts=tuple(nb), basic_counts=basics)
    return DeckSpec(nonbasic_counts=tuple(nb), basic_counts=spec.basic_counts)


def mutate_mana_and_curve(
    pool_info: PoolBuildInfo,
    spec: DeckSpec,
    rng: np.random.Generator,
    *,
    min_nonbasics: int = DEFAULT_MIN_NONBASICS,
    max_nonbasics: int = DEFAULT_MAX_NONBASICS,
    reallocate_basics: bool = False,
) -> DeckSpec:
    """Perturb land/spell split (`+-0..2`) and rebalance WUBRG basics."""
    nb = list(spec.nonbasic_counts)
    bas = list(spec.basic_counts)
    eff_max = min(max_nonbasics, pool_info.total_nonbasics, TARGET_DECK_SIZE - 1)
    eff_min = min(min_nonbasics, eff_max)

    delta = int(rng.choice([-2, -1, 0, 0, 1, 2]))
    target_nb = int(np.clip(sum(nb) + delta, eff_min, eff_max))
    nb = _adjust_nonbasics_to_target(nb, pool_info.nonbasic_caps, target_nb, rng)
    target_bas = TARGET_DECK_SIZE - sum(nb)

    if reallocate_basics:
        active = {c for c, cnt in enumerate(bas) if cnt > 0}
        allowed = frozenset(active) if active else None
        basics = allocate_pip_aligned_basics(
            pool_info, nb, target_bas, allowed_colors=allowed
        )
        return DeckSpec(nonbasic_counts=tuple(nb), basic_counts=basics)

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

    return DeckSpec(
        nonbasic_counts=tuple(nb),
        basic_counts=(bas[0], bas[1], bas[2], bas[3], bas[4]),
    )


def crossover_decks(
    pool_info: PoolBuildInfo,
    parent_a: DeckSpec,
    parent_b: DeckSpec,
    rng: np.random.Generator,
    *,
    min_nonbasics: int = DEFAULT_MIN_NONBASICS,
    max_nonbasics: int = DEFAULT_MAX_NONBASICS,
    reallocate_basics: bool = False,
) -> DeckSpec:
    """Combine two builds on the same pool."""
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
    if reallocate_basics:
        basics = allocate_pip_aligned_basics(pool_info, nb, k_basics)
        return DeckSpec(nonbasic_counts=tuple(nb), basic_counts=basics)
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
# Batched two-stage Limited deck construction environment


@dataclass
class TwoStageLimitedBuildBatch:
    """Vectorized two-stage Limited builder strictly backed by `managym.format.Limited`."""

    batch_size: int
    max_candidates: int
    min_nonbasics: int
    max_nonbasics: int
    target_deck_size: int
    pool_infos: tuple[PoolBuildInfo, ...]
    cand_def_ids: np.ndarray  # int64 [B, M_nb]
    cand_valid: np.ndarray  # bool [B, M_nb]
    cand_caps: np.ndarray  # int32 [B, M_nb]
    pools_dense: np.ndarray  # int32 [B, num_defs]
    decks_dense: np.ndarray  # int32 [B, num_defs]
    in_deck_nb: np.ndarray  # int32 [B, M_nb]
    nb_sizes: np.ndarray  # int32 [B]
    stage1_done: np.ndarray  # bool [B]
    basic_counts: np.ndarray  # int32 [B, 5]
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

    def set_stage1_nonbasics(self, in_deck_nb: np.ndarray) -> None:
        """Install Stage 1 nonbasic selections `[B, M_nb]`."""
        counts = np.asarray(in_deck_nb, dtype=np.int32)
        if counts.shape != (self.batch_size, self.max_candidates):
            raise ValueError(
                f"expected in_deck_nb shape ({self.batch_size}, {self.max_candidates}), got {counts.shape}"
            )
        self.decks_dense.fill(0)
        self.in_deck_nb.fill(0)
        for b in range(self.batch_size):
            total = 0
            for m in range(self.max_candidates):
                cnt = int(counts[b, m])
                if not self.cand_valid[b, m]:
                    if cnt != 0:
                        raise ValueError(f"row {b}: non-zero count on padded slot {m}")
                    continue
                if cnt < 0 or cnt > int(self.cand_caps[b, m]):
                    raise ValueError(
                        f"row {b}: slot {m} count {cnt} outside [0, {self.cand_caps[b, m]}]"
                    )
                if cnt > 0:
                    self.in_deck_nb[b, m] = cnt
                    self.decks_dense[b, int(self.cand_def_ids[b, m])] += cnt
                    total += cnt
            self.nb_sizes[b] = total
            self.stage1_done[b] = True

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
# Exact 5! WUBRG color-permutation symmetry across CatalogTokens (opt-in)


@dataclass(frozen=True)
class WubrgTokenSymmetry:
    """Exact `5! = 120` WUBRG color-permutation tables for `ProgramCatalog`."""

    word_remap: np.ndarray  # int64 [120, vocab_size]
    inv_perms: np.ndarray  # int64 [120, 5]
    array_field_words: frozenset[int]
    open_bracket_word: int
    int_word: int

    def find_color_array_starts(self, words: np.ndarray) -> np.ndarray:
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
# Diagnostics & representation probes (NEVER fed to purely-learned models)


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
    """21D per-card features `[num_defs, 21]` strictly for diagnostics & representation yardstick."""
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
    by_name_facts, _ = catalog_card_rules_facts()
    basic_idx = {name: i for i, name in enumerate(WUBRG_BASICS)}

    sizes: list[int] = []
    lands: list[int] = []
    basics: list[int] = []
    req_colors_used: list[int] = []
    all_pip_colors_used: list[int] = []
    pip_cosines: list[float] = []
    pip_l1_aligns: list[float] = []
    pip_covered_3src: list[float] = []
    on_color_basic_shares: list[float] = []
    stop_40 = 0

    for d in decks:
        total = sum(d.main.values())
        sizes.append(total)
        if total == 40:
            stop_40 += 1
        land_n = 0
        basic_counts = np.zeros(5, dtype=np.float64)
        all_pips = np.zeros(5, dtype=np.float64)
        req_pips = np.zeros(5, dtype=np.float64)
        sources = np.zeros(5, dtype=np.float64)
        req_color_set: set[int] = set()

        for name, cnt in d.main.items():
            if cnt <= 0:
                continue
            if name in basic_idx:
                basic_counts[basic_idx[name]] += cnt
            facts = by_name_facts.get(name)
            if facts is None:
                continue
            for c in range(5):
                if facts.produced_colors[c]:
                    sources[c] += cnt
            if facts.is_land:
                land_n += cnt
            else:
                req_color_set.update(facts.required_colors)
                for c in range(5):
                    all_pips[c] += facts.all_pips[c] * cnt
                    req_pips[c] += facts.required_pips[c] * cnt

        lands.append(land_n)
        basic_total = float(basic_counts.sum())
        basics.append(int(basic_total))
        req_colors_used.append(len(req_color_set))
        all_pip_colors_used.append(int(np.sum(all_pips > 0.0)))

        eff_pips = req_pips.copy() if req_pips.sum() > 0.0 else all_pips.copy()
        if req_color_set:
            for name, cnt in d.main.items():
                if cnt <= 0:
                    continue
                facts = by_name_facts.get(name)
                if facts is None or facts.is_land:
                    continue
                for group in facts.hybrid_groups:
                    overlap = group & req_color_set
                    targets = overlap if overlap else group
                    share = 1.0 / len(targets)
                    for c in targets:
                        eff_pips[c] += share * cnt

        pip_sum = float(eff_pips.sum())
        src_sum = float(sources.sum())
        if pip_sum > 0.0 and src_sum > 0.0:
            p_norm = eff_pips / pip_sum
            s_norm = sources / src_sum
            denom = float(np.linalg.norm(p_norm) * np.linalg.norm(s_norm))
            pip_cosines.append(float(np.dot(p_norm, s_norm) / max(denom, 1e-12)))
            pip_l1_aligns.append(float(1.0 - 0.5 * np.abs(p_norm - s_norm).sum()))
            covered = float(eff_pips[sources >= 3.0].sum()) / pip_sum
            pip_covered_3src.append(covered)
        else:
            pip_cosines.append(0.0)
            pip_l1_aligns.append(0.0)
            pip_covered_3src.append(0.0)

        demanded = (
            req_color_set
            if req_color_set
            else {c for c in range(5) if all_pips[c] > 0.0}
        )
        if basic_total > 0.0 and demanded:
            on_col = sum(basic_counts[c] for c in demanded)
            on_color_basic_shares.append(float(on_col / basic_total))
        else:
            on_color_basic_shares.append(0.0)

    return {
        "build/mean_deck_size": float(np.mean(sizes)),
        "build/stop_at_40_rate": float(stop_40 / len(decks)),
        "build/mean_land_count": float(np.mean(lands)),
        "build/mean_basic_count": float(np.mean(basics)),
        "build/mean_spell_colors": float(np.mean(req_colors_used)),
        "build/mean_all_pip_colors": float(np.mean(all_pip_colors_used)),
        "build/mana_pip_cosine": float(np.mean(pip_cosines)),
        "build/mana_pip_l1_align": float(np.mean(pip_l1_aligns)),
        "build/pip_covered_3src_rate": float(np.mean(pip_covered_3src)),
        "build/on_color_basic_share": float(np.mean(on_color_basic_shares)),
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
