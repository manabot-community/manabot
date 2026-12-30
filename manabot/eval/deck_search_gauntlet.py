"""Zero-human cross-pool gauntlet deck search over `managym.format.Limited`.

Constructs a fixed diverse cross-pool gauntlet per set from disjoint training
pools without touching any human decklists, then searches clean 2-color Limited
cores and 1-card local swaps against that external field under single-pilot
(`geo-fast u2500`) or 50/50 dual-pilot (`geo-fast u2500` + `flat-9set u2500`)
CRN play. Keeps `tla-pure-rl-s91002` strictly outside search.

Data flow:
1. `catalog_deck_info` parses printed card metadata (including chosen-color,
   filtered/restricted, and MDFC land mana rules) with zero card-power priors.
2. `build_zero_human_gauntlet` selects 20 disjoint training pools covering all
   10 color pairs across aggro/low/balanced/value curves without reading
   `Pool.human_build`.
3. `run_gauntlet_search` evaluates v1-style 17-land color cores and 1-card
   local swaps against rotating CRN gauntlet slices (`~164-172` games/pool),
   splitting every round 50/50 across pilots in dual-pilot mode.
4. `run_rank_correlation_diagnostic` measures within-pool and pooled Spearman
   rho / Pearson r between candidate search fitness and held-out vs-human win
   rate under an independent referee.

Internal exploratory module (off `PUBLIC_MODULES`, zero Torch/MLX imports at
module load).
"""

from __future__ import annotations

from collections import Counter
from collections.abc import Callable, Mapping, Sequence
from dataclasses import dataclass, field
from functools import cache
from hashlib import sha256
import itertools
import json
import re
from time import perf_counter
from typing import Any, Literal

import numpy as np
from pydantic import Field, model_validator

from manabot.env.match import Match
from manabot.eval.policy_games import PolicyGame, play_policy_games
from manabot.infra.config import MatchConfig
from manabot.infra.identity import StrictModel
from manabot.policy.inference import PolicyEvaluator
from manabot.pools import Pool
import managym

WUBRG_COLORS: tuple[str, ...] = ("White", "Blue", "Black", "Red", "Green")
WUBRG_LETTERS: tuple[str, ...] = ("W", "U", "B", "R", "G")
WUBRG_BASICS: tuple[str, ...] = ("Plains", "Island", "Swamp", "Mountain", "Forest")
BASIC_SET: frozenset[str] = frozenset(WUBRG_BASICS)
_COLOR_NAME_TO_IDX: dict[str, int] = {c: i for i, c in enumerate(WUBRG_COLORS)}
_COLOR_LETTER_TO_IDX: dict[str, int] = {c: i for i, c in enumerate(WUBRG_LETTERS)}

TARGET_DECK_SIZE = 40
DEFAULT_LANDS = 17
LAND_COUNT_GRID: tuple[int, ...] = (16, 17, 18)

CurveProfile = Literal[
    "aggro16", "low17", "balanced17", "value18", "random17", "v1_curve"
]
GauntletProfile = Literal["aggro16", "low17", "balanced17", "value18"]

ArmName = Literal[
    "v1-same-pool",
    "gauntlet-single-pilot",
    "gauntlet-dual-pilot",
]
ARM_NAMES: tuple[ArmName, ...] = (
    "v1-same-pool",
    "gauntlet-single-pilot",
    "gauntlet-dual-pilot",
)

_CURVE_PROFILES: dict[CurveProfile, tuple[int, tuple[float, float, float] | None]] = {
    # (target_lands, (low<=2, mid 3-4, high 5+) fractions or None for uniform random)
    "aggro16": (16, (0.55, 0.37, 0.08)),
    "low17": (17, (0.50, 0.38, 0.12)),
    "balanced17": (17, (0.42, 0.43, 0.15)),
    "value18": (18, (0.32, 0.43, 0.25)),
    "random17": (17, None),
    "v1_curve": (17, (0.35, 0.45, 0.20)),
}


# ---------------------------------------------------------------------------
# Printed-rules card catalog & mana parser (correctness fix from 3ac482)


@dataclass(frozen=True)
class CardDeckInfo:
    """Printed rules facts for one catalog card (zero card-power signal)."""

    name: str
    def_id: int
    is_land: bool
    is_basic: bool
    is_creature: bool
    is_instant_or_sorcery: bool
    mana_value: int
    pips: tuple[float, float, float, float, float]
    required_colors: frozenset[int]
    hybrid_groups: tuple[frozenset[int], ...]
    produced_colors: tuple[bool, bool, bool, bool, bool]
    unconditional_colors: tuple[bool, bool, bool, bool, bool]
    is_fixing: bool
    is_cycling_land: bool
    is_mdfc_land: bool
    is_utility_land: bool

    def castable_in(self, allowed: frozenset[int] | set[int]) -> bool:
        if not self.required_colors.issubset(allowed):
            return False
        return all(bool(group & allowed) for group in self.hybrid_groups)

    def off_color_pips(self, allowed: frozenset[int] | set[int]) -> float:
        total = sum(
            self.pips[c] for c in range(5) if c not in allowed and self.pips[c] > 0.0
        )
        for group in self.hybrid_groups:
            if not (group & allowed):
                total += 1.0
        return total


def _extract_mana_colors_from_def(
    definition: Mapping[str, Any],
) -> tuple[list[bool], list[bool]]:
    """Return `(all_produced_colors, unconditional_colors)` from printed abilities/text."""
    all_colors = [False, False, False, False, False]
    uncond = [False, False, False, False, False]

    for ability in definition.get("mana_abilities") or ():
        if not isinstance(ability, Mapping):
            continue
        mana = ability.get("mana")
        if isinstance(mana, Mapping):
            vec = mana.get("mana")
            if isinstance(vec, Sequence) and len(vec) >= 5:
                for i in range(5):
                    if vec[i] > 0:
                        all_colors[i] = True
                        uncond[i] = True

    text = str(definition.get("text_box") or "")
    for raw_line in text.splitlines():
        line = raw_line.strip()
        lower = line.lower()
        if not lower:
            continue
        if "search your library for a basic land" in lower or (
            "search your library for up to two basic land" in lower
        ):
            all_colors = [True] * 5
            uncond = [True] * 5
            continue

        # Filtered (`{1}, {T}:`) or restricted (`spend this mana only`) lines do not
        # provide unconditional colored mana.
        prefix = lower.split(":", 1)[0] if ":" in lower else ""
        is_filtered = bool(re.search(r"\{[0-9wubrgx]\}", prefix))
        is_restricted = "spend this mana only" in lower

        for output in re.findall(r"\badd ([^.;\n]+)", lower):
            for symbol in re.findall(r"\{([WUBRG])\}", output.upper()):
                idx = _COLOR_LETTER_TO_IDX[symbol]
                all_colors[idx] = True
                if not is_filtered and not is_restricted:
                    uncond[idx] = True
            if (
                "mana of any color" in output
                or "mana of any one color" in output
                or "mana of any combination" in output
                or "mana of the chosen color" in output
            ):
                all_colors = [True] * 5
                if not is_filtered and not is_restricted:
                    uncond = [True] * 5

    return all_colors, uncond


def _has_utility_land_text(definition: Mapping[str, Any]) -> bool:
    if definition.get("activated_abilities") or definition.get("abilities"):
        return True
    text = str(definition.get("text_box") or "").lower()
    return any(
        kw in text
        for kw in (
            "cycling",
            "scry",
            "draw a card",
            "start your engines",
            "becomes a",
            "creature token",
            "counter on",
            "can't be blocked",
            "earthbend",
            "gain 1 life",
            "surveil",
        )
    )


@cache
def catalog_deck_info() -> tuple[dict[str, CardDeckInfo], int]:
    """Cached printed-rules table keyed by eligible card name, plus catalog length."""
    definitions = json.loads(managym.card_definitions_json())
    defs_by_name: dict[str, Mapping[str, Any]] = {
        str(d.get("name", "")): d for d in definitions if isinstance(d, Mapping)
    }
    pool = managym.content_pool("world")
    eligible_ids: dict[str, int] = {
        entry["registry_name"]: int(entry["card_def_id"])
        for entry in pool["definitions"]
        if entry.get("kind") == "card" and entry["eligibility"] == "eligible"
    }
    by_name: dict[str, CardDeckInfo] = {}
    for name, cid in eligible_ids.items():
        defn = definitions[cid]
        types = set((defn.get("types") or {}).get("types", ()))
        is_land = "Land" in types
        is_basic = "basic" in (defn.get("supertypes") or ()) or name in BASIC_SET

        back_defn: Mapping[str, Any] | None = None
        is_mdfc_land = False
        if defn.get("modal_back") and isinstance(defn.get("back_face"), str):
            back_defn = defs_by_name.get(defn["back_face"])
            if back_defn is not None:
                back_types = set((back_defn.get("types") or {}).get("types", ()))
                if "Land" in back_types:
                    is_mdfc_land = True

        pips = [0.0, 0.0, 0.0, 0.0, 0.0]
        required: set[int] = set()
        hybrid_groups: list[frozenset[int]] = []
        mana_value = 0
        if not is_land:
            cost = defn.get("mana_cost") or {}
            mana_value = int(cost.get("mana_value", 0))
            vec = cost.get("cost") or (0, 0, 0, 0, 0)
            for i in range(5):
                if vec[i] > 0:
                    pips[i] += float(vec[i])
                    required.add(i)
            for pair in cost.get("hybrid") or ():
                group = frozenset(
                    _COLOR_NAME_TO_IDX[c] for c in pair if c in _COLOR_NAME_TO_IDX
                )
                if group:
                    hybrid_groups.append(group)
                    for idx in group:
                        pips[idx] += 0.5
            for color in cost.get("monocolored_hybrid") or ():
                if color in _COLOR_NAME_TO_IDX:
                    pips[_COLOR_NAME_TO_IDX[color]] += 0.5
            if not any(pips):
                for color in defn.get("color_override") or ():
                    if color in _COLOR_NAME_TO_IDX:
                        pips[_COLOR_NAME_TO_IDX[color]] = 1.0

        all_colors, uncond = _extract_mana_colors_from_def(defn)
        if is_mdfc_land and back_defn is not None:
            b_all, b_uncond = _extract_mana_colors_from_def(back_defn)
            for i in range(5):
                all_colors[i] = all_colors[i] or b_all[i]
                uncond[i] = uncond[i] or b_uncond[i]

        text_lower = str(defn.get("text_box") or "").lower()
        is_cycling_land = is_land and ("cycling" in text_lower)
        is_fixing = sum(uncond) >= 2
        is_utility_land = (
            is_land and not is_basic and _has_utility_land_text(defn)
        ) or (is_mdfc_land and is_land)
        by_name[name] = CardDeckInfo(
            name=name,
            def_id=cid,
            is_land=is_land,
            is_basic=is_basic,
            is_creature="Creature" in types,
            is_instant_or_sorcery=("Instant" in types or "Sorcery" in types),
            mana_value=mana_value,
            pips=(pips[0], pips[1], pips[2], pips[3], pips[4]),
            required_colors=frozenset(required),
            hybrid_groups=tuple(hybrid_groups),
            produced_colors=(
                all_colors[0],
                all_colors[1],
                all_colors[2],
                all_colors[3],
                all_colors[4],
            ),
            unconditional_colors=(
                uncond[0],
                uncond[1],
                uncond[2],
                uncond[3],
                uncond[4],
            ),
            is_fixing=is_fixing,
            is_cycling_land=is_cycling_land,
            is_mdfc_land=is_mdfc_land,
            is_utility_land=is_utility_land,
        )
    return by_name, len(definitions)


@cache
def _unscoped_limited() -> managym.format.Limited:
    return managym.format.Limited()


