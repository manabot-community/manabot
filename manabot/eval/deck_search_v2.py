"""Zero-human-data test-time Limited deck search v2 over `managym.format.Limited`.

Constructs and refines legal 40-card Limited decks purely from a pool's cards
and printed rules metadata, using batched CRN play under a frozen policy
evaluator (zero human decklists, zero card-power priors, zero Torch/MLX imports
at module load).

Fixes over v1 (`354ce3`):
1. **Core stability:** Anchors the deepest 2-color core through Round 1 & Round 2,
   raises Round-1 CRN budget from 4 -> 12 games/candidate with interleaved
   cross-core pairings, requires >= 2 fixing sources for splash candidates, and
   only switches off the deepest 2-color core when a rival beats it by a clear
   margin (`core_switch_margin`).
2. **Utility/mono/cycling/MDFC nonbasic lands:** Parses chosen-color lands
   (e.g., Night Market), mono-color utility lands (e.g., Agna Qel'a, Foul Roads),
   colorless/conditional utility lands (e.g., Rumble Arena, Avishkar Raceway),
   and MDFC back-face lands; exposes them to candidate seeding AND local-swap
   add/drop search while keeping `allocate_basics` balanced against existing
   nonbasic color sources.
3. **Flexible low-curve & land-count seeds + 2-pass local swaps:** Replaces v1's
   rigid 35/45/20 17-land quota with diverse `aggro16`, `low17`, `balanced17`,
   and `value18` builds, paired with 2-pass CRN local swaps covering 1-card
   spell swaps, curve-shaving swaps, nonbasic land toggles, and explicit
   land-count +/-1 checks.
"""

from __future__ import annotations

from collections import Counter
from collections.abc import Callable, Mapping, Sequence
from dataclasses import dataclass, field
from functools import cache
import itertools
import json
import re
from time import perf_counter
from typing import Any, Literal

import numpy as np
from pydantic import Field

from manabot.env.match import Match
from manabot.eval.policy_games import DecisionWave, PolicyGame, play_policy_games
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

StageNameV2 = Literal[
    "random-2color-core",
    "stage-c-v1",
    "core-search-v2",
    "swap-search-v2",
]
STAGE_NAMES_V2: tuple[StageNameV2, ...] = (
    "random-2color-core",
    "stage-c-v1",
    "core-search-v2",
    "swap-search-v2",
)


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
        # Fetch-for-basic lands (e.g. Evolving Wilds) fix all 5 colors unconditionally.
        if "search your library for a basic land" in lower or (
            "search your library for up to two basic land" in lower
        ):
            all_colors = [True] * 5
            uncond = [True] * 5
            continue

        # Check whether the mana line has a mana-filter cost (e.g. `{1}, {T}:`) or
        # a type restriction (`spend this mana only`).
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
    """Detect non-mana utility text on a nonbasic land (cycling, scry, tokens, etc.)."""
    if definition.get("activated_abilities") or definition.get("abilities"):
        return True
    text = str(definition.get("text_box") or "").lower()
    if any(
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
    ):
        return True
    return False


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
    """Allocate `total_lands - sum(nonbasic_land_counts)` basics accounting for nonbasic sources.

    Credits only unconditional colored sources on nonbasic lands so conditional or
    filter lands (e.g. White Lotus Hideout, Rumble Arena) never starve true basics,
    and subtracts existing mono/dual sources when computing remaining basic demand
    so mono-color utility lands (e.g. Agna Qel'a) stay color-balanced.
    """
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

    # Guarantee splash color reaches >= 3 total unconditional sources (capped at 3 basics).
    if splash_color is not None and pips[splash_color] > 0.0:
        need_splash = max(0, min(3, int(round(3 - nb_sources[splash_color]))))
        if need_splash == 0 and nb_sources[splash_color] < 2:
            need_splash = 1
        take = min(remaining, need_splash)
        basics[splash_color] += take
        remaining -= take

    # Guarantee >= 1 basic for every active pip color that has < 2 unconditional nonbasic sources.
    active_colors = [c for c in range(5) if pips[c] > 0.0]
    for c in sorted(active_colors, key=lambda idx: -pips[idx]):
        if remaining <= 0:
            break
        if c == splash_color:
            continue
        if basics[c] == 0 and nb_sources[c] < 2.0:
            basics[c] += 1
            remaining -= 1

    # Allocate remaining basics to match target total colored sources proportional to pips.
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


def _expand_copies(counts: Mapping[str, int]) -> list[str]:
    out: list[str] = []
    for name in sorted(counts):
        out.extend([name] * int(counts[name]))
    return out


# ---------------------------------------------------------------------------
# Nonbasic land classification & selection (Fix 2)


def classify_pool_nonbasic_lands(
    pool_cards: Mapping[str, int],
    active_colors: frozenset[int],
    *,
    splash_color: int | None = None,
) -> dict[str, list[str]]:
    """Classify eligible nonbasic lands in `pool_cards` into fixing, on-color mono, and utility."""
    info, _ = catalog_deck_info()
    fixing: list[tuple[int, str]] = []
    mono_on_color: list[tuple[int, str]] = []
    utility: list[tuple[int, str]] = []

    for name in sorted(pool_cards):
        card = info[name]
        if not card.is_land or card.is_basic:
            continue
        copies = int(pool_cards[name])
        if copies <= 0:
            continue
        uncond_matched = sum(1 for c in active_colors if card.unconditional_colors[c])
        all_matched = sum(1 for c in active_colors if card.produced_colors[c])
        uncond_total = sum(1 for x in card.unconditional_colors if x)
        helps_splash = splash_color is not None and (
            card.unconditional_colors[splash_color]
            or card.produced_colors[splash_color]
        )

        # Tier 1: Multi-color fixing (e.g. duals, Evolving Wilds, Night Market, Verges, splash fixers).
        if (
            uncond_matched >= 2
            or (helps_splash and uncond_matched >= 1)
            or (card.is_mdfc_land and all_matched >= 2)
        ):
            prio = (
                uncond_matched
                + (3 if helps_splash else 0)
                + (1 if card.is_cycling_land else 0)
            )
            fixing.extend([(prio, name)] * copies)
        # Tier 2: On-color mono nonbasic land (e.g. Agna Qel'a, Abandoned Air Temple, Foul Roads).
        elif uncond_matched == 1 and uncond_total == 1:
            prio = (
                2
                + (1 if card.is_utility_land else 0)
                + (1 if card.is_cycling_land else 0)
            )
            mono_on_color.extend([(prio, name)] * copies)
        # Tier 3: Colorless / conditional-any-color / cycling utility lands (e.g. Rumble Arena,
        # Avishkar Raceway, Soulstone Sanctuary, White Lotus Hideout, Rogue's Passage).
        elif uncond_total == 0 and (
            card.is_utility_land or card.is_cycling_land or all_matched >= 1
        ):
            prio = (
                (2 if card.is_cycling_land else 0)
                + (1 if all_matched >= 2 else 0)
                + (1 if card.is_utility_land else 0)
            )
            utility.extend([(prio, name)] * copies)

    fixing.sort(key=lambda item: (-item[0], item[1]))
    mono_on_color.sort(key=lambda item: (-item[0], item[1]))
    utility.sort(key=lambda item: (-item[0], item[1]))
    return {
        "fixing": [name for _, name in fixing],
        "mono": [name for _, name in mono_on_color],
        "utility": [name for _, name in utility],
    }


def _select_v1_fixing_lands(
    pool_cards: Mapping[str, int],
    active_colors: frozenset[int],
    *,
    splash_color: int | None = None,
    max_nonbasic_lands: int = 4,
) -> dict[str, int]:
    """Reproduce v1 (`354ce3`) nonbasic selection (>=2 active colors only)."""
    info, _ = catalog_deck_info()
    scored: list[tuple[int, str]] = []
    for name in sorted(pool_cards):
        card = info[name]
        if not card.is_land or card.is_basic:
            continue
        matched = sum(1 for c in active_colors if card.produced_colors[c])
        helps_splash = splash_color is not None and card.produced_colors[splash_color]
        if matched >= 2 or (helps_splash and matched >= 1):
            priority = matched + (2 if helps_splash else 0)
            for _ in range(int(pool_cards[name])):
                scored.append((priority, name))
    scored.sort(key=lambda item: (-item[0], item[1]))
    chosen: Counter[str] = Counter()
    for _, name in scored[:max_nonbasic_lands]:
        chosen[name] += 1
    return dict(chosen)