def _counts_row(counts: Mapping[str, int], catalog_len: int) -> np.ndarray:
    info, _ = catalog_deck_info()
    row = np.zeros((1, catalog_len), dtype=np.uint32)
    for name, count in counts.items():
        if count <= 0:
            continue
        card = info.get(name)
        if card is None:
            raise ValueError(f"unsupported or unknown card: {name!r}")
        row[0, card.def_id] = int(count)
    return row


def verify_limited_deck(
    pool_cards: Mapping[str, int],
    main: Mapping[str, int],
    *,
    require_exact_40: bool = True,
) -> managym.Deck:
    """Validate a maindeck against `Limited.available`, `can_stop`, `Limited.legal`, and `check_decks`."""
    total = sum(int(v) for v in main.values())
    if require_exact_40 and total != TARGET_DECK_SIZE:
        raise ValueError(f"expected {TARGET_DECK_SIZE}-card deck, got {total}")
    _, catalog_len = catalog_deck_info()
    clean_pool = {k: int(v) for k, v in pool_cards.items() if int(v) > 0}
    clean_main = {k: int(v) for k, v in main.items() if int(v) > 0}
    pool_row = _counts_row(clean_pool, catalog_len)
    deck_row = _counts_row(clean_main, catalog_len)

    limited = _unscoped_limited()
    _, can_stop = limited.available(deck_row, max_cards=60, pools=pool_row)
    if not bool(can_stop[0]):
        raise ValueError("Limited.available reports can_stop=False")
    legal = limited.legal(deck_row, pools=pool_row)
    if not bool(legal[0]):
        raise ValueError("Limited.legal returned False")

    side = {
        name: count - clean_main.get(name, 0)
        for name, count in clean_pool.items()
        if count > clean_main.get(name, 0)
    }
    deck = managym.Deck(clean_main, side)
    issues = managym.check_decks([deck])
    if any(issues):
        raise ValueError(f"managym.check_decks reported issues: {issues}")
    return deck


def _largest_remainder(weights: Sequence[float], total: int) -> list[int]:
    if total <= 0:
        return [0] * len(weights)
    w = np.maximum(np.asarray(weights, dtype=np.float64), 0.0)
    s = float(w.sum())
    if s <= 0.0:
        w = np.ones(len(weights), dtype=np.float64)
        s = float(w.sum())
    exact = (w / s) * float(total)
    floors = np.floor(exact).astype(np.int64)
    rem = exact - floors
    need = int(total - floors.sum())
    if need > 0:
        for idx in np.argsort(-rem, kind="stable")[:need]:
            floors[int(idx)] += 1
    return [int(x) for x in floors.tolist()]


def allocate_basics(
    nonland_counts: Mapping[str, int],
    nonbasic_land_counts: Mapping[str, int],
    total_lands: int,
    *,
    allowed_colors: frozenset[int] | None = None,
    splash_color: int | None = None,
) -> dict[str, int]:
    """Allocate `total_lands - sum(nonbasic_land_counts)` basics crediting only unconditional sources."""
    info, _ = catalog_deck_info()
    nb_lands = sum(int(v) for v in nonbasic_land_counts.values())
    num_basics = max(0, total_lands - nb_lands)
    if num_basics == 0:
        return {}

    pips = np.zeros(5, dtype=np.float64)
    nb_sources = np.zeros(5, dtype=np.float64)
    for name, cnt in nonland_counts.items():
        if cnt <= 0:
            continue
        card = info[name]
        if allowed_colors is None:
            for c in range(5):
                pips[c] += card.pips[c] * cnt
        else:
            hybrid_contrib = np.zeros(5, dtype=np.float64)
            for group in card.hybrid_groups:
                for c in group:
                    hybrid_contrib[c] += 0.5
            for c in range(5):
                non_hybrid = max(0.0, card.pips[c] - hybrid_contrib[c])
                if non_hybrid > 0.0:
                    pips[c] += non_hybrid * cnt
            for group in card.hybrid_groups:
                active_in_group = group & allowed_colors
                targets = active_in_group if active_in_group else group
                share = 1.0 / len(targets)
                for c in targets:
                    pips[c] += share * cnt

    for name, cnt in nonbasic_land_counts.items():
        if cnt <= 0:
            continue
        card = info[name]
        for c in range(5):
            if card.unconditional_colors[c]:
                nb_sources[c] += cnt

    basics = [0, 0, 0, 0, 0]
    remaining = num_basics

    if splash_color is not None and pips[splash_color] > 0.0:
        need_splash = max(0, min(3, int(round(3 - nb_sources[splash_color]))))
        if need_splash == 0 and nb_sources[splash_color] < 2:
            need_splash = 1
        take = min(remaining, need_splash)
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
            and (basics[splash_color] + nb_sources[splash_color]) >= 3
        ):
            weights[splash_color] = 0.0
        if weights.sum() <= 0.0:
            weights = pips.copy()
        if weights.sum() <= 0.0:
            weights = np.ones(5, dtype=np.float64)

        active_mask = weights > 0.0
        current = np.asarray(basics, dtype=np.float64) + nb_sources
        total_active_slots = float(current[active_mask].sum()) + float(remaining)
        pip_share = weights / float(weights.sum())
        target_sources = pip_share * total_active_slots
        deficit = np.where(active_mask, np.maximum(0.0, target_sources - current), 0.0)
        if deficit.sum() <= 1e-9:
            deficit = weights
        extra = _largest_remainder(deficit.tolist(), remaining)
        for c in range(5):
            basics[c] += extra[c]

    return {WUBRG_BASICS[c]: basics[c] for c in range(5) if basics[c] > 0}


def select_fixing_lands(
    pool_cards: Mapping[str, int],
    active_colors: frozenset[int],
    *,
    splash_color: int | None = None,
    max_nonbasic_lands: int = 4,
) -> dict[str, int]:
    """Select unconditional fixing lands (incl. chosen-color & MDFC) without filter-land false positives."""
    info, _ = catalog_deck_info()
    scored: list[tuple[int, str]] = []
    for name in sorted(pool_cards):
        card = info[name]
        if not card.is_land or card.is_basic:
            continue
        uncond_matched = sum(1 for c in active_colors if card.unconditional_colors[c])
        all_matched = sum(1 for c in active_colors if card.produced_colors[c])
        helps_splash = splash_color is not None and (
            card.unconditional_colors[splash_color]
            or (card.is_mdfc_land and card.produced_colors[splash_color])
        )
        if (
            uncond_matched >= 2
            or (helps_splash and uncond_matched >= 1)
            or (card.is_mdfc_land and all_matched >= 2)
        ):
            priority = (
                uncond_matched
                + (3 if helps_splash else 0)
                + (1 if card.is_cycling_land else 0)
            )
            for _ in range(int(pool_cards[name])):
                scored.append((priority, name))
    scored.sort(key=lambda item: (-item[0], item[1]))
    chosen: Counter[str] = Counter()
    for _, name in scored[:max_nonbasic_lands]:
        chosen[name] += 1
    return dict(chosen)


def rank_two_color_cores(
    pool_cards: Mapping[str, int],
) -> list[tuple[tuple[int, int], int, int]]:
    """Rank all 10 2-color pairs by `(castable_nonlands, colored_in_pair)` descending."""
    info, _ = catalog_deck_info()
    ranked: list[tuple[tuple[int, int], int, int]] = []
    for pair in itertools.combinations(range(5), 2):
        allowed = frozenset(pair)
        castable = 0
        colored = 0
        for name, count in pool_cards.items():
            card = info[name]
            if card.is_land:
                continue
            if card.castable_in(allowed):
                castable += int(count)
                if card.required_colors or card.hybrid_groups:
                    colored += int(count)
        ranked.append((pair, castable, colored))
    ranked.sort(key=lambda item: (-item[1], -item[2], item[0]))
    return ranked


# ---------------------------------------------------------------------------
# Candidate & Gauntlet records


@dataclass(frozen=True)
class CandidateDeck:
    """A legal, verified 40-card candidate build for one Limited pool."""

    pool_id: str
    main: tuple[tuple[str, int], ...]
    core_colors: tuple[int, ...]
    splash_color: int | None = None
    total_lands: int = DEFAULT_LANDS
    tag: str = ""
    is_rank1_core: bool = False

    @property
    def main_dict(self) -> dict[str, int]:
        return dict(self.main)

    @property
    def signature(self) -> tuple[tuple[str, int], ...]:
        return self.main

    def to_deck(
        self, pool_cards: Mapping[str, int], *, verify: bool = True
    ) -> managym.Deck:
        main = self.main_dict
        if verify:
            return verify_limited_deck(pool_cards, main, require_exact_40=True)
        side = {
            name: count - main.get(name, 0)
            for name, count in pool_cards.items()
            if count > main.get(name, 0)
        }
        return managym.Deck(main, side)


@dataclass(frozen=True)
class GauntletDeck:
    """One fixed zero-human opponent deck built from a disjoint non-eval pool."""

    gauntlet_index: int
    pool_id: str
    color_pair: tuple[int, int]
    profile: GauntletProfile
    main: tuple[tuple[str, int], ...]
    sideboard: tuple[tuple[str, int], ...]
    total_lands: int
    tag: str

    @property
    def is_fast_archetype(self) -> bool:
        return self.profile in ("aggro16", "low17")

    def to_deck(self) -> managym.Deck:
        return managym.Deck(dict(self.main), dict(self.sideboard))


def _expand_copies(counts: Mapping[str, int]) -> list[str]:
    out: list[str] = []
    for name in sorted(counts):
        out.extend([name] * int(counts[name]))
    return out


def _sample_spells_with_profile(
    pool_cards: Mapping[str, int],
    allowed: frozenset[int],
    target_spells: int,
    *,
    profile: CurveProfile,
    rng: np.random.Generator,
) -> list[str]:
    """Sample `target_spells` nonland spells castable in `allowed` under a curve profile."""
    info, _ = catalog_deck_info()
    castable: list[str] = []
    fallback: list[tuple[float, str]] = []
    for name in sorted(pool_cards):
        card = info[name]
        if card.is_land:
            continue
        copies = int(pool_cards[name])
        if card.castable_in(allowed):
            castable.extend([name] * copies)
        else:
            off = card.off_color_pips(allowed)
            for _ in range(copies):
                fallback.append((off, name))

    if len(castable) <= target_spells:
        picked = list(castable)
        need = target_spells - len(picked)
        if need > 0 and fallback:
            jitter = rng.random(len(fallback))
            order = sorted(
                range(len(fallback)), key=lambda i: (fallback[i][0], float(jitter[i]))
            )
            picked.extend(fallback[i][1] for i in order[:need])
        return picked

    _, fractions = _CURVE_PROFILES[profile]
    if fractions is None:
        indices = rng.choice(len(castable), size=target_spells, replace=False)
        return [castable[int(i)] for i in sorted(indices.tolist())]

    buckets: dict[str, list[str]] = {"low": [], "mid": [], "high": []}
    for name in castable:
        mv = info[name].mana_value
        if mv <= 2:
            buckets["low"].append(name)
        elif mv <= 4:
            buckets["mid"].append(name)
        else:
            buckets["high"].append(name)
    for key in buckets:
        perm = rng.permutation(len(buckets[key])).tolist()
        buckets[key] = [buckets[key][i] for i in perm]

    low_q = round(target_spells * fractions[0])
    mid_q = round(target_spells * fractions[1])
    high_q = max(0, target_spells - low_q - mid_q)
    quotas = {"low": low_q, "mid": mid_q, "high": high_q}

    picked: list[str] = []
    leftovers_by_bucket: dict[str, list[str]] = {}
    for key in ("low", "mid", "high"):
        take = min(quotas[key], len(buckets[key]))
        picked.extend(buckets[key][:take])
        leftovers_by_bucket[key] = buckets[key][take:]

    need = target_spells - len(picked)
    if need > 0:
        if profile in ("aggro16", "low17"):
            fill_order = ("low", "mid", "high")
        elif profile == "value18":
            fill_order = ("mid", "high", "low")
        else:
            fill_order = ("mid", "low", "high")
        for key in fill_order:
            if need <= 0:
                break
            extra = leftovers_by_bucket[key]
            if not extra:
                continue
            perm = rng.permutation(len(extra)).tolist()
            take = min(need, len(extra))
            picked.extend(extra[i] for i in perm[:take])
            need -= take
    return picked