def _select_v2_nonbasic_lands(
    pool_cards: Mapping[str, int],
    active_colors: frozenset[int],
    *,
    splash_color: int | None = None,
    max_nonbasic_lands: int = 4,
    max_colorless_utility: int = 1,
) -> dict[str, int]:
    """Select fixing, on-color mono utility, cycling, and capped colorless utility lands."""
    tiers = classify_pool_nonbasic_lands(
        pool_cards, active_colors, splash_color=splash_color
    )
    chosen: Counter[str] = Counter()
    used = 0
    for name in tiers["fixing"]:
        if used >= max_nonbasic_lands:
            break
        chosen[name] += 1
        used += 1
    for name in tiers["mono"]:
        if used >= max_nonbasic_lands:
            break
        chosen[name] += 1
        used += 1
    util_used = 0
    for name in tiers["utility"]:
        if used >= max_nonbasic_lands or util_used >= max_colorless_utility:
            break
        chosen[name] += 1
        used += 1
        util_used += 1
    return dict(chosen)


def _eligible_sideboard_nonbasic_lands(
    pool_cards: Mapping[str, int],
    current_nb_lands: Mapping[str, int],
    active_colors: frozenset[int],
    *,
    splash_color: int | None = None,
    max_colorless_utility: int = 2,
) -> list[str]:
    """Return eligible pool nonbasic lands not yet maxed in `current_nb_lands`."""
    info, _ = catalog_deck_info()
    tiers = classify_pool_nonbasic_lands(
        pool_cards, active_colors, splash_color=splash_color
    )
    cur_colorless = sum(
        int(cnt)
        for name, cnt in current_nb_lands.items()
        if sum(1 for x in info[name].unconditional_colors if x) == 0
    )
    # Pool counts per eligible nonbasic land across all three tiers.
    eligible_counts: Counter[str] = Counter()
    for tier_name in ("fixing", "mono", "utility"):
        for name in tiers[tier_name]:
            eligible_counts[name] += 1

    utility_set = set(tiers["utility"])
    out: list[str] = []
    for name in sorted(eligible_counts):
        rem = eligible_counts[name] - int(current_nb_lands.get(name, 0))
        if rem <= 0:
            continue
        if name in utility_set and cur_colorless >= max_colorless_utility:
            continue
        out.extend([name] * rem)
    return out


# ---------------------------------------------------------------------------
# Candidate assembly & flexible curve sampling (Fix 3)


def _assemble_candidate(
    pool: Pool,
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
    verify_limited_deck(pool.cards, main, require_exact_40=True)
    return CandidateDeck(
        pool_id=pool.id,
        main=tuple(sorted((k, int(v)) for k, v in main.items() if int(v) > 0)),
        core_colors=core_colors,
        splash_color=splash_color,
        total_lands=eff_lands,
        tag=tag,
        is_rank1_core=is_rank1_core,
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
        # For low-curve profiles (`aggro16`, `low17`), refill shortfall from low/mid
        # before pulling extra 5+ drops so fast builds never get bloated by high-MV leftovers.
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
# Stage A: Structural floor (identical to `354ce3`, zero search games)


def build_stage_a_deck(pool: Pool, *, seed: int) -> CandidateDeck:
    """Build Stage A (`random-2color-core`): deepest 2-color core + 17 lands."""
    rng = np.random.default_rng(seed)
    ranked = rank_two_color_cores(pool.cards)
    top_pair, _, _ = ranked[0]
    allowed = frozenset(top_pair)
    spells = _sample_spells_with_profile(
        pool.cards,
        allowed,
        TARGET_DECK_SIZE - DEFAULT_LANDS,
        profile="random17",
        rng=rng,
    )
    nb_lands = _select_v1_fixing_lands(pool.cards, allowed, max_nonbasic_lands=4)
    label = f"stageA-{WUBRG_LETTERS[top_pair[0]]}{WUBRG_LETTERS[top_pair[1]]}"
    return _assemble_candidate(
        pool,
        spells,
        nb_lands,
        core_colors=top_pair,
        splash_color=None,
        total_lands=DEFAULT_LANDS,
        tag=label,
        is_rank1_core=True,
    )


def build_stage_a_decks(
    pools: Sequence[Pool], *, seed_base: int = 354_000
) -> list[CandidateDeck]:
    return [
        build_stage_a_deck(pool, seed=seed_base + i) for i, pool in enumerate(pools)
    ]


# ---------------------------------------------------------------------------
# Candidate generation: v2 (diverse curve/land-count + utility lands + core diversity)


def _splash_fixing_count(
    pool_cards: Mapping[str, int],
    base: frozenset[int],
    splash: int,
    *,
    strict_unconditional: bool = True,
) -> int:
    """Count pool fixing lands/creatures/artifacts that produce `splash` (plus base or any)."""
    info, _ = catalog_deck_info()
    total = 0
    for name, count in pool_cards.items():
        card = info[name]
        colors = (
            card.unconditional_colors if strict_unconditional else card.produced_colors
        )
        if not colors[splash]:
            continue
        if card.is_land and not card.is_basic:
            if any(colors[c] for c in base) or card.is_fixing:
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
    profile: CurveProfile = "balanced17",
    use_v2_lands: bool = True,
) -> CandidateDeck | None:
    """Build a coherent 2-color + splash candidate when fixing and splashable spells exist."""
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
    n_splash = min(len(splash_pool), int(rng.integers(1, 3)))
    picked_splash = [splash_pool[i] for i in perm[:n_splash]]

    splash_counts = Counter(picked_splash)
    remaining_pool = {
        name: count - splash_counts.get(name, 0)
        for name, count in pool.cards.items()
        if count > splash_counts.get(name, 0)
    }
    target_lands, _ = _CURVE_PROFILES[profile]
    target_base = (TARGET_DECK_SIZE - target_lands) - len(picked_splash)
    base_spells = _sample_spells_with_profile(
        remaining_pool, base_set, target_base, profile=profile, rng=rng
    )
    if use_v2_lands:
        nb_lands = _select_v2_nonbasic_lands(
            pool.cards,
            all_colors,
            splash_color=splash_color,
            max_nonbasic_lands=4,
            max_colorless_utility=0,
        )
    else:
        nb_lands = _select_v1_fixing_lands(
            pool.cards, all_colors, splash_color=splash_color, max_nonbasic_lands=4
        )
    return _assemble_candidate(
        pool,
        [*base_spells, *picked_splash],
        nb_lands,
        core_colors=base_pair,
        splash_color=splash_color,
        total_lands=target_lands,
        tag=tag,
        is_rank1_core=False,
    )


def generate_v2_candidates(
    pool: Pool,
    *,
    max_candidates: int = 10,
    min_viable_depth: int = 18,
    min_splash_fixing: int = 2,
    seed: int = 0,
) -> list[CandidateDeck]:
    """Generate diverse v2 candidates across curve/land profiles, utility lands, and cores.

    Interleaves rank-1 deepest-core candidates across indices so circulant Round-1
    pairings test rank-1 builds against rival cores rather than only against themselves.
    """
    rng = np.random.default_rng(seed)
    ranked = rank_two_color_cores(pool.cards)
    rank1_pair = ranked[0][0]
    viable = [item for item in ranked if item[1] >= min_viable_depth]
    if len(viable) < 3:
        viable = ranked[:3]
    viable = viable[:4]

    rank1_cands: list[CandidateDeck] = []
    other_cands: list[CandidateDeck] = []
    seen: set[tuple[tuple[str, int], ...]] = set()

    def _add(cand: CandidateDeck | None, *, bucket: list[CandidateDeck]) -> None:
        if cand is None:
            return
        if len(rank1_cands) + len(other_cands) >= max_candidates:
            return
        if cand.signature not in seen:
            seen.add(cand.signature)
            bucket.append(cand)

    # 1. Rank-1 deepest 2-color core: 4 distinct curve/land-count seeds (16 / 17 / 17 / 18)
    #    with utility/mono/fixing lands exposed.
    r1_allowed = frozenset(rank1_pair)
    r1_profiles: tuple[tuple[CurveProfile, int, int], ...] = (
        ("aggro16", 4, 0),
        ("low17", 4, 1),
        ("balanced17", 5, 1),
        ("value18", 5, 2),
    )
    for prof_idx, (profile, max_nb, max_util) in enumerate(r1_profiles):
        target_lands, _ = _CURVE_PROFILES[profile]
        nb_lands = _select_v2_nonbasic_lands(
            pool.cards,
            r1_allowed,
            max_nonbasic_lands=max_nb,
            max_colorless_utility=max_util,
        )
        spells = _sample_spells_with_profile(
            pool.cards,
            r1_allowed,
            TARGET_DECK_SIZE - target_lands,
            profile=profile,
            rng=rng,
        )
        tag = f"r1-{WUBRG_LETTERS[rank1_pair[0]]}{WUBRG_LETTERS[rank1_pair[1]]}-{profile}-{prof_idx}"
        _add(
            _assemble_candidate(
                pool,
                spells,
                nb_lands,
                core_colors=rank1_pair,
                splash_color=None,
                total_lands=target_lands,
                tag=tag,
                is_rank1_core=True,
            ),
            bucket=rank1_cands,
        )

    # 2. Rival viable 2-color cores (rank-2 gets aggro16 + balanced17; rank-3 gets low17 + balanced17).
    rival_schedules: tuple[tuple[CurveProfile, ...], ...] = (
        ("aggro16", "balanced17"),
        ("low17", "balanced17"),
        ("balanced17",),
    )
    for rival_idx, ((c1, c2), _, _) in enumerate(viable[1:]):
        if rival_idx >= len(rival_schedules):
            break
        allowed = frozenset((c1, c2))
        for profile in rival_schedules[rival_idx]:
            target_lands, _ = _CURVE_PROFILES[profile]
            max_util = 0 if profile == "aggro16" else 1
            nb_lands = _select_v2_nonbasic_lands(
                pool.cards,
                allowed,
                max_nonbasic_lands=4,
                max_colorless_utility=max_util,
            )
            spells = _sample_spells_with_profile(
                pool.cards,
                allowed,
                TARGET_DECK_SIZE - target_lands,
                profile=profile,
                rng=rng,
            )
            tag = f"r{rival_idx + 2}-{WUBRG_LETTERS[c1]}{WUBRG_LETTERS[c2]}-{profile}"
            _add(
                _assemble_candidate(
                    pool,
                    spells,
                    nb_lands,
                    core_colors=(c1, c2),
                    splash_color=None,
                    total_lands=target_lands,
                    tag=tag,
                    is_rank1_core=False,
                ),
                bucket=other_cands,
            )

    # 3. 2-color + splash builds ONLY when >= `min_splash_fixing` unconditional fixers exist.
    splash_options: list[tuple[int, tuple[int, int], int]] = []
    for base_pair, _, _ in viable[:2]:
        base_set = frozenset(base_pair)
        for splash_c in range(5):
            if splash_c in base_set:
                continue
            fixing = _splash_fixing_count(
                pool.cards, base_set, splash_c, strict_unconditional=True
            )
            if fixing >= min_splash_fixing:
                splash_options.append((fixing, base_pair, splash_c))
    splash_options.sort(key=lambda item: (-item[0], item[1], item[2]))
    for _, base_pair, splash_c in splash_options[:2]:
        tag = (
            f"splash-{WUBRG_LETTERS[base_pair[0]]}{WUBRG_LETTERS[base_pair[1]]}"
            f"+{WUBRG_LETTERS[splash_c]}"
        )
        _add(
            _build_splash_candidate(
                pool,
                base_pair,
                splash_c,
                rng=rng,
                tag=tag,
                profile="balanced17",
                use_v2_lands=True,
            ),
            bucket=other_cands,
        )

    # 4. Top up remaining slots to `max_candidates` with diverse rank-1 & rank-2 builds.
    topup_profiles: tuple[CurveProfile, ...] = (
        "low17",
        "aggro16",
        "balanced17",
        "random17",
    )
    attempts = 0
    while len(rank1_cands) + len(other_cands) < max_candidates and attempts < 24:
        use_r1 = attempts % 2 == 0 or len(viable) < 2
        pair = rank1_pair if use_r1 else viable[1][0]
        profile = topup_profiles[attempts % len(topup_profiles)]
        target_lands, _ = _CURVE_PROFILES[profile]
        allowed = frozenset(pair)
        nb_lands = _select_v2_nonbasic_lands(
            pool.cards,
            allowed,
            max_nonbasic_lands=4,
            max_colorless_utility=1 if target_lands >= 17 else 0,
        )
        spells = _sample_spells_with_profile(
            pool.cards,
            allowed,
            TARGET_DECK_SIZE - target_lands,
            profile=profile,
            rng=rng,
        )
        _add(
            _assemble_candidate(
                pool,
                spells,
                nb_lands,
                core_colors=pair,
                splash_color=None,
                total_lands=target_lands,
                tag=f"topup-{WUBRG_LETTERS[pair[0]]}{WUBRG_LETTERS[pair[1]]}-{profile}-{attempts}",
                is_rank1_core=use_r1,
            ),
            bucket=rank1_cands if use_r1 else other_cands,
        )
        attempts += 1

    # Interleave rank-1 and non-rank-1 candidates so circulant pairings mix cores.
    interleaved: list[CandidateDeck] = []
    i_r1 = 0
    i_ot = 0
    while i_r1 < len(rank1_cands) or i_ot < len(other_cands):
        if i_r1 < len(rank1_cands):
            interleaved.append(rank1_cands[i_r1])
            i_r1 += 1
        if i_ot < len(other_cands):
            interleaved.append(other_cands[i_ot])
            i_ot += 1
    return interleaved


def generate_v1_candidates(
    pool: Pool,
    *,
    max_candidates: int = 12,
    min_viable_depth: int = 18,
    seed: int = 0,
) -> list[CandidateDeck]:
    """Reproduce v1 (`354ce3`) candidate seeding for self-contained baseline fallback."""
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
        nb_lands = _select_v1_fixing_lands(pool.cards, allowed, max_nonbasic_lands=4)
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
                    pool,
                    spells,
                    nb_lands,
                    core_colors=(c1, c2),
                    splash_color=None,
                    total_lands=DEFAULT_LANDS,
                    tag=f"v1-core-{WUBRG_LETTERS[c1]}{WUBRG_LETTERS[c2]}-{sample_idx}",
                    is_rank1_core=((c1, c2) == rank1_pair),
                )
            )

    splash_options: list[tuple[int, tuple[int, int], int]] = []
    for base_pair, _, _ in viable[:3]:
        base_set = frozenset(base_pair)
        for splash_c in range(5):
            if splash_c in base_set:
                continue
            fixing = _splash_fixing_count(
                pool.cards, base_set, splash_c, strict_unconditional=False
            )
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
                tag=f"v1-splash-{WUBRG_LETTERS[base_pair[0]]}{WUBRG_LETTERS[base_pair[1]]}+{WUBRG_LETTERS[splash_c]}",
                profile="v1_curve",
                use_v2_lands=False,
            )
        )

    attempts = 0
    while len(candidates) < max_candidates and attempts < 24:
        pair = viable[attempts % min(2, len(viable))][0]
        allowed = frozenset(pair)
        nb_lands = _select_v1_fixing_lands(pool.cards, allowed, max_nonbasic_lands=4)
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
                pool,
                spells,
                nb_lands,
                core_colors=pair,
                splash_color=None,
                total_lands=DEFAULT_LANDS,
                tag=f"v1-topup-{WUBRG_LETTERS[pair[0]]}{WUBRG_LETTERS[pair[1]]}-{attempts}",
                is_rank1_core=(pair == rank1_pair),
            )
        )
        attempts += 1

    return candidates