def _assemble_candidate(
    pool_id: str,
    pool_cards: Mapping[str, int],
    spell_list: Sequence[str],
    nonbasic_lands: Mapping[str, int],
    *,
    core_colors: tuple[int, ...],
    splash_color: int | None,
    total_lands: int,
    tag: str,
    is_rank1_core: bool = False,
) -> CandidateDeck:
    spell_counts = Counter(spell_list)
    nb_land_counts = {k: int(v) for k, v in nonbasic_lands.items() if int(v) > 0}
    actual_spells = sum(spell_counts.values())
    eff_lands = TARGET_DECK_SIZE - actual_spells
    if sum(nb_land_counts.values()) > eff_lands:
        trimmed: Counter[str] = Counter()
        for name in _expand_copies(nb_land_counts)[:eff_lands]:
            trimmed[name] += 1
        nb_land_counts = dict(trimmed)
    allowed = frozenset(
        (*core_colors, splash_color) if splash_color is not None else core_colors
    )
    basics = allocate_basics(
        spell_counts,
        nb_land_counts,
        eff_lands,
        allowed_colors=allowed,
        splash_color=splash_color,
    )
    main: Counter[str] = Counter(spell_counts)
    main.update(nb_land_counts)
    main.update(basics)
    verify_limited_deck(pool_cards, main, require_exact_40=True)
    return CandidateDeck(
        pool_id=pool_id,
        main=tuple(sorted((k, int(v)) for k, v in main.items() if int(v) > 0)),
        core_colors=core_colors,
        splash_color=splash_color,
        total_lands=eff_lands,
        tag=tag,
        is_rank1_core=is_rank1_core,
    )


# ---------------------------------------------------------------------------
# Zero-Human Cross-Pool Field Gauntlet (strictly disjoint non-eval train pools)


def _pair_castable_count(pool_cards: Mapping[str, int], pair: tuple[int, int]) -> int:
    info, _ = catalog_deck_info()
    allowed = frozenset(pair)
    return sum(
        int(cnt)
        for name, cnt in pool_cards.items()
        if not info[name].is_land and info[name].castable_in(allowed)
    )


def _stable_pool_hash(pool_id: str, seed: int) -> str:
    return sha256(f"gauntlet:{seed}:{pool_id}".encode()).hexdigest()