# ---------------------------------------------------------------------------
# Local-swap neighbor generation (Fix 2: nonbasic land swaps; Fix 3: +/-1 land & curve shave)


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


def generate_local_neighbors_v2(
    pool: Pool,
    parent: CandidateDeck,
    *,
    count: int,
    include_land_step: bool,
    include_nonbasic_swaps: bool,
    rng: np.random.Generator,
    tag_prefix: str,
) -> list[CandidateDeck]:
    """Generate distinct legal v2 neighbors: +/-1 land check, nonbasic add/drop, curve shave, 1-card swaps."""
    info, _ = catalog_deck_info()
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

    # 1. Explicit land-count +/-1 check (within 16..18), curve-coherent when shifting lands.
    if include_land_step:
        for delta in (-1, 1):
            target_lands = parent.total_lands + delta
            if target_lands not in LAND_COUNT_GRID:
                continue
            new_spells = list(main_spell_list)
            if delta < 0:
                # Cut 1 land -> add a low-MV (<=3) sideboard spell when available.
                low_sb = [s for s in sb_spells if info[s].mana_value <= 3]
                add_pool = low_sb if low_sb else sb_spells
                if not add_pool:
                    continue
                pick = add_pool[int(rng.integers(0, len(add_pool)))]
                new_spells.append(pick)
            else:
                # Add 1 land -> cut one maindeck spell (prefer cutting 4+ drop or random).
                if len(new_spells) <= 2:
                    continue
                drop_idx = int(rng.integers(0, len(new_spells)))
                new_spells.pop(drop_idx)
            _try_add(
                _assemble_candidate(
                    pool,
                    new_spells,
                    nb_lands,
                    core_colors=parent.core_colors,
                    splash_color=parent.splash_color,
                    total_lands=target_lands,
                    tag=f"{tag_prefix}-landstep-{target_lands}",
                    is_rank1_core=parent.is_rank1_core,
                )
            )

    # 2. Nonbasic utility / mono / cycling / fixing land swaps (add one OR drop one vs basic).
    if include_nonbasic_swaps:
        sb_nb = _eligible_sideboard_nonbasic_lands(
            pool.cards,
            nb_lands,
            allowed,
            splash_color=parent.splash_color,
            max_colorless_utility=2,
        )
        if sb_nb and sum(nb_lands.values()) < min(5, parent.total_lands - 10):
            add_nb = sb_nb[int(rng.integers(0, len(sb_nb)))]
            updated_nb = Counter(nb_lands)
            updated_nb[add_nb] += 1
            _try_add(
                _assemble_candidate(
                    pool,
                    main_spell_list,
                    updated_nb,
                    core_colors=parent.core_colors,
                    splash_color=parent.splash_color,
                    total_lands=parent.total_lands,
                    tag=f"{tag_prefix}-nb-add",
                    is_rank1_core=parent.is_rank1_core,
                )
            )
        cur_nb_list = _expand_copies(nb_lands)
        if cur_nb_list:
            drop_nb = cur_nb_list[int(rng.integers(0, len(cur_nb_list)))]
            updated_nb = Counter(nb_lands)
            updated_nb[drop_nb] -= 1
            if updated_nb[drop_nb] <= 0:
                del updated_nb[drop_nb]
            _try_add(
                _assemble_candidate(
                    pool,
                    main_spell_list,
                    updated_nb,
                    core_colors=parent.core_colors,
                    splash_color=parent.splash_color,
                    total_lands=parent.total_lands,
                    tag=f"{tag_prefix}-nb-drop",
                    is_rank1_core=parent.is_rank1_core,
                )
            )

    # 3. Curve-shaving 1-card swap (-1 clunky 5+ drop, +1 <=2 MV spell) when available.
    high_indices = [
        idx for idx, name in enumerate(main_spell_list) if info[name].mana_value >= 5
    ]
    low_sb = [name for name in sb_spells if info[name].mana_value <= 2]
    if len(high_indices) >= 3 and low_sb and len(neighbors) < count:
        drop_idx = high_indices[int(rng.integers(0, len(high_indices)))]
        add_spell = low_sb[int(rng.integers(0, len(low_sb)))]
        new_spells = [s for idx, s in enumerate(main_spell_list) if idx != drop_idx]
        new_spells.append(add_spell)
        _try_add(
            _assemble_candidate(
                pool,
                new_spells,
                nb_lands,
                core_colors=parent.core_colors,
                splash_color=parent.splash_color,
                total_lands=parent.total_lands,
                tag=f"{tag_prefix}-curve-shave",
                is_rank1_core=parent.is_rank1_core,
            )
        )

    # 4. Basic-land split tweak (+1 one active basic, -1 another active basic).
    active_basic_names = [name for name in WUBRG_BASICS if basics.get(name, 0) >= 2]
    if len(active_basic_names) >= 2 and len(neighbors) < count:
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

    # 5. Fill remaining slots with 1-card in-color sideboard spell swaps.
    attempts = 0
    max_attempts = max(24, count * 8)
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
                pool,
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
# Batched CRN search game runner (uses `play_policy_games` on MLX/CPU/CUDA)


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
    value_tail_window: int = 4,
) -> BatchScorer:
    """Create a batched CRN game scorer backed by a frozen `PolicyEvaluator` (MLX/CUDA/CPU)."""

    def _score_batch(
        requests: Sequence[SearchGameRequest],
        max_steps: int,
        use_value_tail: bool,
    ) -> SearchGameBatchResult:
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

            if not use_value_tail:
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
            else:
                seat0_traces: list[list[float]] = [[] for _ in chunk]

                def _visit(_vector: managym.VectorEnv, wave: DecisionWave) -> None:
                    if wave.values is None:
                        return
                    for row_idx, slot in enumerate(wave.slots.tolist()):
                        actor = int(wave.actors[row_idx])
                        v = float(wave.values[row_idx])
                        p0 = 0.5 * (v + 1.0) if actor == 0 else 0.5 * (1.0 - v)
                        seat0_traces[slot].append(float(np.clip(p0, 0.0, 1.0)))

                outcomes = play_policy_games(
                    evaluator.policy.observation_space,
                    games,
                    seeds,
                    evaluator.prepare,
                    evaluator.forward,
                    _visit,
                    max_steps=max_steps,
                    censor_game_errors=True,
                )
                for slot, outcome in enumerate(outcomes):
                    if outcome.failure is None:
                        completed += 1
                        if outcome.winner is None:
                            all_scores.append(0.5)
                        else:
                            all_scores.append(1.0 if outcome.winner == 0 else 0.0)
                    elif outcome.failure == "step_limit" and seat0_traces[slot]:
                        completed += 1
                        tail = seat0_traces[slot][-value_tail_window:]
                        all_scores.append(float(np.mean(tail)))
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
# Search configuration and result records


class DeckSearchV2Config(StrictModel):
    """Hyperparameters for Zero-Human Search Deckbuilder v2."""

    max_candidates: int = Field(default=10, ge=4)
    min_viable_depth: int = Field(default=18, ge=10)
    min_splash_fixing: int = Field(default=2, ge=1)
    # Fix 1: Stage B-v2 successive halving with 12g/cand Round 1 + rank-1 anchoring
    stage_b_r1_opponents: int = Field(default=3, ge=1)
    stage_b_r1_deals: int = Field(default=2, ge=1)
    stage_b_r1_keep: int = Field(default=5, ge=3)
    min_rank1_r1_survivors: int = Field(default=2, ge=1)
    stage_b_r2_deals: int = Field(default=1, ge=1)
    stage_b_r3_deals: int = Field(default=3, ge=1)
    core_switch_margin: float = Field(default=0.08, ge=0.0, le=0.5)
    # Fix 2 & 3: Stage C-v2 2-pass local swap search (1-card + utility lands + +/-1 land)
    stage_c_rounds: int = Field(default=2, ge=1)
    stage_c_elite0_neighbors: tuple[int, ...] = (6, 5)
    stage_c_elite1_neighbors: tuple[int, ...] = (3, 3)
    stage_c_final_deals: int = Field(default=3, ge=1)
    # Common engine caps
    full_game_max_steps: int = Field(default=10_000, ge=20)
    streams: int = Field(default=128, ge=2)
    seed: int = Field(default=360_001, ge=0)


@dataclass(frozen=True)
class StageSearchOutput:
    """Outputs and telemetry for one search stage over a set of pools."""

    stage: StageNameV2
    decks: tuple[CandidateDeck, ...]
    elites: tuple[tuple[CandidateDeck, ...], ...]
    wall_seconds: float
    full_games: int
    truncated_games: int
    failed_games: int
    candidate_scores: tuple[tuple[float, ...], ...] = ()
    extra: dict[str, Any] = field(default_factory=dict)

    @property
    def seconds_per_pool(self) -> float:
        return self.wall_seconds / max(1, len(self.decks))

    @property
    def games_per_pool(self) -> float:
        return (self.full_games + self.truncated_games) / max(1, len(self.decks))


def paired_round_robin_pairs(n: int, opponents_per_item: int) -> list[tuple[int, int]]:
    """Deterministic near-regular undirected pairings on `0..n-1` (exact k-regular when n*k even)."""
    if n <= 1:
        return []
    k = min(opponents_per_item, n - 1)
    if k == n - 1:
        return list(itertools.combinations(range(n), 2))

    pairs: set[tuple[int, int]] = set()
    # Even-degree circulant offsets: d = 1 .. k//2 give degree 2*(k//2) per vertex.
    for d in range(1, (k // 2) + 1):
        for i in range(n):
            j = (i + d) % n
            if i != j:
                a, b = (i, j) if i < j else (j, i)
                pairs.add((a, b))

    # Odd k: add antipodal chords when n is even for exact k-regularity.
    if k % 2 == 1 and n % 2 == 0:
        half = n // 2
        for i in range(half):
            pairs.add((i, i + half))

    # Top up any remaining under-covered vertices (occurs only when n and k are both odd).
    degree = Counter[int]()
    for a, b in pairs:
        degree[a] += 1
        degree[b] += 1
    for i in range(n):
        if degree[i] >= k:
            continue
        for step in range(1, n):
            j = (i + step) % n
            a, b = (i, j) if i < j else (j, i)
            if (a, b) not in pairs and degree[j] < k:
                pairs.add((a, b))
                degree[i] += 1
                degree[j] += 1
                if degree[i] >= k:
                    break
    # If one lone vertex still needs an edge (odd n, odd k), connect to lowest-degree neighbor.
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


def _run_crn_tournament_round(
    pools: Sequence[Pool],
    pool_candidates: Sequence[Sequence[CandidateDeck]],
    pair_lists: Sequence[Sequence[tuple[int, int]]],
    *,
    deals_per_pair: int,
    seed_base: int,
    scorer: BatchScorer,
    max_steps: int,
) -> tuple[list[list[float]], int, int]:
    """Play balanced CRN play/draw pairs across all pools in one vectorized batch."""
    requests: list[SearchGameRequest] = []
    meta: list[tuple[int, int, int, bool]] = []
    deck_cache: dict[tuple[int, tuple[tuple[str, int], ...]], managym.Deck] = {}

    def _get_deck(p_idx: int, cand: CandidateDeck) -> managym.Deck:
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
            di = _get_deck(p_idx, cands[i])
            dj = _get_deck(p_idx, cands[j])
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
        score_i = (1.0 - score_first) if swapped else score_first
        score_j = 1.0 - score_i
        totals[p_idx][i] += score_i
        counts[p_idx][i] += 1
        totals[p_idx][j] += score_j
        counts[p_idx][j] += 1

    means = [
        [
            totals[p_idx][c] / counts[p_idx][c] if counts[p_idx][c] > 0 else 0.5
            for c in range(len(cands))
        ]
        for p_idx, cands in enumerate(pool_candidates)
    ]
    return means, len(requests), result.failed


def _select_with_rank1_anchor(
    cands: Sequence[CandidateDeck],
    scores: Sequence[float],
    *,
    keep: int,
    min_rank1: int,
) -> list[int]:
    """Select top `keep` indices by score, guaranteeing at least `min_rank1` rank-1 core builds."""
    ranked_all = sorted(range(len(cands)), key=lambda i: (-scores[i], i))
    selected = list(ranked_all[:keep])
    if min_rank1 <= 0:
        return selected

    rank1_indices = [i for i in ranked_all if cands[i].is_rank1_core]
    target_r1 = min(min_rank1, len(rank1_indices), keep)
    have_r1 = sum(1 for i in selected if cands[i].is_rank1_core)
    if have_r1 >= target_r1:
        return selected

    missing_r1 = [i for i in rank1_indices if i not in selected][: target_r1 - have_r1]
    # Replace lowest-scoring non-rank-1 selections with anchored rank-1 candidates.
    for r1_idx in missing_r1:
        for pos in range(len(selected) - 1, -1, -1):
            if not cands[selected[pos]].is_rank1_core:
                selected[pos] = r1_idx
                break
    selected.sort(key=lambda i: (-scores[i], i))
    return selected


def _pick_winner_with_core_margin(
    cands: Sequence[CandidateDeck],
    scores: Sequence[float],
    *,
    core_switch_margin: float,
) -> tuple[CandidateDeck, tuple[CandidateDeck, ...], bool]:
    """Choose finalist winner, requiring `core_switch_margin` to switch off rank-1 core."""
    order = sorted(range(len(cands)), key=lambda i: (-scores[i], i))
    best_overall_idx = order[0]
    rank1_order = [i for i in order if cands[i].is_rank1_core]

    if not rank1_order:
        winner = cands[best_overall_idx]
        elites = tuple(cands[i] for i in order[:2])
        return winner, elites, (not winner.is_rank1_core)

    best_r1_idx = rank1_order[0]
    if best_overall_idx == best_r1_idx:
        winner = cands[best_r1_idx]
        elites = tuple(cands[i] for i in order[:2])
        return winner, elites, False

    margin = scores[best_overall_idx] - scores[best_r1_idx]
    if margin >= core_switch_margin - 1e-9:
        # Rival core beat deepest core by at least `core_switch_margin`: allow switch,
        # and keep the best rank-1 candidate as elite #2 for Stage C rematch.
        winner = cands[best_overall_idx]
        elites = (cands[best_overall_idx], cands[best_r1_idx])
        return winner, elites, True

    # Rival core within noise margin: anchor to deepest 2-color core; keep best rival as elite #2.
    winner = cands[best_r1_idx]
    elites = (cands[best_r1_idx], cands[best_overall_idx])
    return winner, elites, False


# ---------------------------------------------------------------------------
# Stage B-v2: Anchored 12g/cand Round-1 core & curve search


def run_stage_b_v2_search(
    pools: Sequence[Pool],
    scorer: BatchScorer,
    config: DeckSearchV2Config,
    *,
    initial_candidates: Sequence[Sequence[CandidateDeck]] | None = None,
) -> StageSearchOutput:
    """Run Stage B-v2 (`core-search-v2`): 12g/cand R1 + rank-1 anchor + clear-margin switching."""
    started = perf_counter()
    if initial_candidates is None:
        pool_cands = [
            generate_v2_candidates(
                pool,
                max_candidates=config.max_candidates,
                min_viable_depth=config.min_viable_depth,
                min_splash_fixing=config.min_splash_fixing,
                seed=config.seed + 100 + i,
            )
            for i, pool in enumerate(pools)
        ]
    else:
        pool_cands = [list(cands) for cands in initial_candidates]

    total_games = 0
    total_failed = 0

    # Round 1: `stage_b_r1_opponents` x `stage_b_r1_deals` x 2 legs = 12 games/candidate.
    r1_pairs = [
        paired_round_robin_pairs(len(cands), config.stage_b_r1_opponents)
        for cands in pool_cands
    ]
    r1_scores, g1, f1 = _run_crn_tournament_round(
        pools,
        pool_cands,
        r1_pairs,
        deals_per_pair=config.stage_b_r1_deals,
        seed_base=config.seed + 10_000,
        scorer=scorer,
        max_steps=config.full_game_max_steps,
    )
    total_games += g1
    total_failed += f1

    r2_cands: list[list[CandidateDeck]] = []
    r1_anchored_saves = 0
    for cands, scores in zip(pool_cands, r1_scores, strict=True):
        keep = min(config.stage_b_r1_keep, len(cands))
        raw_top = sorted(range(len(cands)), key=lambda i: (-scores[i], i))[:keep]
        chosen_idx = _select_with_rank1_anchor(
            cands, scores, keep=keep, min_rank1=config.min_rank1_r1_survivors
        )
        if set(chosen_idx) != set(raw_top):
            r1_anchored_saves += 1
        r2_cands.append([cands[i] for i in chosen_idx])

    # Round 2: full round-robin among Round-1 survivors -> top 3 (with >=1 rank-1 anchored).
    r2_pairs = [
        list(itertools.combinations(range(len(cands)), 2)) for cands in r2_cands
    ]
    r2_scores, g2, f2 = _run_crn_tournament_round(
        pools,
        r2_cands,
        r2_pairs,
        deals_per_pair=config.stage_b_r2_deals,
        seed_base=config.seed + 20_000,
        scorer=scorer,
        max_steps=config.full_game_max_steps,
    )
    total_games += g2
    total_failed += f2

    r3_cands: list[list[CandidateDeck]] = []
    r2_anchored_saves = 0
    for cands, scores in zip(r2_cands, r2_scores, strict=True):
        keep = min(3, len(cands))
        raw_top = sorted(range(len(cands)), key=lambda i: (-scores[i], i))[:keep]
        chosen_idx = _select_with_rank1_anchor(cands, scores, keep=keep, min_rank1=1)
        if set(chosen_idx) != set(raw_top):
            r2_anchored_saves += 1
        r3_cands.append([cands[i] for i in chosen_idx])

    # Round 3: full round-robin among top 3 -> winner + top-2 elites with core_switch_margin.
    r3_pairs = [
        list(itertools.combinations(range(len(cands)), 2)) for cands in r3_cands
    ]
    r3_scores, g3, f3 = _run_crn_tournament_round(
        pools,
        r3_cands,
        r3_pairs,
        deals_per_pair=config.stage_b_r3_deals,
        seed_base=config.seed + 30_000,
        scorer=scorer,
        max_steps=config.full_game_max_steps,
    )
    total_games += g3
    total_failed += f3

    winners: list[CandidateDeck] = []
    elites: list[tuple[CandidateDeck, ...]] = []
    switched_count = 0
    for cands, scores in zip(r3_cands, r3_scores, strict=True):
        winner, pool_elites, switched = _pick_winner_with_core_margin(
            cands, scores, core_switch_margin=config.core_switch_margin
        )
        if switched:
            switched_count += 1
        winners.append(winner)
        elites.append(pool_elites)

    return StageSearchOutput(
        stage="core-search-v2",
        decks=tuple(winners),
        elites=tuple(elites),
        wall_seconds=perf_counter() - started,
        full_games=total_games,
        truncated_games=0,
        failed_games=total_failed,
        candidate_scores=tuple(tuple(row) for row in r1_scores),
        extra={
            "initial_candidate_counts": [len(c) for c in pool_cands],
            "r1_anchored_saves": r1_anchored_saves,
            "r2_anchored_saves": r2_anchored_saves,
            "core_switch_count": switched_count,
            "core_switch_rate": round(switched_count / max(1, len(pools)), 4),
            "splash_count": sum(1 for d in winners if d.splash_color is not None),
            "land_count_histogram": dict(
                sorted(Counter(d.total_lands for d in winners).items())
            ),
        },
    )


# ---------------------------------------------------------------------------
# Stage C-v2: 2-pass local swap search (1-card + nonbasic lands + +/-1 land)


def _score_neighbors_against_elites(
    pools: Sequence[Pool],
    elites_per_pool: Sequence[tuple[CandidateDeck, ...]],
    neighbors_e0: Sequence[Sequence[CandidateDeck]],
    neighbors_e1: Sequence[Sequence[CandidateDeck]],
    *,
    seed_base: int,
    scorer: BatchScorer,
    max_steps: int,
) -> tuple[list[list[float]], list[list[float]], list[float], list[float], int, int]:
    """Score each elite's neighbors with CRN against both elites (preventing mirror overfit)."""
    requests: list[SearchGameRequest] = []
    meta: list[tuple[str, int, int, int, bool]] = []
    deck_cache: dict[tuple[int, tuple[tuple[str, int], ...]], managym.Deck] = {}

    def _get(p_idx: int, cand: CandidateDeck) -> managym.Deck:
        key = (p_idx, cand.signature)
        d = deck_cache.get(key)
        if d is None:
            d = cand.to_deck(pools[p_idx].cards, verify=False)
            deck_cache[key] = d
        return d

    for p_idx, elites in enumerate(elites_per_pool):
        e0 = elites[0]
        e1 = elites[1] if len(elites) > 1 else elites[0]
        d0 = _get(p_idx, e0)
        d1 = _get(p_idx, e1)
        deal_a = seed_base + p_idx * 1_000 + 1
        deal_b = seed_base + p_idx * 1_000 + 2
        pol_base = seed_base + p_idx * 10_000

        requests.append(SearchGameRequest(d0, d1, deal_b, pol_base))
        meta.append(("anchor", p_idx, 0, 1, False))
        requests.append(SearchGameRequest(d1, d0, deal_b, pol_base + 1))
        meta.append(("anchor", p_idx, 0, 1, True))

        for n_idx, cand in enumerate(neighbors_e0[p_idx]):
            dn = _get(p_idx, cand)
            requests.append(
                SearchGameRequest(dn, d0, deal_a, pol_base + 10 + n_idx * 4)
            )
            meta.append(("n0", p_idx, n_idx, 0, False))
            requests.append(
                SearchGameRequest(d0, dn, deal_a, pol_base + 11 + n_idx * 4)
            )
            meta.append(("n0", p_idx, n_idx, 0, True))
            requests.append(
                SearchGameRequest(dn, d1, deal_b, pol_base + 12 + n_idx * 4)
            )
            meta.append(("n0", p_idx, n_idx, 1, False))
            requests.append(
                SearchGameRequest(d1, dn, deal_b, pol_base + 13 + n_idx * 4)
            )
            meta.append(("n0", p_idx, n_idx, 1, True))

        for n_idx, cand in enumerate(neighbors_e1[p_idx]):
            dn = _get(p_idx, cand)
            requests.append(
                SearchGameRequest(dn, d1, deal_a, pol_base + 200 + n_idx * 4)
            )
            meta.append(("n1", p_idx, n_idx, 1, False))
            requests.append(
                SearchGameRequest(d1, dn, deal_a, pol_base + 201 + n_idx * 4)
            )
            meta.append(("n1", p_idx, n_idx, 1, True))
            requests.append(
                SearchGameRequest(dn, d0, deal_b, pol_base + 202 + n_idx * 4)
            )
            meta.append(("n1", p_idx, n_idx, 0, False))
            requests.append(
                SearchGameRequest(d0, dn, deal_b, pol_base + 203 + n_idx * 4)
            )
            meta.append(("n1", p_idx, n_idx, 0, True))

    result = scorer(requests, max_steps, False)

    anchor_e0 = [[0.0, 0] for _ in pools]
    n0_totals = [[0.0] * len(ns) for ns in neighbors_e0]
    n0_counts = [[0] * len(ns) for ns in neighbors_e0]
    n1_totals = [[0.0] * len(ns) for ns in neighbors_e1]
    n1_counts = [[0] * len(ns) for ns in neighbors_e1]

    for (kind, p_idx, n_idx, _, swapped), score_first in zip(
        meta, result.scores_a, strict=True
    ):
        s = (1.0 - score_first) if swapped else score_first
        if kind == "anchor":
            anchor_e0[p_idx][0] += s
            anchor_e0[p_idx][1] += 1
        elif kind == "n0":
            n0_totals[p_idx][n_idx] += s
            n0_counts[p_idx][n_idx] += 1
        else:
            n1_totals[p_idx][n_idx] += s
            n1_counts[p_idx][n_idx] += 1

    e0_base = [
        0.5 * (0.5 + (anchor_e0[p][0] / max(1, anchor_e0[p][1])))
        for p in range(len(pools))
    ]
    e1_base = [
        0.5 * (0.5 + (1.0 - anchor_e0[p][0] / max(1, anchor_e0[p][1])))
        for p in range(len(pools))
    ]
    n0_scores = [
        [
            n0_totals[p][i] / n0_counts[p][i] if n0_counts[p][i] > 0 else 0.5
            for i in range(len(neighbors_e0[p]))
        ]
        for p in range(len(pools))
    ]
    n1_scores = [
        [
            n1_totals[p][i] / n1_counts[p][i] if n1_counts[p][i] > 0 else 0.5
            for i in range(len(neighbors_e1[p]))
        ]
        for p in range(len(pools))
    ]
    return n0_scores, n1_scores, e0_base, e1_base, len(requests), result.failed


def run_stage_c_v2_search(
    pools: Sequence[Pool],
    stage_b_output: StageSearchOutput,
    scorer: BatchScorer,
    config: DeckSearchV2Config,
) -> StageSearchOutput:
    """Run Stage C-v2 (`swap-search-v2`): 2-pass local swaps + utility land swaps + +/-1 land."""
    started = perf_counter()
    elites: list[tuple[CandidateDeck, ...]] = list(stage_b_output.elites)
    total_games = 0
    total_failed = 0
    swaps_accepted = 0
    nonbasic_swaps_accepted = 0
    land_step_swaps_accepted = 0
    curve_shave_swaps_accepted = 0

    for round_idx in range(config.stage_c_rounds):
        k0 = config.stage_c_elite0_neighbors[
            min(round_idx, len(config.stage_c_elite0_neighbors) - 1)
        ]
        k1 = config.stage_c_elite1_neighbors[
            min(round_idx, len(config.stage_c_elite1_neighbors) - 1)
        ]
        neighbors_e0: list[list[CandidateDeck]] = []
        neighbors_e1: list[list[CandidateDeck]] = []
        for p_idx, (pool, pool_elites) in enumerate(zip(pools, elites, strict=True)):
            rng0 = np.random.default_rng(
                config.seed + 100_000 + round_idx * 1_000 + p_idx * 2
            )
            rng1 = np.random.default_rng(
                config.seed + 100_000 + round_idx * 1_000 + p_idx * 2 + 1
            )
            e0 = pool_elites[0]
            e1 = pool_elites[1] if len(pool_elites) > 1 else pool_elites[0]
            neighbors_e0.append(
                generate_local_neighbors_v2(
                    pool,
                    e0,
                    count=k0,
                    include_land_step=True,
                    include_nonbasic_swaps=True,
                    rng=rng0,
                    tag_prefix=f"v2-r{round_idx + 1}-e0",
                )
            )
            neighbors_e1.append(
                generate_local_neighbors_v2(
                    pool,
                    e1,
                    count=k1,
                    include_land_step=(round_idx == 0),
                    include_nonbasic_swaps=True,
                    rng=rng1,
                    tag_prefix=f"v2-r{round_idx + 1}-e1",
                )
            )

        n0_scores, n1_scores, e0_base, e1_base, g_r, f_r = (
            _score_neighbors_against_elites(
                pools,
                elites,
                neighbors_e0,
                neighbors_e1,
                seed_base=config.seed + 200_000 + round_idx * 50_000,
                scorer=scorer,
                max_steps=config.full_game_max_steps,
            )
        )
        total_games += g_r
        total_failed += f_r

        next_elites: list[tuple[CandidateDeck, ...]] = []
        for p_idx, pool_elites in enumerate(elites):
            e0 = pool_elites[0]
            e1 = pool_elites[1] if len(pool_elites) > 1 else pool_elites[0]
            if n0_scores[p_idx]:
                best_i = int(np.argmax(n0_scores[p_idx]))
                if n0_scores[p_idx][best_i] > e0_base[p_idx] + 1e-6:
                    cand = neighbors_e0[p_idx][best_i]
                    e0 = cand
                    swaps_accepted += 1
                    if "-nb-" in cand.tag:
                        nonbasic_swaps_accepted += 1
                    elif "-landstep-" in cand.tag:
                        land_step_swaps_accepted += 1
                    elif "-curve-shave" in cand.tag:
                        curve_shave_swaps_accepted += 1
            if n1_scores[p_idx]:
                best_j = int(np.argmax(n1_scores[p_idx]))
                if n1_scores[p_idx][best_j] > e1_base[p_idx] + 1e-6:
                    cand = neighbors_e1[p_idx][best_j]
                    e1 = cand
                    swaps_accepted += 1
                    if "-nb-" in cand.tag:
                        nonbasic_swaps_accepted += 1
                    elif "-landstep-" in cand.tag:
                        land_step_swaps_accepted += 1
                    elif "-curve-shave" in cand.tag:
                        curve_shave_swaps_accepted += 1
            next_elites.append((e0, e1) if e1.signature != e0.signature else (e0,))
        elites = next_elites

    # Finalist playoff: deduplicated `{e0, e1, stage_b_winner}` per pool, preserving core margin.
    finalists: list[list[CandidateDeck]] = []
    for p_idx, pool_elites in enumerate(elites):
        uniq: list[CandidateDeck] = []
        seen_sig: set[tuple[tuple[str, int], ...]] = set()
        for cand in (*pool_elites, stage_b_output.decks[p_idx]):
            if cand.signature not in seen_sig:
                seen_sig.add(cand.signature)
                uniq.append(cand)
        finalists.append(uniq)

    final_pairs = [
        list(itertools.combinations(range(len(cands)), 2)) for cands in finalists
    ]
    final_scores, g_fin, f_fin = _run_crn_tournament_round(
        pools,
        finalists,
        final_pairs,
        deals_per_pair=config.stage_c_final_deals,
        seed_base=config.seed + 400_000,
        scorer=scorer,
        max_steps=config.full_game_max_steps,
    )
    total_games += g_fin
    total_failed += f_fin

    winners: list[CandidateDeck] = []
    final_elites: list[tuple[CandidateDeck, ...]] = []
    changed_from_b = 0
    switched_count = 0
    for p_idx, (cands, scores) in enumerate(zip(finalists, final_scores, strict=True)):
        winner, pool_elites, switched = _pick_winner_with_core_margin(
            cands, scores, core_switch_margin=config.core_switch_margin
        )
        if winner.signature != stage_b_output.decks[p_idx].signature:
            changed_from_b += 1
        if switched:
            switched_count += 1
        winners.append(winner)
        final_elites.append(pool_elites)

    return StageSearchOutput(
        stage="swap-search-v2",
        decks=tuple(winners),
        elites=tuple(final_elites),
        wall_seconds=perf_counter() - started,
        full_games=total_games,
        truncated_games=0,
        failed_games=total_failed,
        extra={
            "swaps_accepted": swaps_accepted,
            "nonbasic_swaps_accepted": nonbasic_swaps_accepted,
            "land_step_swaps_accepted": land_step_swaps_accepted,
            "curve_shave_swaps_accepted": curve_shave_swaps_accepted,
            "changed_from_stage_b": changed_from_b,
            "core_switch_count": switched_count,
            "core_switch_rate": round(switched_count / max(1, len(pools)), 4),
            "splash_count": sum(1 for d in winners if d.splash_color is not None),
            "land_count_histogram": dict(
                sorted(Counter(d.total_lands for d in winners).items())
            ),
        },
    )


# ---------------------------------------------------------------------------
# Self-contained v1 baseline fallback (used in smoke or when v1 reference file is absent)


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
    c_rounds: int = 3,
    c_e0: tuple[int, ...] = (5, 4, 4),
    c_e1: tuple[int, ...] = (3, 2, 2),
    c_final_deals: int = 2,
) -> StageSearchOutput:
    """Self-contained v1 (`354ce3`) Stage B + Stage C reproduction for fresh hosts and smoke."""
    started = perf_counter()
    pool_cands = [
        generate_v1_candidates(pool, max_candidates=max_candidates, seed=seed + 100 + i)
        for i, pool in enumerate(pools)
    ]
    total_games = 0
    total_failed = 0

    r1_pairs = [paired_round_robin_pairs(len(c), r1_opponents) for c in pool_cands]
    r1_scores, g1, f1 = _run_crn_tournament_round(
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
    r2_scores, g2, f2 = _run_crn_tournament_round(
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
    r3_scores, g3, f3 = _run_crn_tournament_round(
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

    for round_idx in range(c_rounds):
        k0 = c_e0[min(round_idx, len(c_e0) - 1)]
        k1 = c_e1[min(round_idx, len(c_e1) - 1)]
        n_e0: list[list[CandidateDeck]] = []
        n_e1: list[list[CandidateDeck]] = []
        for p_idx, (pool, pe) in enumerate(zip(pools, elites, strict=True)):
            rng0 = np.random.default_rng(seed + 100_000 + round_idx * 1_000 + p_idx * 2)
            rng1 = np.random.default_rng(
                seed + 100_000 + round_idx * 1_000 + p_idx * 2 + 1
            )
            e0 = pe[0]
            e1 = pe[1] if len(pe) > 1 else pe[0]
            n_e0.append(
                generate_local_neighbors_v2(
                    pool,
                    e0,
                    count=k0,
                    include_land_step=(round_idx in (0, c_rounds - 1)),
                    include_nonbasic_swaps=False,
                    rng=rng0,
                    tag_prefix=f"v1-r{round_idx + 1}-e0",
                )
            )
            n_e1.append(
                generate_local_neighbors_v2(
                    pool,
                    e1,
                    count=k1,
                    include_land_step=(round_idx == 0),
                    include_nonbasic_swaps=False,
                    rng=rng1,
                    tag_prefix=f"v1-r{round_idx + 1}-e1",
                )
            )
        n0_s, n1_s, e0_b, e1_b, g_r, f_r = _score_neighbors_against_elites(
            pools,
            elites,
            n_e0,
            n_e1,
            seed_base=seed + 200_000 + round_idx * 50_000,
            scorer=scorer,
            max_steps=full_game_max_steps,
        )
        total_games += g_r
        total_failed += f_r
        next_elites: list[tuple[CandidateDeck, ...]] = []
        for p_idx, pe in enumerate(elites):
            e0 = pe[0]
            e1 = pe[1] if len(pe) > 1 else pe[0]
            if n0_s[p_idx]:
                bi = int(np.argmax(n0_s[p_idx]))
                if n0_s[p_idx][bi] > e0_b[p_idx] + 1e-6:
                    e0 = n_e0[p_idx][bi]
            if n1_s[p_idx]:
                bj = int(np.argmax(n1_s[p_idx]))
                if n1_s[p_idx][bj] > e1_b[p_idx] + 1e-6:
                    e1 = n_e1[p_idx][bj]
            next_elites.append((e0, e1) if e1.signature != e0.signature else (e0,))
        elites = next_elites

    finalists: list[list[CandidateDeck]] = []
    for p_idx, pe in enumerate(elites):
        uniq: list[CandidateDeck] = []
        seen_sig: set[tuple[tuple[str, int], ...]] = set()
        for cand in (*pe, stage_b_winners[p_idx]):
            if cand.signature not in seen_sig:
                seen_sig.add(cand.signature)
                uniq.append(cand)
        finalists.append(uniq)
    f_pairs = [list(itertools.combinations(range(len(c)), 2)) for c in finalists]
    f_scores, g_fin, f_fin = _run_crn_tournament_round(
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

    winners: list[CandidateDeck] = []
    final_elites: list[tuple[CandidateDeck, ...]] = []
    for cands, scores in zip(finalists, f_scores, strict=True):
        order = sorted(range(len(cands)), key=lambda i: (-scores[i], i))
        winners.append(cands[order[0]])
        final_elites.append(tuple(cands[i] for i in order[:2]))

    switched = sum(1 for w in winners if not w.is_rank1_core)
    return StageSearchOutput(
        stage="stage-c-v1",
        decks=tuple(winners),
        elites=tuple(final_elites),
        wall_seconds=perf_counter() - started,
        full_games=total_games,
        truncated_games=0,
        failed_games=total_failed,
        extra={
            "source": "fresh-v1-reproduction",
            "core_switch_count": switched,
            "core_switch_rate": round(switched / max(1, len(pools)), 4),
            "splash_count": sum(1 for d in winners if d.splash_color is not None),
            "land_count_histogram": dict(
                sorted(Counter(d.total_lands for d in winners).items())
            ),
        },
    )


# ---------------------------------------------------------------------------
# Diagnostics (size, stop@40, curve, nonbasic land types, colors, pip alignment)


def compute_deck_diagnostics(decks: Sequence[managym.Deck]) -> dict[str, float]:
    """Compute structural deck diagnostics including curve and nonbasic land breakdown."""
    if not decks:
        return {}
    info, _ = catalog_deck_info()
    sizes: list[int] = []
    lands: list[int] = []
    basics: list[int] = []
    nb_lands: list[int] = []
    fixing_lands: list[int] = []
    mono_nb_lands: list[int] = []
    colorless_nb_lands: list[int] = []
    low_mv: list[int] = []
    mid_mv: list[int] = []
    high_mv: list[int] = []
    creatures: list[int] = []
    colors_all_pip: list[int] = []
    colors_required: list[int] = []
    pip_cosines: list[float] = []
    pip_l1_aligns: list[float] = []
    pip_covered_3src: list[float] = []
    stop_40 = 0

    for d in decks:
        total = sum(d.main.values())
        sizes.append(total)
        if total == TARGET_DECK_SIZE:
            stop_40 += 1
        land_n = basic_n = nb_land_n = fix_n = mono_n = col_n = 0
        low_n = mid_n = high_n = creat_n = 0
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
                    uncond_n = sum(1 for x in card.unconditional_colors if x)
                    if uncond_n >= 2:
                        fix_n += cnt
                    elif uncond_n == 1:
                        mono_n += cnt
                    else:
                        col_n += cnt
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
        fixing_lands.append(fix_n)
        mono_nb_lands.append(mono_n)
        colorless_nb_lands.append(col_n)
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
            pip_l1_aligns.append(float(1.0 - 0.5 * np.abs(p_norm - s_norm).sum()))
            pip_covered_3src.append(float(pips[sources >= 3.0].sum()) / pip_sum)
        else:
            pip_cosines.append(0.0)
            pip_l1_aligns.append(0.0)
            pip_covered_3src.append(0.0)

    return {
        "mean_deck_size": float(np.mean(sizes)),
        "stop_at_40_rate": float(stop_40 / len(decks)),
        "mean_land_count": float(np.mean(lands)),
        "mean_basic_count": float(np.mean(basics)),
        "mean_nonbasic_land_count": float(np.mean(nb_lands)),
        "mean_fixing_land_count": float(np.mean(fixing_lands)),
        "mean_mono_utility_land_count": float(np.mean(mono_nb_lands)),
        "mean_colorless_utility_land_count": float(np.mean(colorless_nb_lands)),
        "mean_low_mv_spells": float(np.mean(low_mv)),
        "mean_mid_mv_spells": float(np.mean(mid_mv)),
        "mean_high_mv_spells": float(np.mean(high_mv)),
        "mean_creatures": float(np.mean(creatures)),
        "mean_spell_colors": float(np.mean(colors_all_pip)),
        "mean_required_colors": float(np.mean(colors_required)),
        "mana_pip_cosine": float(np.mean(pip_cosines)),
        "mana_pip_l1_align": float(np.mean(pip_l1_aligns)),
        "pip_covered_3src_rate": float(np.mean(pip_covered_3src)),
    }