def build_zero_human_gauntlet(
    train_pools: Sequence[Pool],
    *,
    excluded_pool_ids: frozenset[str],
    gauntlet_size: int = 20,
    seed: int = 590_000,
) -> tuple[GauntletDeck, ...]:
    """Construct a fixed diverse zero-human gauntlet from disjoint training pools.

    Never reads `Pool.human_build`. Covers all 10 two-color pairs across
    aggro16 / low17 / balanced17 / value18 curves using distinct `train` pools
    guaranteed disjoint from `excluded_pool_ids`.
    """
    if gauntlet_size < 2:
        raise ValueError(f"gauntlet_size must be >= 2, got {gauntlet_size}")

    eligible: list[Pool] = []
    seen_ids: set[str] = set()
    for pool in train_pools:
        if pool.split != "train":
            raise ValueError(
                f"gauntlet pool {pool.id!r} has split={pool.split!r}; expected 'train'"
            )
        if pool.id in excluded_pool_ids or pool.id in seen_ids:
            continue
        seen_ids.add(pool.id)
        eligible.append(pool)

    if len(eligible) < gauntlet_size:
        raise ValueError(
            f"need at least {gauntlet_size} disjoint train pools, found {len(eligible)}"
        )

    # Precompute each pool's rank-1 pair and hash tie-breaker (touching only `id` and `cards`).
    pool_rank1: dict[str, tuple[tuple[int, int], int]] = {}
    for pool in eligible:
        top_pair, top_castable, _ = rank_two_color_cores(pool.cards)[0]
        pool_rank1[pool.id] = (top_pair, top_castable)

    all_pairs = list(itertools.combinations(range(5), 2))
    # Build slot plan: cycle across all 10 pairs, alternating fast (aggro16/low17) and
    # midrange/control (balanced17/value18) so every pair gets balanced representation.
    slot_plan: list[tuple[tuple[int, int], GauntletProfile]] = []
    for round_idx in range((gauntlet_size + len(all_pairs) - 1) // len(all_pairs)):
        for pair_idx, pair in enumerate(all_pairs):
            if len(slot_plan) >= gauntlet_size:
                break
            if round_idx % 2 == 0:
                profile: GauntletProfile = "aggro16" if pair_idx % 2 == 0 else "low17"
            else:
                profile = "balanced17" if pair_idx % 2 == 0 else "value18"
            slot_plan.append((pair, profile))

    used_pool_ids: set[str] = set()
    gauntlet: list[GauntletDeck] = []

    for g_idx, (pair, profile) in enumerate(slot_plan):
        # Prefer pools whose rank-1 deepest core IS `pair` with >= 26 castable spells,
        # sorted deterministically by salted hash (avoiding pathological extremes).
        primary = [
            pool
            for pool in eligible
            if pool.id not in used_pool_ids
            and pool_rank1[pool.id][0] == pair
            and pool_rank1[pool.id][1] >= 26
        ]
        if primary:
            primary.sort(key=lambda p: (_stable_pool_hash(p.id, seed + g_idx), p.id))
            chosen = primary[0]
        else:
            fallback = [pool for pool in eligible if pool.id not in used_pool_ids]
            fallback.sort(
                key=lambda p: (
                    0 if pool_rank1[p.id][0] == pair else 1,
                    -_pair_castable_count(p.cards, pair),
                    _stable_pool_hash(p.id, seed + g_idx),
                    p.id,
                )
            )
            chosen = fallback[0]

        used_pool_ids.add(chosen.id)
        allowed = frozenset(pair)
        target_lands, _ = _CURVE_PROFILES[profile]
        rng = np.random.default_rng(seed + 10_000 + g_idx * 97)
        spells = _sample_spells_with_profile(
            chosen.cards,
            allowed,
            TARGET_DECK_SIZE - target_lands,
            profile=profile,
            rng=rng,
        )
        nb_lands = select_fixing_lands(chosen.cards, allowed, max_nonbasic_lands=4)
        cand = _assemble_candidate(
            chosen.id,
            chosen.cards,
            spells,
            nb_lands,
            core_colors=pair,
            splash_color=None,
            total_lands=target_lands,
            tag=f"g{g_idx:02d}-{WUBRG_LETTERS[pair[0]]}{WUBRG_LETTERS[pair[1]]}-{profile}",
            is_rank1_core=(pool_rank1[chosen.id][0] == pair),
        )
        deck = cand.to_deck(chosen.cards, verify=True)
        gauntlet.append(
            GauntletDeck(
                gauntlet_index=g_idx,
                pool_id=chosen.id,
                color_pair=pair,
                profile=profile,
                main=tuple(sorted((k, int(v)) for k, v in deck.main.items())),
                sideboard=tuple(sorted((k, int(v)) for k, v in deck.sideboard.items())),
                total_lands=cand.total_lands,
                tag=cand.tag,
            )
        )

    assert used_pool_ids.isdisjoint(excluded_pool_ids)
    return tuple(gauntlet)


def select_gauntlet_schedule(
    gauntlet: Sequence[GauntletDeck],
    *,
    pool_index: int,
    total_needed: int,
    seed: int,
) -> list[int]:
    """Deterministic opponent sequence interleaving fast & midrange/control across color pairs."""
    if not gauntlet:
        raise ValueError("gauntlet must be non-empty")
    rng = np.random.default_rng(seed + pool_index * 7_919)

    fast = [g.gauntlet_index for g in gauntlet if g.is_fast_archetype]
    slow = [g.gauntlet_index for g in gauntlet if not g.is_fast_archetype]
    if not fast or not slow:
        order = [int(i) for i in rng.permutation(len(gauntlet)).tolist()]
    else:
        fast_perm = [fast[int(i)] for i in rng.permutation(len(fast)).tolist()]
        slow_perm = [slow[int(i)] for i in rng.permutation(len(slow)).tolist()]
        # Offset slow list so consecutive `(fast, slow)` pairs tend to have distinct color pairs.
        if len(slow_perm) > 1 and (
            gauntlet[fast_perm[0]].color_pair == gauntlet[slow_perm[0]].color_pair
        ):
            slow_perm = slow_perm[1:] + slow_perm[:1]
        order = []
        max_len = max(len(fast_perm), len(slow_perm))
        for i in range(max_len):
            if i < len(fast_perm):
                order.append(fast_perm[i])
            if i < len(slow_perm):
                order.append(slow_perm[i])

    out: list[int] = []
    while len(out) < total_needed:
        out.extend(order)
    return out[:total_needed]


# ---------------------------------------------------------------------------
# Clean v1 base search space (2-color core enumeration + 1-card local swaps)
# NO rank-1 anchoring, NO +8 pp switch margin, NO noisy 16/18-land swap steps!


def _splash_fixing_count(
    pool_cards: Mapping[str, int],
    base: frozenset[int],
    splash: int,
) -> int:
    info, _ = catalog_deck_info()
    total = 0
    for name, count in pool_cards.items():
        card = info[name]
        if not card.unconditional_colors[splash]:
            continue
        if card.is_land and not card.is_basic:
            if any(card.unconditional_colors[c] for c in base) or card.is_fixing:
                total += int(count)
        elif not card.is_land and card.castable_in(base) and card.is_fixing:
            total += int(count)
    return total


def _build_splash_candidate(
    pool: Pool,
    base_pair: tuple[int, int],
    splash_color: int,
    *,
    rng: np.random.Generator,
    tag: str,
) -> CandidateDeck | None:
    info, _ = catalog_deck_info()
    base_set = frozenset(base_pair)
    all_colors = base_set | {splash_color}
    single_pip_splash: list[str] = []
    multi_pip_splash: list[str] = []
    for name in sorted(pool.cards):
        card = info[name]
        if card.is_land or card.castable_in(base_set):
            continue
        if not card.castable_in(all_colors):
            continue
        copies = int(pool.cards[name])
        if card.pips[splash_color] <= 1.0:
            single_pip_splash.extend([name] * copies)
        else:
            multi_pip_splash.extend([name] * copies)
    splash_pool = single_pip_splash if single_pip_splash else multi_pip_splash
    if not splash_pool:
        return None
    perm = rng.permutation(len(splash_pool)).tolist()
    n_splash = min(len(splash_pool), int(rng.integers(1, 4)))
    picked_splash = [splash_pool[i] for i in perm[:n_splash]]

    splash_counts = Counter(picked_splash)
    remaining_pool = {
        name: count - splash_counts.get(name, 0)
        for name, count in pool.cards.items()
        if count > splash_counts.get(name, 0)
    }
    target_base = (TARGET_DECK_SIZE - DEFAULT_LANDS) - len(picked_splash)
    base_spells = _sample_spells_with_profile(
        remaining_pool, base_set, target_base, profile="v1_curve", rng=rng
    )
    nb_lands = select_fixing_lands(
        pool.cards, all_colors, splash_color=splash_color, max_nonbasic_lands=4
    )
    return _assemble_candidate(
        pool.id,
        pool.cards,
        [*base_spells, *picked_splash],
        nb_lands,
        core_colors=base_pair,
        splash_color=splash_color,
        total_lands=DEFAULT_LANDS,
        tag=tag,
        is_rank1_core=False,
    )


def generate_v1_core_candidates(
    pool: Pool,
    *,
    max_candidates: int = 12,
    min_viable_depth: int = 18,
    seed: int = 0,
) -> list[CandidateDeck]:
    """Clean v1 17-land 2-color core + splash enumeration with corrected mana parsing."""
    rng = np.random.default_rng(seed)
    ranked = rank_two_color_cores(pool.cards)
    rank1_pair = ranked[0][0]
    candidates: list[CandidateDeck] = []
    seen: set[tuple[tuple[str, int], ...]] = set()

    def _add(cand: CandidateDeck | None) -> None:
        if cand is None or len(candidates) >= max_candidates:
            return
        if cand.signature not in seen:
            seen.add(cand.signature)
            candidates.append(cand)

    viable = [item for item in ranked if item[1] >= min_viable_depth]
    if len(viable) < 4:
        viable = ranked[:4]
    viable = viable[:6]

    per_core_modes: list[tuple[CurveProfile, ...]] = [
        ("v1_curve", "random17", "random17"),
        ("v1_curve", "random17"),
        ("v1_curve",),
        ("v1_curve",),
        ("v1_curve",),
        ("v1_curve",),
    ]
    for rank_idx, ((c1, c2), _, _) in enumerate(viable):
        allowed = frozenset((c1, c2))
        nb_lands = select_fixing_lands(pool.cards, allowed, max_nonbasic_lands=4)
        for sample_idx, profile in enumerate(per_core_modes[rank_idx]):
            spells = _sample_spells_with_profile(
                pool.cards,
                allowed,
                TARGET_DECK_SIZE - DEFAULT_LANDS,
                profile=profile,
                rng=rng,
            )
            _add(
                _assemble_candidate(
                    pool.id,
                    pool.cards,
                    spells,
                    nb_lands,
                    core_colors=(c1, c2),
                    splash_color=None,
                    total_lands=DEFAULT_LANDS,
                    tag=f"core-{WUBRG_LETTERS[c1]}{WUBRG_LETTERS[c2]}-{sample_idx}",
                    is_rank1_core=((c1, c2) == rank1_pair),
                )
            )

    splash_options: list[tuple[int, tuple[int, int], int]] = []
    for base_pair, _, _ in viable[:3]:
        base_set = frozenset(base_pair)
        for splash_c in range(5):
            if splash_c in base_set:
                continue
            fixing = _splash_fixing_count(pool.cards, base_set, splash_c)
            if fixing >= 1:
                splash_options.append((fixing, base_pair, splash_c))
    splash_options.sort(key=lambda item: (-item[0], item[1], item[2]))
    for _, base_pair, splash_c in splash_options[:3]:
        _add(
            _build_splash_candidate(
                pool,
                base_pair,
                splash_c,
                rng=rng,
                tag=(
                    f"splash-{WUBRG_LETTERS[base_pair[0]]}{WUBRG_LETTERS[base_pair[1]]}"
                    f"+{WUBRG_LETTERS[splash_c]}"
                ),
            )
        )

    attempts = 0
    while len(candidates) < max_candidates and attempts < 24:
        pair = viable[attempts % min(2, len(viable))][0]
        allowed = frozenset(pair)
        nb_lands = select_fixing_lands(pool.cards, allowed, max_nonbasic_lands=4)
        profile: CurveProfile = "random17" if attempts % 2 == 0 else "v1_curve"
        spells = _sample_spells_with_profile(
            pool.cards,
            allowed,
            TARGET_DECK_SIZE - DEFAULT_LANDS,
            profile=profile,
            rng=rng,
        )
        _add(
            _assemble_candidate(
                pool.id,
                pool.cards,
                spells,
                nb_lands,
                core_colors=pair,
                splash_color=None,
                total_lands=DEFAULT_LANDS,
                tag=f"topup-{WUBRG_LETTERS[pair[0]]}{WUBRG_LETTERS[pair[1]]}-{attempts}",
                is_rank1_core=(pair == rank1_pair),
            )
        )
        attempts += 1

    return candidates


def _split_main_parts(
    main: Mapping[str, int],
) -> tuple[Counter[str], Counter[str], Counter[str]]:
    info, _ = catalog_deck_info()
    spells: Counter[str] = Counter()
    nb_lands: Counter[str] = Counter()
    basics: Counter[str] = Counter()
    for name, count in main.items():
        if count <= 0:
            continue
        card = info[name]
        if card.is_basic:
            basics[name] += int(count)
        elif card.is_land:
            nb_lands[name] += int(count)
        else:
            spells[name] += int(count)
    return spells, nb_lands, basics


def _in_color_sideboard_spells(
    pool_cards: Mapping[str, int],
    main_spells: Mapping[str, int],
    allowed: frozenset[int],
) -> list[str]:
    info, _ = catalog_deck_info()
    out: list[str] = []
    for name in sorted(pool_cards):
        card = info[name]
        if card.is_land:
            continue
        rem = int(pool_cards[name]) - int(main_spells.get(name, 0))
        if rem > 0 and card.castable_in(allowed):
            out.extend([name] * rem)
    return out


def generate_v1_swap_neighbors(
    pool: Pool,
    parent: CandidateDeck,
    *,
    count: int,
    rng: np.random.Generator,
    tag_prefix: str,
) -> list[CandidateDeck]:
    """Generate distinct legal 1-card in-color spell swaps (and 1 basic-split tweak).

    Strictly preserves `parent.total_lands` (no rejected 16/18-land mirror steps).
    """
    allowed = frozenset(
        (*parent.core_colors, parent.splash_color)
        if parent.splash_color is not None
        else parent.core_colors
    )
    spells, nb_lands, basics = _split_main_parts(parent.main_dict)
    sb_spells = _in_color_sideboard_spells(pool.cards, spells, allowed)
    main_spell_list = _expand_copies(spells)

    neighbors: list[CandidateDeck] = []
    seen: set[tuple[tuple[str, int], ...]] = {parent.signature}

    def _try_add(cand: CandidateDeck | None) -> None:
        if cand is None or len(neighbors) >= count:
            return
        if cand.signature not in seen:
            seen.add(cand.signature)
            neighbors.append(cand)

    # Optional 1-slot basic-land split tweak (+1 one active basic, -1 another).
    active_basic_names = [name for name in WUBRG_BASICS if basics.get(name, 0) >= 2]
    if len(active_basic_names) >= 2 and count >= 3:
        i_drop, i_add = rng.choice(len(active_basic_names), size=2, replace=False)
        tweaked = Counter(parent.main_dict)
        tweaked[active_basic_names[int(i_drop)]] -= 1
        tweaked[active_basic_names[int(i_add)]] += 1
        try:
            verify_limited_deck(pool.cards, tweaked, require_exact_40=True)
            _try_add(
                CandidateDeck(
                    pool_id=pool.id,
                    main=tuple(
                        sorted((k, int(v)) for k, v in tweaked.items() if int(v) > 0)
                    ),
                    core_colors=parent.core_colors,
                    splash_color=parent.splash_color,
                    total_lands=parent.total_lands,
                    tag=f"{tag_prefix}-mana-shift",
                    is_rank1_core=parent.is_rank1_core,
                )
            )
        except ValueError:
            pass

    attempts = 0
    max_attempts = max(24, count * 10)
    while (
        len(neighbors) < count
        and attempts < max_attempts
        and sb_spells
        and main_spell_list
    ):
        drop_idx = int(rng.integers(0, len(main_spell_list)))
        add_idx = int(rng.integers(0, len(sb_spells)))
        new_spells = [s for idx, s in enumerate(main_spell_list) if idx != drop_idx]
        new_spells.append(sb_spells[add_idx])
        _try_add(
            _assemble_candidate(
                pool.id,
                pool.cards,
                new_spells,
                nb_lands,
                core_colors=parent.core_colors,
                splash_color=parent.splash_color,
                total_lands=parent.total_lands,
                tag=f"{tag_prefix}-swap1-{attempts}",
                is_rank1_core=parent.is_rank1_core,
            )
        )
        attempts += 1

    return neighbors


# ---------------------------------------------------------------------------
# Batched CRN search game runner (uses `play_policy_games` on MLX/CUDA/CPU)


@dataclass(frozen=True)
class SearchGameRequest:
    """One directed game `(deck_a on play vs deck_b on draw)` with fixed deal/policy seeds."""

    deck_a: managym.Deck
    deck_b: managym.Deck
    deal_seed: int
    policy_seed: int


@dataclass(frozen=True)
class SearchGameBatchResult:
    scores_a: tuple[float, ...]
    completed: int
    failed: int
    wall_seconds: float


type BatchScorer = Callable[
    [Sequence[SearchGameRequest], int, bool], SearchGameBatchResult
]


def make_policy_batch_scorer(
    evaluator: PolicyEvaluator,
    *,
    streams: int = 128,
) -> BatchScorer:
    """Create a batched CRN full-game scorer backed by a frozen `PolicyEvaluator`."""

    def _score_batch(
        requests: Sequence[SearchGameRequest],
        max_steps: int,
        use_value_tail: bool,
    ) -> SearchGameBatchResult:
        del use_value_tail
        if not requests:
            return SearchGameBatchResult((), 0, 0, 0.0)
        started = perf_counter()
        all_scores: list[float] = []
        completed = 0
        failed = 0

        for offset in range(0, len(requests), streams):
            chunk = requests[offset : offset + streams]
            games = [
                PolicyGame(
                    setup=Match(
                        MatchConfig(
                            hero_deck=dict(req.deck_a.main),
                            villain_deck=dict(req.deck_b.main),
                            hero_sideboard=dict(req.deck_a.sideboard),
                            villain_sideboard=dict(req.deck_b.sideboard),
                            decklists="closed",
                        )
                    ).to_rust(),
                    seed=req.deal_seed,
                )
                for req in chunk
            ]
            seeds = [req.policy_seed for req in chunk]
            outcomes = play_policy_games(
                evaluator.policy.observation_space,
                games,
                seeds,
                evaluator.prepare,
                lambda batch: (evaluator(batch), None),
                lambda _v, _w: None,
                max_steps=max_steps,
                censor_game_errors=True,
            )
            for outcome in outcomes:
                if outcome.failure is None:
                    completed += 1
                    if outcome.winner is None:
                        all_scores.append(0.5)
                    else:
                        all_scores.append(1.0 if outcome.winner == 0 else 0.0)
                else:
                    failed += 1
                    all_scores.append(0.5)

        return SearchGameBatchResult(
            scores_a=tuple(all_scores),
            completed=completed,
            failed=failed,
            wall_seconds=perf_counter() - started,
        )

    return _score_batch


# ---------------------------------------------------------------------------
# Search configuration and output records


class DeckSearchGauntletConfig(StrictModel):
    """Matched-budget configuration (~164-172 full games/pool) for Stage 2.2C."""

    gauntlet_size: int = Field(default=20, ge=4)
    max_candidates: int = Field(default=12, ge=4)
    min_viable_depth: int = Field(default=18, ge=10)
    # Stage B: 12 -> 6 -> 3 -> 2 elites (48 + 24 + 12 = 84 games/pool)
    stage_b_r1_opponents: int = Field(default=2, ge=2)
    stage_b_r1_keep: int = Field(default=6, ge=3)
    stage_b_r2_opponents: int = Field(default=2, ge=2)
    stage_b_r2_keep: int = Field(default=3, ge=2)
    stage_b_r3_opponents: int = Field(default=2, ge=2)
    # Stage C: 2 rounds x (parent + 3 1-card swaps) x 4 opps x 2 legs = 64
    #          + finalist playoff (2-3 decks x 4 opps x 2 legs = 16-24) -> 80-88 games/pool
    stage_c_rounds: int = Field(default=2, ge=1)
    stage_c_neighbors: tuple[int, ...] = (3, 3)
    stage_c_round_opponents: int = Field(default=4, ge=2)
    stage_c_final_opponents: int = Field(default=4, ge=2)
    # Diagnostic gate: candidate objective vs held-out vs-human rank correlation
    diagnostic_pools_per_set: int = Field(default=6, ge=2)
    diagnostic_opponents: int = Field(default=6, ge=2)
    # Engine caps
    full_game_max_steps: int = Field(default=10_000, ge=20)
    streams: int = Field(default=128, ge=2)
    seed: int = Field(default=590_001, ge=0)

    @model_validator(mode="after")
    def _even_opponent_counts(self) -> "DeckSearchGauntletConfig":
        for field_name in (
            "stage_b_r1_opponents",
            "stage_b_r2_opponents",
            "stage_b_r3_opponents",
            "stage_c_round_opponents",
            "stage_c_final_opponents",
            "diagnostic_opponents",
        ):
            val = getattr(self, field_name)
            if val % 2 != 0:
                raise ValueError(
                    f"{field_name} must be even for exact 50/50 dual-pilot split, got {val}"
                )
        return self


@dataclass(frozen=True)
class ArmSearchOutput:
    """Outputs and telemetry for one deckbuilder arm over a set of pools."""

    arm: ArmName
    decks: tuple[CandidateDeck, ...]
    stage_b_decks: tuple[CandidateDeck, ...]
    wall_seconds: float
    full_games: int
    failed_games: int
    pilot_game_counts: tuple[int, ...] = ()
    extra: dict[str, Any] = field(default_factory=dict)

    @property
    def seconds_per_pool(self) -> float:
        return self.wall_seconds / max(1, len(self.decks))

    @property
    def games_per_pool(self) -> float:
        return self.full_games / max(1, len(self.decks))


# ---------------------------------------------------------------------------
# Cross-pool gauntlet CRN scoring & search runner


def _score_candidates_vs_gauntlet(
    pools: Sequence[Pool],
    pool_candidates: Sequence[Sequence[CandidateDeck]],
    gauntlet: Sequence[GauntletDeck],
    opponent_slices: Sequence[Sequence[int]],
    *,
    scorers: Sequence[BatchScorer],
    seed_base: int,
    max_steps: int,
) -> tuple[list[list[float]], list[list[list[float]]], tuple[int, ...], int]:
    """Score every pool's candidates against shared CRN gauntlet opponents.

    When `len(scorers) == 2` and each opponent slice has even length, every
    candidate plays an exact 50/50 split across `scorers[0]` and `scorers[1]`.
    Returns `(candidate_means, per_opp_scores, pilot_game_counts, total_failed)`.
    """
    if not scorers:
        raise ValueError("scorers must contain at least one BatchScorer")
    n_pilots = len(scorers)
    gauntlet_decks = [g.to_deck() for g in gauntlet]
    deck_cache: dict[tuple[int, tuple[tuple[str, int], ...]], managym.Deck] = {}

    def _get_cand_deck(p_idx: int, cand: CandidateDeck) -> managym.Deck:
        key = (p_idx, cand.signature)
        d = deck_cache.get(key)
        if d is None:
            d = cand.to_deck(pools[p_idx].cards, verify=False)
            deck_cache[key] = d
        return d

    pilot_requests: list[list[SearchGameRequest]] = [[] for _ in range(n_pilots)]
    pilot_meta: list[list[tuple[int, int, int, bool]]] = [[] for _ in range(n_pilots)]

    for p_idx, (cands, opp_ids) in enumerate(
        zip(pool_candidates, opponent_slices, strict=True)
    ):
        for opp_ord, g_idx in enumerate(opp_ids):
            opp_deck = gauntlet_decks[g_idx]
            pilot_idx = (opp_ord + p_idx) % n_pilots
            deal_seed = seed_base + p_idx * 1_000 + opp_ord * 37
            pol_seed = seed_base + p_idx * 10_000 + opp_ord * 71
            for c_idx, cand in enumerate(cands):
                c_deck = _get_cand_deck(p_idx, cand)
                pilot_requests[pilot_idx].append(
                    SearchGameRequest(c_deck, opp_deck, deal_seed, pol_seed)
                )
                pilot_meta[pilot_idx].append((p_idx, c_idx, opp_ord, False))
                pilot_requests[pilot_idx].append(
                    SearchGameRequest(opp_deck, c_deck, deal_seed, pol_seed + 1)
                )
                pilot_meta[pilot_idx].append((p_idx, c_idx, opp_ord, True))

    per_opp_totals: list[list[list[float]]] = [
        [[0.0] * len(opponent_slices[p_idx]) for _ in cands]
        for p_idx, cands in enumerate(pool_candidates)
    ]
    per_opp_counts: list[list[list[int]]] = [
        [[0] * len(opponent_slices[p_idx]) for _ in cands]
        for p_idx, cands in enumerate(pool_candidates)
    ]

    pilot_game_counts: list[int] = []
    total_failed = 0
    for pilot_idx, scorer in enumerate(scorers):
        reqs = pilot_requests[pilot_idx]
        pilot_game_counts.append(len(reqs))
        if not reqs:
            continue
        res = scorer(reqs, max_steps, False)
        total_failed += res.failed
        for (p_idx, c_idx, opp_ord, swapped), score_first in zip(
            pilot_meta[pilot_idx], res.scores_a, strict=True
        ):
            score_c = (1.0 - score_first) if swapped else score_first
            per_opp_totals[p_idx][c_idx][opp_ord] += score_c
            per_opp_counts[p_idx][c_idx][opp_ord] += 1

    per_opp_means: list[list[list[float]]] = [
        [
            [
                per_opp_totals[p][c][o] / per_opp_counts[p][c][o]
                if per_opp_counts[p][c][o] > 0
                else 0.5
                for o in range(len(opponent_slices[p]))
            ]
            for c in range(len(cands))
        ]
        for p, cands in enumerate(pool_candidates)
    ]
    cand_means: list[list[float]] = [
        [
            float(np.mean(per_opp_means[p][c])) if per_opp_means[p][c] else 0.5
            for c in range(len(cands))
        ]
        for p, cands in enumerate(pool_candidates)
    ]
    return cand_means, per_opp_means, tuple(pilot_game_counts), total_failed


def run_gauntlet_search(
    arm: Literal["gauntlet-single-pilot", "gauntlet-dual-pilot"],
    pools: Sequence[Pool],
    gauntlet: Sequence[GauntletDeck],
    scorers: Sequence[BatchScorer],
    config: DeckSearchGauntletConfig,
    *,
    initial_candidates: Sequence[Sequence[CandidateDeck]] | None = None,
) -> ArmSearchOutput:
    """Run Stage B + Stage C search scored strictly against the zero-human cross-pool gauntlet."""
    if arm == "gauntlet-single-pilot" and len(scorers) != 1:
        raise ValueError("gauntlet-single-pilot requires exactly 1 scorer")
    if arm == "gauntlet-dual-pilot" and len(scorers) != 2:
        raise ValueError("gauntlet-dual-pilot requires exactly 2 scorers")

    started = perf_counter()
    if initial_candidates is None:
        pool_cands = [
            generate_v1_core_candidates(
                pool,
                max_candidates=config.max_candidates,
                min_viable_depth=config.min_viable_depth,
                seed=config.seed + 100 + i,
            )
            for i, pool in enumerate(pools)
        ]
    else:
        pool_cands = [list(cands) for cands in initial_candidates]

    total_opps_needed = (
        config.stage_b_r1_opponents
        + config.stage_b_r2_opponents
        + config.stage_b_r3_opponents
        + config.stage_c_rounds * config.stage_c_round_opponents
        + config.stage_c_final_opponents
    )
    schedules = [
        select_gauntlet_schedule(
            gauntlet,
            pool_index=p_idx,
            total_needed=total_opps_needed,
            seed=config.seed + 5_000,
        )
        for p_idx in range(len(pools))
    ]

    pilot_totals = [0] * len(scorers)
    total_failed = 0
    cursor = 0

    def _add_counts(p_counts: tuple[int, ...], failed: int) -> None:
        nonlocal total_failed
        for idx, n in enumerate(p_counts):
            pilot_totals[idx] += n
        total_failed += failed

    # --- Stage B: Cumulative CRN Successive Halving (12 -> 6 -> 3 -> 2 elites) ---
    # Round 1
    r1_opps = [
        sched[cursor : cursor + config.stage_b_r1_opponents] for sched in schedules
    ]
    cursor += config.stage_b_r1_opponents
    r1_scores, _, pc1, f1 = _score_candidates_vs_gauntlet(
        pools,
        pool_cands,
        gauntlet,
        r1_opps,
        scorers=scorers,
        seed_base=config.seed + 10_000,
        max_steps=config.full_game_max_steps,
    )
    _add_counts(pc1, f1)

    r2_cands: list[list[CandidateDeck]] = []
    r2_prev_sum: list[list[float]] = []
    w1 = float(config.stage_b_r1_opponents)
    for cands, scores in zip(pool_cands, r1_scores, strict=True):
        keep = min(config.stage_b_r1_keep, len(cands))
        order = sorted(range(len(cands)), key=lambda i: (-scores[i], i))[:keep]
        r2_cands.append([cands[i] for i in order])
        r2_prev_sum.append([scores[i] * w1 for i in order])

    # Round 2 (cumulative with Round 1 CRN scores)
    r2_opps = [
        sched[cursor : cursor + config.stage_b_r2_opponents] for sched in schedules
    ]
    cursor += config.stage_b_r2_opponents
    r2_scores, _, pc2, f2 = _score_candidates_vs_gauntlet(
        pools,
        r2_cands,
        gauntlet,
        r2_opps,
        scorers=scorers,
        seed_base=config.seed + 20_000,
        max_steps=config.full_game_max_steps,
    )
    _add_counts(pc2, f2)

    r3_cands: list[list[CandidateDeck]] = []
    r3_prev_sum: list[list[float]] = []
    w2 = float(config.stage_b_r2_opponents)
    w12 = w1 + w2
    for cands, prev_sum, scores in zip(r2_cands, r2_prev_sum, r2_scores, strict=True):
        cum = [(prev_sum[i] + scores[i] * w2) / w12 for i in range(len(cands))]
        keep = min(config.stage_b_r2_keep, len(cands))
        order = sorted(range(len(cands)), key=lambda i: (-cum[i], i))[:keep]
        r3_cands.append([cands[i] for i in order])
        r3_prev_sum.append([prev_sum[i] + scores[i] * w2 for i in order])

    # Round 3 (cumulative with Rounds 1+2 -> top 2 elites, no forced rank-1 anchoring)
    r3_opps = [
        sched[cursor : cursor + config.stage_b_r3_opponents] for sched in schedules
    ]
    cursor += config.stage_b_r3_opponents
    r3_scores, _, pc3, f3 = _score_candidates_vs_gauntlet(
        pools,
        r3_cands,
        gauntlet,
        r3_opps,
        scorers=scorers,
        seed_base=config.seed + 30_000,
        max_steps=config.full_game_max_steps,
    )
    _add_counts(pc3, f3)

    stage_b_games = sum(pilot_totals)
    stage_b_winners: list[CandidateDeck] = []
    elites: list[tuple[CandidateDeck, ...]] = []
    w3 = float(config.stage_b_r3_opponents)
    w123 = w12 + w3
    for cands, prev_sum, scores in zip(r3_cands, r3_prev_sum, r3_scores, strict=True):
        cum = [(prev_sum[i] + scores[i] * w3) / w123 for i in range(len(cands))]
        order = sorted(range(len(cands)), key=lambda i: (-cum[i], i))
        stage_b_winners.append(cands[order[0]])
        elites.append(tuple(cands[i] for i in order[:2]))

    # --- Stage C: 1-card local swaps on elite #0 against fresh CRN gauntlet opponents ---
    current_e0 = [pe[0] for pe in elites]
    swaps_accepted = 0
    for round_idx in range(config.stage_c_rounds):
        k_nb = config.stage_c_neighbors[
            min(round_idx, len(config.stage_c_neighbors) - 1)
        ]
        round_groups: list[list[CandidateDeck]] = []
        for p_idx, (pool, parent) in enumerate(zip(pools, current_e0, strict=True)):
            rng = np.random.default_rng(
                config.seed + 100_000 + round_idx * 1_000 + p_idx
            )
            neighbors = generate_v1_swap_neighbors(
                pool,
                parent,
                count=k_nb,
                rng=rng,
                tag_prefix=f"g-r{round_idx + 1}",
            )
            # Parent is always index 0 so every neighbor shares identical CRN gauntlet games.
            round_groups.append([parent, *neighbors])

        rc_opps = [
            sched[cursor : cursor + config.stage_c_round_opponents]
            for sched in schedules
        ]
        cursor += config.stage_c_round_opponents
        rc_scores, _, pc_r, f_r = _score_candidates_vs_gauntlet(
            pools,
            round_groups,
            gauntlet,
            rc_opps,
            scorers=scorers,
            seed_base=config.seed + 200_000 + round_idx * 50_000,
            max_steps=config.full_game_max_steps,
        )
        _add_counts(pc_r, f_r)

        next_e0: list[CandidateDeck] = []
        for p_idx, (group, scores) in enumerate(
            zip(round_groups, rc_scores, strict=True)
        ):
            parent_score = scores[0]
            if len(group) > 1:
                best_nb_idx = 1 + int(np.argmax(scores[1:]))
                if scores[best_nb_idx] > parent_score + 1e-6:
                    next_e0.append(group[best_nb_idx])
                    swaps_accepted += 1
                    continue
            next_e0.append(group[0])
        current_e0 = next_e0

    # --- Finalist playoff: deduped {e0_after_swaps, e1_from_stage_b, stage_b_winner} ---
    finalists: list[list[CandidateDeck]] = []
    for p_idx, (e0_now, pe, sb_win) in enumerate(
        zip(current_e0, elites, stage_b_winners, strict=True)
    ):
        uniq: list[CandidateDeck] = []
        seen_sig: set[tuple[tuple[str, int], ...]] = set()
        candidates_in = (e0_now, *(pe[1:]), sb_win)
        for cand in candidates_in:
            if cand.signature not in seen_sig:
                seen_sig.add(cand.signature)
                uniq.append(cand)
        finalists.append(uniq)

    fin_opps = [
        sched[cursor : cursor + config.stage_c_final_opponents] for sched in schedules
    ]
    fin_scores, _, pc_fin, f_fin = _score_candidates_vs_gauntlet(
        pools,
        finalists,
        gauntlet,
        fin_opps,
        scorers=scorers,
        seed_base=config.seed + 400_000,
        max_steps=config.full_game_max_steps,
    )
    _add_counts(pc_fin, f_fin)

    winners: list[CandidateDeck] = []
    changed_from_b = 0
    for p_idx, (cands, scores) in enumerate(zip(finalists, fin_scores, strict=True)):
        order = sorted(range(len(cands)), key=lambda i: (-scores[i], i))
        winner = cands[order[0]]
        if winner.signature != stage_b_winners[p_idx].signature:
            changed_from_b += 1
        winners.append(winner)

    total_games = sum(pilot_totals)
    switched = sum(1 for w in winners if not w.is_rank1_core)
    return ArmSearchOutput(
        arm=arm,
        decks=tuple(winners),
        stage_b_decks=tuple(stage_b_winners),
        wall_seconds=perf_counter() - started,
        full_games=total_games,
        failed_games=total_failed,
        pilot_game_counts=tuple(pilot_totals),
        extra={
            "stage_b_games": stage_b_games,
            "stage_c_games": total_games - stage_b_games,
            "games_per_pool": round(total_games / max(1, len(pools)), 2),
            "pilot_game_counts": list(pilot_totals),
            "swaps_accepted": swaps_accepted,
            "changed_from_stage_b": changed_from_b,
            "core_switch_count": switched,
            "core_switch_rate": round(switched / max(1, len(pools)), 4),
            "splash_count": sum(1 for w in winners if w.splash_color is not None),
            "land_count_histogram": dict(
                sorted(Counter(w.total_lands for w in winners).items())
            ),
        },
    )


# ---------------------------------------------------------------------------
# Self-contained v1 same-pool baseline fallback (used in smoke or fresh hosts)


def paired_round_robin_pairs(n: int, opponents_per_item: int) -> list[tuple[int, int]]:
    """Deterministic near-regular undirected pairings on `0..n-1`."""
    if n <= 1:
        return []
    k = min(opponents_per_item, n - 1)
    if k == n - 1:
        return list(itertools.combinations(range(n), 2))
    pairs: set[tuple[int, int]] = set()
    for d in range(1, (k // 2) + 1):
        for i in range(n):
            j = (i + d) % n
            if i != j:
                a, b = (i, j) if i < j else (j, i)
                pairs.add((a, b))
    if k % 2 == 1 and n % 2 == 0:
        half = n // 2
        for i in range(half):
            pairs.add((i, i + half))
    degree = Counter[int]()
    for a, b in pairs:
        degree[a] += 1
        degree[b] += 1
    for i in range(n):
        while degree[i] < k:
            candidates = [
                j for j in range(n) if j != i and ((min(i, j), max(i, j)) not in pairs)
            ]
            if not candidates:
                break
            j = min(candidates, key=lambda idx: (degree[idx], idx))
            a, b = (i, j) if i < j else (j, i)
            pairs.add((a, b))
            degree[i] += 1
            degree[j] += 1
    return sorted(pairs)


def _run_same_pool_round(
    pools: Sequence[Pool],
    pool_candidates: Sequence[Sequence[CandidateDeck]],
    pair_lists: Sequence[Sequence[tuple[int, int]]],
    *,
    deals_per_pair: int,
    seed_base: int,
    scorer: BatchScorer,
    max_steps: int,
) -> tuple[list[list[float]], int, int]:
    requests: list[SearchGameRequest] = []
    meta: list[tuple[int, int, int, bool]] = []
    deck_cache: dict[tuple[int, tuple[tuple[str, int], ...]], managym.Deck] = {}

    def _get(p_idx: int, cand: CandidateDeck) -> managym.Deck:
        key = (p_idx, cand.signature)
        d = deck_cache.get(key)
        if d is None:
            d = cand.to_deck(pools[p_idx].cards, verify=False)
            deck_cache[key] = d
        return d

    for p_idx, (cands, pairs) in enumerate(
        zip(pool_candidates, pair_lists, strict=True)
    ):
        for pair_ord, (i, j) in enumerate(pairs):
            di = _get(p_idx, cands[i])
            dj = _get(p_idx, cands[j])
            for deal_ord in range(deals_per_pair):
                deal_seed = seed_base + p_idx * 1_000 + deal_ord * 17
                pol_seed = seed_base + p_idx * 10_000 + pair_ord * 13 + deal_ord * 31
                requests.append(SearchGameRequest(di, dj, deal_seed, pol_seed))
                meta.append((p_idx, i, j, False))
                requests.append(SearchGameRequest(dj, di, deal_seed, pol_seed + 1))
                meta.append((p_idx, i, j, True))

    result = scorer(requests, max_steps, False)
    totals = [[0.0] * len(cands) for cands in pool_candidates]
    counts = [[0] * len(cands) for cands in pool_candidates]
    for (p_idx, i, j, swapped), score_first in zip(meta, result.scores_a, strict=True):
        si = (1.0 - score_first) if swapped else score_first
        totals[p_idx][i] += si
        counts[p_idx][i] += 1
        totals[p_idx][j] += 1.0 - si
        counts[p_idx][j] += 1
    means = [
        [
            totals[p][c] / counts[p][c] if counts[p][c] > 0 else 0.5
            for c in range(len(cands))
        ]
        for p, cands in enumerate(pool_candidates)
    ]
    return means, len(requests), result.failed


def run_stage_c_v1_baseline(
    pools: Sequence[Pool],
    scorer: BatchScorer,
    *,
    full_game_max_steps: int = 10_000,
    seed: int = 354_001,
    max_candidates: int = 12,
    r1_opponents: int = 2,
    r2_opponents: int = 3,
    r3_deals: int = 2,
    c_rounds: int = 2,
    c_neighbors: int = 4,
    c_final_deals: int = 2,
) -> ArmSearchOutput:
    """Self-contained v1 (`354ce3`) same-pool baseline fallback for smoke/fresh hosts."""
    started = perf_counter()
    pool_cands = [
        generate_v1_core_candidates(
            pool, max_candidates=max_candidates, seed=seed + 100 + i
        )
        for i, pool in enumerate(pools)
    ]
    total_games = 0
    total_failed = 0

    r1_pairs = [paired_round_robin_pairs(len(c), r1_opponents) for c in pool_cands]
    r1_scores, g1, f1 = _run_same_pool_round(
        pools,
        pool_cands,
        r1_pairs,
        deals_per_pair=1,
        seed_base=seed + 10_000,
        scorer=scorer,
        max_steps=full_game_max_steps,
    )
    total_games += g1
    total_failed += f1

    r2_cands = [
        [
            cands[i]
            for i in sorted(range(len(cands)), key=lambda i: (-scores[i], i))[
                : max(3, min(6, (len(cands) + 1) // 2))
            ]
        ]
        for cands, scores in zip(pool_cands, r1_scores, strict=True)
    ]
    r2_pairs = [paired_round_robin_pairs(len(c), r2_opponents) for c in r2_cands]
    r2_scores, g2, f2 = _run_same_pool_round(
        pools,
        r2_cands,
        r2_pairs,
        deals_per_pair=1,
        seed_base=seed + 20_000,
        scorer=scorer,
        max_steps=full_game_max_steps,
    )
    total_games += g2
    total_failed += f2

    r3_cands = [
        [
            cands[i]
            for i in sorted(range(len(cands)), key=lambda i: (-scores[i], i))[
                : min(3, len(cands))
            ]
        ]
        for cands, scores in zip(r2_cands, r2_scores, strict=True)
    ]
    r3_pairs = [list(itertools.combinations(range(len(c)), 2)) for c in r3_cands]
    r3_scores, g3, f3 = _run_same_pool_round(
        pools,
        r3_cands,
        r3_pairs,
        deals_per_pair=r3_deals,
        seed_base=seed + 30_000,
        scorer=scorer,
        max_steps=full_game_max_steps,
    )
    total_games += g3
    total_failed += f3

    stage_b_winners: list[CandidateDeck] = []
    elites: list[tuple[CandidateDeck, ...]] = []
    for cands, scores in zip(r3_cands, r3_scores, strict=True):
        order = sorted(range(len(cands)), key=lambda i: (-scores[i], i))
        stage_b_winners.append(cands[order[0]])
        elites.append(tuple(cands[i] for i in order[:2]))

    current_e0 = [pe[0] for pe in elites]
    for round_idx in range(c_rounds):
        groups: list[list[CandidateDeck]] = []
        for p_idx, (pool, parent) in enumerate(zip(pools, current_e0, strict=True)):
            rng = np.random.default_rng(seed + 100_000 + round_idx * 1_000 + p_idx)
            nbs = generate_v1_swap_neighbors(
                pool,
                parent,
                count=c_neighbors,
                rng=rng,
                tag_prefix=f"v1-r{round_idx + 1}",
            )
            groups.append([parent, *nbs])
        pairs = [[(0, j) for j in range(1, len(g))] for g in groups]
        scores, g_r, f_r = _run_same_pool_round(
            pools,
            groups,
            pairs,
            deals_per_pair=2,
            seed_base=seed + 200_000 + round_idx * 50_000,
            scorer=scorer,
            max_steps=full_game_max_steps,
        )
        total_games += g_r
        total_failed += f_r
        next_e0: list[CandidateDeck] = []
        for group, sc in zip(groups, scores, strict=True):
            if len(group) > 1:
                bi = 1 + int(np.argmax(sc[1:]))
                if sc[bi] > 0.5 + 1e-6:
                    next_e0.append(group[bi])
                    continue
            next_e0.append(group[0])
        current_e0 = next_e0

    finalists: list[list[CandidateDeck]] = []
    for e0_now, pe, sb_win in zip(current_e0, elites, stage_b_winners, strict=True):
        uniq: list[CandidateDeck] = []
        seen_sig: set[tuple[tuple[str, int], ...]] = set()
        for cand in (e0_now, *(pe[1:]), sb_win):
            if cand.signature not in seen_sig:
                seen_sig.add(cand.signature)
                uniq.append(cand)
        finalists.append(uniq)
    f_pairs = [list(itertools.combinations(range(len(c)), 2)) for c in finalists]
    f_scores, g_fin, f_fin = _run_same_pool_round(
        pools,
        finalists,
        f_pairs,
        deals_per_pair=c_final_deals,
        seed_base=seed + 400_000,
        scorer=scorer,
        max_steps=full_game_max_steps,
    )
    total_games += g_fin
    total_failed += f_fin

    winners = [
        cands[sorted(range(len(cands)), key=lambda i: (-scores[i], i))[0]]
        for cands, scores in zip(finalists, f_scores, strict=True)
    ]
    switched = sum(1 for w in winners if not w.is_rank1_core)
    return ArmSearchOutput(
        arm="v1-same-pool",
        decks=tuple(winners),
        stage_b_decks=tuple(stage_b_winners),
        wall_seconds=perf_counter() - started,
        full_games=total_games,
        failed_games=total_failed,
        pilot_game_counts=(total_games,),
        extra={
            "source": "fresh-v1-fallback",
            "core_switch_count": switched,
            "core_switch_rate": round(switched / max(1, len(pools)), 4),
            "splash_count": sum(1 for w in winners if w.splash_color is not None),
            "land_count_histogram": dict(
                sorted(Counter(w.total_lands for w in winners).items())
            ),
        },
    )


# ---------------------------------------------------------------------------
# Diagnostic Gate: Objective-vs-Human Rank Correlation (Spearman rho / Pearson r)


def _rankdata_average(values: Sequence[float]) -> np.ndarray:
    arr = np.asarray(values, dtype=np.float64)
    n = len(arr)
    if n == 0:
        return np.empty(0, dtype=np.float64)
    order = np.argsort(arr, kind="mergesort")
    ranks = np.empty(n, dtype=np.float64)
    i = 0
    while i < n:
        j = i + 1
        while j < n and arr[order[j]] == arr[order[i]]:
            j += 1
        avg_rank = 0.5 * (i + j - 1) + 1.0
        ranks[order[i:j]] = avg_rank
        i = j
    return ranks


def pearson_corr(x: Sequence[float], y: Sequence[float]) -> float:
    """Pearson correlation coefficient; returns 0.0 when either vector is constant."""
    a = np.asarray(x, dtype=np.float64)
    b = np.asarray(y, dtype=np.float64)
    if len(a) < 2 or len(a) != len(b):
        return 0.0
    da = a - a.mean()
    db = b - b.mean()
    denom = float(np.linalg.norm(da) * np.linalg.norm(db))
    if denom <= 1e-12:
        return 0.0
    return float(np.dot(da, db) / denom)


def spearman_corr(x: Sequence[float], y: Sequence[float]) -> float:
    """Tie-aware Spearman rank correlation coefficient."""
    if len(x) < 2 or len(x) != len(y):
        return 0.0
    return pearson_corr(_rankdata_average(x), _rankdata_average(y))


def summarize_rank_correlation_diagnostic(
    pool_rows: Sequence[Mapping[str, Any]],
    *,
    seed: int = 590_777,
    draws: int = 5_000,
) -> dict[str, Any]:
    """Summarize within-pool and pooled Spearman rho / Pearson r + top-1 regret vs humans."""
    objectives = ("same_pool_geo", "gauntlet_single_geo", "gauntlet_dual")
    n_pools = len(pool_rows)
    if n_pools == 0:
        return {"n_pools": 0, "n_candidates": 0, "objectives": {}}

    rng = np.random.default_rng(seed)
    boot_indices = rng.integers(0, n_pools, size=(draws, n_pools), dtype=np.int64)

    def _pool_block_ci(per_pool_vals: Sequence[float]) -> tuple[float, float, float]:
        arr = np.asarray(per_pool_vals, dtype=np.float64)
        sample_means = arr[boot_indices].mean(axis=1)
        lo, hi = np.quantile(sample_means, [0.025, 0.975])
        return float(arr.mean()), float(lo), float(hi)

    def _pooled_corr_ci(
        obj_lists: Sequence[Sequence[float]],
        hum_lists: Sequence[Sequence[float]],
        fn: Callable[[Sequence[float], Sequence[float]], float],
        *,
        center_by_pool: bool,
    ) -> tuple[float, float, float]:
        def _flatten(idxs: Sequence[int]) -> tuple[list[float], list[float]]:
            xs: list[float] = []
            ys: list[float] = []
            for idx in idxs:
                ox = np.asarray(obj_lists[idx], dtype=np.float64)
                hy = np.asarray(hum_lists[idx], dtype=np.float64)
                if center_by_pool:
                    ox = ox - ox.mean()
                    hy = hy - hy.mean()
                xs.extend(ox.tolist())
                ys.extend(hy.tolist())
            return xs, ys

        full_x, full_y = _flatten(range(n_pools))
        point = fn(full_x, full_y)
        boot_vals = np.empty(draws, dtype=np.float64)
        for d in range(draws):
            bx, by = _flatten(boot_indices[d].tolist())
            boot_vals[d] = fn(bx, by)
        lo, hi = np.quantile(boot_vals, [0.025, 0.975])
        return point, float(lo), float(hi)

    hum_lists = [list(row["vs_human_referee"]) for row in pool_rows]
    half_a_lists = [list(row["vs_human_half_a"]) for row in pool_rows]
    half_b_lists = [list(row["vs_human_half_b"]) for row in pool_rows]
    split_within_rho = [
        spearman_corr(a, b) for a, b in zip(half_a_lists, half_b_lists, strict=True)
    ]
    split_within_r = [
        pearson_corr(a, b) for a, b in zip(half_a_lists, half_b_lists, strict=True)
    ]
    sh_rho, sh_rho_lo, sh_rho_hi = _pool_block_ci(split_within_rho)
    sh_r, sh_r_lo, sh_r_hi = _pool_block_ci(split_within_r)
    sh_pool_rho, sh_pool_lo, sh_pool_hi = _pooled_corr_ci(
        half_a_lists, half_b_lists, spearman_corr, center_by_pool=True
    )

    out_obj: dict[str, Any] = {}
    for obj in objectives:
        obj_lists = [list(row[obj]) for row in pool_rows]
        within_rho = [
            spearman_corr(o, h) for o, h in zip(obj_lists, hum_lists, strict=True)
        ]
        within_r = [
            pearson_corr(o, h) for o, h in zip(obj_lists, hum_lists, strict=True)
        ]
        w_rho, w_rho_lo, w_rho_hi = _pool_block_ci(within_rho)
        w_r, w_r_lo, w_r_hi = _pool_block_ci(within_r)
        pc_rho, pc_rho_lo, pc_rho_hi = _pooled_corr_ci(
            obj_lists, hum_lists, spearman_corr, center_by_pool=True
        )
        pc_r, pc_r_lo, pc_r_hi = _pooled_corr_ci(
            obj_lists, hum_lists, pearson_corr, center_by_pool=True
        )
        raw_rho, raw_rho_lo, raw_rho_hi = _pooled_corr_ci(
            obj_lists, hum_lists, spearman_corr, center_by_pool=False
        )
        raw_r, raw_r_lo, raw_r_hi = _pooled_corr_ci(
            obj_lists, hum_lists, pearson_corr, center_by_pool=False
        )

        top1_vs_human: list[float] = []
        top1_regret: list[float] = []
        top3_overlap: list[float] = []
        for o, h in zip(obj_lists, hum_lists, strict=True):
            pick = int(np.argmax(o))
            top1_vs_human.append(float(h[pick]))
            top1_regret.append(float(max(h) - h[pick]))
            k = min(3, len(o))
            top_o = set(sorted(range(len(o)), key=lambda i: (-o[i], i))[:k])
            top_h = set(sorted(range(len(h)), key=lambda i: (-h[i], i))[:k])
            top3_overlap.append(len(top_o & top_h) / max(1, k))

        t1_mean, t1_lo, t1_hi = _pool_block_ci(top1_vs_human)
        reg_mean, reg_lo, reg_hi = _pool_block_ci(top1_regret)
        ov_mean, ov_lo, ov_hi = _pool_block_ci(top3_overlap)

        out_obj[obj] = {
            "within_pool_spearman": {
                "mean": w_rho,
                "ci_lower": w_rho_lo,
                "ci_upper": w_rho_hi,
            },
            "within_pool_pearson": {
                "mean": w_r,
                "ci_lower": w_r_lo,
                "ci_upper": w_r_hi,
            },
            "pooled_centered_spearman": {
                "mean": pc_rho,
                "ci_lower": pc_rho_lo,
                "ci_upper": pc_rho_hi,
            },
            "pooled_centered_pearson": {
                "mean": pc_r,
                "ci_lower": pc_r_lo,
                "ci_upper": pc_r_hi,
            },
            "pooled_raw_spearman": {
                "mean": raw_rho,
                "ci_lower": raw_rho_lo,
                "ci_upper": raw_rho_hi,
            },
            "pooled_raw_pearson": {
                "mean": raw_r,
                "ci_lower": raw_r_lo,
                "ci_upper": raw_r_hi,
            },
            "top1_vs_human": {"mean": t1_mean, "ci_lower": t1_lo, "ci_upper": t1_hi},
            "top1_regret": {"mean": reg_mean, "ci_lower": reg_lo, "ci_upper": reg_hi},
            "top3_overlap": {"mean": ov_mean, "ci_lower": ov_lo, "ci_upper": ov_hi},
        }

    # Paired correlation deltas (gauntlet_single - same_pool, gauntlet_dual - same_pool, dual - single).
    paired_deltas: dict[str, Any] = {}
    for label, hi_key, lo_key in (
        ("gauntlet_single_minus_same_pool", "gauntlet_single_geo", "same_pool_geo"),
        ("gauntlet_dual_minus_same_pool", "gauntlet_dual", "same_pool_geo"),
        ("gauntlet_dual_minus_gauntlet_single", "gauntlet_dual", "gauntlet_single_geo"),
    ):
        hi_rho = [
            spearman_corr(row[hi_key], row["vs_human_referee"]) for row in pool_rows
        ]
        lo_rho = [
            spearman_corr(row[lo_key], row["vs_human_referee"]) for row in pool_rows
        ]
        diff_rho = [a - b for a, b in zip(hi_rho, lo_rho, strict=True)]
        m_d, lo_d, hi_d = _pool_block_ci(diff_rho)
        paired_deltas[label] = {
            "within_pool_spearman_delta": m_d,
            "ci_lower": lo_d,
            "ci_upper": hi_d,
        }

    return {
        "n_pools": n_pools,
        "n_candidates": sum(len(h) for h in hum_lists),
        "vs_human_split_half_ceiling": {
            "within_pool_spearman": {
                "mean": sh_rho,
                "ci_lower": sh_rho_lo,
                "ci_upper": sh_rho_hi,
            },
            "within_pool_pearson": {
                "mean": sh_r,
                "ci_lower": sh_r_lo,
                "ci_upper": sh_r_hi,
            },
            "pooled_centered_spearman": {
                "mean": sh_pool_rho,
                "ci_lower": sh_pool_lo,
                "ci_upper": sh_pool_hi,
            },
        },
        "objectives": out_obj,
        "paired_within_pool_spearman_deltas": paired_deltas,
    }


def run_rank_correlation_diagnostic(
    pools: Sequence[Pool],
    human_decks: Sequence[managym.Deck],
    gauntlet: Sequence[GauntletDeck],
    *,
    geo_scorer: BatchScorer,
    flat_scorer: BatchScorer,
    referee_scorer: BatchScorer,
    config: DeckSearchGauntletConfig,
    seed_offset: int = 0,
) -> dict[str, Any]:
    """Measure candidate objective-vs-human rank correlation on a held-out diagnostic slice.

    For each diagnostic pool's 12 initial candidates, compares matched 12-game/candidate
    scores from `same_pool_geo`, `gauntlet_single_geo`, and `gauntlet_dual` against
    12-game/candidate vs-human win rate under strictly held-out `tla-pure-rl-s91002`.
    """
    started = perf_counter()
    diag_seed = config.seed + 700_000 + seed_offset
    k_opps = config.diagnostic_opponents
    pool_cands = [
        generate_v1_core_candidates(
            pool,
            max_candidates=config.max_candidates,
            min_viable_depth=config.min_viable_depth,
            seed=config.seed + 100 + i,
        )
        for i, pool in enumerate(pools)
    ]

    # 1. Same-pool candidate-vs-candidate fitness under `geo-fast` (k_opps x 2 legs = 12 games/cand).
    same_pairs = [paired_round_robin_pairs(len(c), k_opps) for c in pool_cands]
    same_scores, g_same, f_same = _run_same_pool_round(
        pools,
        pool_cands,
        same_pairs,
        deals_per_pair=1,
        seed_base=diag_seed + 10_000,
        scorer=geo_scorer,
        max_steps=config.full_game_max_steps,
    )

    # 2. Cross-pool gauntlet fitness under `geo-fast` (k_opps x 2 legs = 12 games/cand).
    opp_slices = [
        select_gauntlet_schedule(
            gauntlet, pool_index=p_idx, total_needed=k_opps, seed=diag_seed + 20_000
        )
        for p_idx in range(len(pools))
    ]
    g_single_scores, g_single_per_opp, pc_gs, f_gs = _score_candidates_vs_gauntlet(
        pools,
        pool_cands,
        gauntlet,
        opp_slices,
        scorers=(geo_scorer,),
        seed_base=diag_seed + 30_000,
        max_steps=config.full_game_max_steps,
    )

    # 3. Dual-pilot gauntlet fitness: reuse even-indexed opps (0, 2, 4) from `geo-fast` and
    #    score odd-indexed opps (1, 3, 5) under `flat-9set` -> exact 50/50 matched opps!
    odd_opp_slices = [[sl[o] for o in range(1, len(sl), 2)] for sl in opp_slices]
    _, g_flat_per_opp, pc_gf, f_gf = _score_candidates_vs_gauntlet(
        pools,
        pool_cands,
        gauntlet,
        odd_opp_slices,
        scorers=(flat_scorer,),
        seed_base=diag_seed + 40_000,
        max_steps=config.full_game_max_steps,
    )
    g_dual_scores: list[list[float]] = []
    for p_idx, cands in enumerate(pool_cands):
        pool_dual: list[float] = []
        for c_idx in range(len(cands)):
            geo_half = [
                g_single_per_opp[p_idx][c_idx][o]
                for o in range(0, len(opp_slices[p_idx]), 2)
            ]
            flat_half = g_flat_per_opp[p_idx][c_idx]
            pool_dual.append(float(np.mean([*geo_half, *flat_half])))
        g_dual_scores.append(pool_dual)

    # 4. Ground-truth vs-human win rate under strictly held-out `tla-pure-rl-s91002`
    #    (k_opps deals x 2 play/draw legs = 12 games/cand, split into two 6-game halves).
    hum_reqs: list[SearchGameRequest] = []
    hum_meta: list[tuple[int, int, int, bool]] = []
    for p_idx, (pool, cands, h_deck) in enumerate(
        zip(pools, pool_cands, human_decks, strict=True)
    ):
        for c_idx, cand in enumerate(cands):
            c_deck = cand.to_deck(pool.cards, verify=False)
            for deal_ord in range(k_opps):
                d_seed = diag_seed + 50_000 + p_idx * 1_000 + deal_ord * 41
                p_seed = diag_seed + 60_000 + p_idx * 10_000 + deal_ord * 83
                hum_reqs.append(SearchGameRequest(c_deck, h_deck, d_seed, p_seed))
                hum_meta.append((p_idx, c_idx, deal_ord, False))
                hum_reqs.append(SearchGameRequest(h_deck, c_deck, d_seed, p_seed + 1))
                hum_meta.append((p_idx, c_idx, deal_ord, True))

    hum_res = referee_scorer(hum_reqs, config.full_game_max_steps, False)
    half_cut = k_opps // 2
    hum_all_tot = [[0.0] * len(c) for c in pool_cands]
    hum_all_cnt = [[0] * len(c) for c in pool_cands]
    hum_a_tot = [[0.0] * len(c) for c in pool_cands]
    hum_a_cnt = [[0] * len(c) for c in pool_cands]
    hum_b_tot = [[0.0] * len(c) for c in pool_cands]
    hum_b_cnt = [[0] * len(c) for c in pool_cands]

    for (p_idx, c_idx, deal_ord, swapped), score_first in zip(
        hum_meta, hum_res.scores_a, strict=True
    ):
        sc = (1.0 - score_first) if swapped else score_first
        hum_all_tot[p_idx][c_idx] += sc
        hum_all_cnt[p_idx][c_idx] += 1
        if deal_ord < half_cut:
            hum_a_tot[p_idx][c_idx] += sc
            hum_a_cnt[p_idx][c_idx] += 1
        else:
            hum_b_tot[p_idx][c_idx] += sc
            hum_b_cnt[p_idx][c_idx] += 1

    pool_rows: list[dict[str, Any]] = []
    for p_idx, (pool, cands) in enumerate(zip(pools, pool_cands, strict=True)):
        pool_rows.append(
            {
                "pool_id": pool.id,
                "candidate_tags": [c.tag for c in cands],
                "same_pool_geo": same_scores[p_idx],
                "gauntlet_single_geo": g_single_scores[p_idx],
                "gauntlet_dual": g_dual_scores[p_idx],
                "vs_human_referee": [
                    hum_all_tot[p_idx][c] / max(1, hum_all_cnt[p_idx][c])
                    for c in range(len(cands))
                ],
                "vs_human_half_a": [
                    hum_a_tot[p_idx][c] / max(1, hum_a_cnt[p_idx][c])
                    for c in range(len(cands))
                ],
                "vs_human_half_b": [
                    hum_b_tot[p_idx][c] / max(1, hum_b_cnt[p_idx][c])
                    for c in range(len(cands))
                ],
            }
        )

    summary = summarize_rank_correlation_diagnostic(pool_rows, seed=diag_seed + 999)
    return {
        "wall_seconds": round(perf_counter() - started, 2),
        "games": {
            "same_pool_geo": g_same,
            "gauntlet_single_geo": sum(pc_gs),
            "gauntlet_dual_flat_extra": sum(pc_gf),
            "vs_human_referee": len(hum_reqs),
            "total": g_same + sum(pc_gs) + sum(pc_gf) + len(hum_reqs),
        },
        "failed_games": f_same + f_gs + f_gf + hum_res.failed,
        "summary": summary,
        "pools": pool_rows,
    }


# ---------------------------------------------------------------------------
# Structural deck diagnostics


def compute_deck_diagnostics(decks: Sequence[managym.Deck]) -> dict[str, float]:
    """Compute structural deck diagnostics (size, stop@40, lands, curve, colors, pip alignment)."""
    if not decks:
        return {}
    info, _ = catalog_deck_info()
    sizes: list[int] = []
    lands: list[int] = []
    basics: list[int] = []
    nb_lands: list[int] = []
    low_mv: list[int] = []
    mid_mv: list[int] = []
    high_mv: list[int] = []
    creatures: list[int] = []
    colors_all_pip: list[int] = []
    colors_required: list[int] = []
    pip_cosines: list[float] = []
    stop_40 = 0

    for d in decks:
        total = sum(d.main.values())
        sizes.append(total)
        if total == TARGET_DECK_SIZE:
            stop_40 += 1
        land_n = basic_n = nb_land_n = low_n = mid_n = high_n = creat_n = 0
        pips = np.zeros(5, dtype=np.float64)
        sources = np.zeros(5, dtype=np.float64)
        req_colors: set[int] = set()
        for name, cnt in d.main.items():
            card = info.get(name)
            if card is None:
                continue
            for c in range(5):
                if card.unconditional_colors[c]:
                    sources[c] += cnt
            if card.is_land:
                land_n += cnt
                if card.is_basic:
                    basic_n += cnt
                else:
                    nb_land_n += cnt
            else:
                if card.is_creature:
                    creat_n += cnt
                if card.mana_value <= 2:
                    low_n += cnt
                elif card.mana_value <= 4:
                    mid_n += cnt
                else:
                    high_n += cnt
                req_colors.update(card.required_colors)
                for c in range(5):
                    pips[c] += card.pips[c] * cnt
        lands.append(land_n)
        basics.append(basic_n)
        nb_lands.append(nb_land_n)
        low_mv.append(low_n)
        mid_mv.append(mid_n)
        high_mv.append(high_n)
        creatures.append(creat_n)
        colors_all_pip.append(int(np.sum(pips > 0.0)))
        colors_required.append(len(req_colors))

        pip_sum = float(pips.sum())
        src_sum = float(sources.sum())
        if pip_sum > 0.0 and src_sum > 0.0:
            p_norm = pips / pip_sum
            s_norm = sources / src_sum
            denom = float(np.linalg.norm(p_norm) * np.linalg.norm(s_norm))
            pip_cosines.append(float(np.dot(p_norm, s_norm) / max(denom, 1e-12)))
        else:
            pip_cosines.append(0.0)

    return {
        "mean_deck_size": float(np.mean(sizes)),
        "stop_at_40_rate": float(stop_40 / len(decks)),
        "mean_land_count": float(np.mean(lands)),
        "mean_basic_count": float(np.mean(basics)),
        "mean_nonbasic_land_count": float(np.mean(nb_lands)),
        "mean_low_mv_spells": float(np.mean(low_mv)),
        "mean_mid_mv_spells": float(np.mean(mid_mv)),
        "mean_high_mv_spells": float(np.mean(high_mv)),
        "mean_creatures": float(np.mean(creatures)),
        "mean_spell_colors": float(np.mean(colors_all_pip)),
        "mean_required_colors": float(np.mean(colors_required)),
        "mana_pip_cosine": float(np.mean(pip_cosines)),
    }
