"""Zero-human-data test-time deck search over `managym.format.Limited`.

Constructs and refines legal 40-card Limited decks purely from a pool's cards
and printed rules metadata, using batched CRN play under a frozen policy
evaluator (zero human decklists, zero card-power priors, zero Torch/MLX imports
at module load).

Progressive stages:
- Stage A (`random-2color-core`): deepest legal 2-color core (23 random castable
  nonland spells + 17 lands with on-color fixing and proportional basics).
- Stage B (`tournament-color-core`): coherent candidates across viable 2-color
  cores and 2-color+splash builds (where fixing exists), pruned by batched CRN
  successive-halving tournaments.
- Stage C (`core-plus-swap-search`): multi-round batched CRN local-swap +
  16/17/18 land-count + basic-split refinement from Stage B's top-2 cores.
- Stage D (`value-guided-core-search`): early-horizon critic `V(s)` pre-filter
  (truncated games) to prune cores and local swaps before compact full-game
  playoffs, measuring win rate vs. wall-clock seconds/pool.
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

StageName = Literal[
    "random-2color-core",
    "tournament-color-core",
    "core-plus-swap-search",
    "value-guided-core-search",
]
STAGE_NAMES: tuple[StageName, ...] = (
    "random-2color-core",
    "tournament-color-core",
    "core-plus-swap-search",
    "value-guided-core-search",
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
    is_fixing: bool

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
def catalog_deck_info() -> tuple[dict[str, CardDeckInfo], int]:
    """Cached printed-rules table keyed by eligible card name, plus catalog length."""
    definitions = json.loads(managym.card_definitions_json())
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
        produced = _extract_produced_colors(defn)
        is_fixing = sum(produced) >= 2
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
                produced[0],
                produced[1],
                produced[2],
                produced[3],
                produced[4],
            ),
            is_fixing=is_fixing,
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
    """Allocate `total_lands - sum(nonbasic_land_counts)` basics across WUBRG by pip demand."""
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
            # Count strictly required pips plus hybrid pips resolved within allowed_colors
            # so a {W/U} hybrid card in a {W, B} deck never asks for off-color Islands.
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
            if card.produced_colors[c]:
                nb_sources[c] += cnt

    basics = [0, 0, 0, 0, 0]
    remaining = num_basics

    # Guarantee splash color reaches >= 3 total sources when splashing (capped at 3 basics).
    if splash_color is not None and pips[splash_color] > 0.0:
        need_splash = max(0, min(3, int(round(3 - nb_sources[splash_color]))))
        if need_splash == 0 and nb_sources[splash_color] < 2:
            need_splash = 1
        take = min(remaining, need_splash)
        basics[splash_color] += take
        remaining -= take

    # Guarantee >= 1 basic for every active pip color that has < 2 nonbasic sources.
    active_colors = [c for c in range(5) if pips[c] > 0.0]
    for c in sorted(active_colors, key=lambda idx: -pips[idx]):
        if remaining <= 0:
            break
        if c == splash_color:
            continue
        if basics[c] == 0 and nb_sources[c] < 2.0:
            basics[c] += 1
            remaining -= 1

    # Split remaining basics proportionally to pip counts (excluding splash if already covered).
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
        extra = _largest_remainder(weights.tolist(), remaining)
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


def _select_on_color_fixing_lands(
    pool_cards: Mapping[str, int],
    active_colors: frozenset[int],
    *,
    splash_color: int | None = None,
    max_nonbasic_lands: int = 4,
) -> dict[str, int]:
    """Select pool nonbasic lands that fix the active colors (zero card-power signal)."""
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


def _assemble_candidate(
    pool: Pool,
    spell_list: Sequence[str],
    nonbasic_lands: Mapping[str, int],
    *,
    core_colors: tuple[int, ...],
    splash_color: int | None,
    total_lands: int,
    tag: str,
) -> CandidateDeck:
    spell_counts = Counter(spell_list)
    nb_land_counts = {k: int(v) for k, v in nonbasic_lands.items() if int(v) > 0}
    # Clamp land count if pool had fewer than 40 - total_lands nonlands.
    actual_spells = sum(spell_counts.values())
    eff_lands = TARGET_DECK_SIZE - actual_spells
    if sum(nb_land_counts.values()) > eff_lands:
        # Trim excess nonbasic lands deterministically.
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
    )


def _sample_spells_from_pool(
    pool_cards: Mapping[str, int],
    allowed: frozenset[int],
    target_spells: int,
    *,
    mode: Literal["random", "curve"],
    rng: np.random.Generator,
) -> list[str]:
    """Pick `target_spells` nonland spells castable in `allowed` (zero card-power signal)."""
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
            # Fill rare shortfall with minimum-off-color spells, random tie-break.
            jitter = rng.random(len(fallback))
            order = sorted(
                range(len(fallback)), key=lambda i: (fallback[i][0], float(jitter[i]))
            )
            picked.extend(fallback[i][1] for i in order[:need])
        return picked

    if mode == "random":
        indices = rng.choice(len(castable), size=target_spells, replace=False)
        return [castable[int(i)] for i in sorted(indices.tolist())]

    # Curve-balanced sample: stratify into low (<=2), mid (3-4), high (5+) MV buckets
    # targeting a standard Limited distribution (~8 low, ~10 mid, ~5 high) without card ranking.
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

    quotas = {
        "low": round(target_spells * 0.35),
        "mid": round(target_spells * 0.45),
        "high": target_spells
        - round(target_spells * 0.35)
        - round(target_spells * 0.45),
    }
    picked: list[str] = []
    leftovers: list[str] = []
    for key in ("low", "mid", "high"):
        take = min(quotas[key], len(buckets[key]))
        picked.extend(buckets[key][:take])
        leftovers.extend(buckets[key][take:])
    need = target_spells - len(picked)
    if need > 0 and leftovers:
        perm = rng.permutation(len(leftovers)).tolist()
        picked.extend(leftovers[i] for i in perm[:need])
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
# Stage A: Structural floor (deepest legal 2-color core, zero card-power signal)


def build_stage_a_deck(pool: Pool, *, seed: int) -> CandidateDeck:
    """Build Stage A (`random-2color-core`): deepest 2-color core + 17 lands."""
    rng = np.random.default_rng(seed)
    ranked = rank_two_color_cores(pool.cards)
    top_pair, _, _ = ranked[0]
    allowed = frozenset(top_pair)
    spells = _sample_spells_from_pool(
        pool.cards,
        allowed,
        TARGET_DECK_SIZE - DEFAULT_LANDS,
        mode="random",
        rng=rng,
    )
    nb_lands = _select_on_color_fixing_lands(pool.cards, allowed, max_nonbasic_lands=4)
    label = f"stageA-{WUBRG_LETTERS[top_pair[0]]}{WUBRG_LETTERS[top_pair[1]]}"
    return _assemble_candidate(
        pool,
        spells,
        nb_lands,
        core_colors=top_pair,
        splash_color=None,
        total_lands=DEFAULT_LANDS,
        tag=label,
    )


def build_stage_a_decks(
    pools: Sequence[Pool], *, seed_base: int = 354_000
) -> list[CandidateDeck]:
    return [
        build_stage_a_deck(pool, seed=seed_base + i) for i, pool in enumerate(pools)
    ]


# ---------------------------------------------------------------------------
# Stage B candidate generator: viable 2-color cores + 2-color+splash builds


def _splash_fixing_count(
    pool_cards: Mapping[str, int], base: frozenset[int], splash: int
) -> int:
    """Count pool fixing lands/creatures/artifacts that produce `splash` (plus base or any)."""
    info, _ = catalog_deck_info()
    total = 0
    for name, count in pool_cards.items():
        card = info[name]
        if not card.produced_colors[splash]:
            continue
        if card.is_land and not card.is_basic:
            if any(card.produced_colors[c] for c in base) or card.is_fixing:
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
    """Build a coherent 2-color + splash candidate when fixing and splashable spells exist."""
    info, _ = catalog_deck_info()
    base_set = frozenset(base_pair)
    all_colors = base_set | {splash_color}
    # Prefer single-pip splash spells (standard Limited splash discipline).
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

    # Fill remaining nonland spells from the base 2-color core without reusing splash picks.
    splash_counts = Counter(picked_splash)
    remaining_pool = {
        name: count - splash_counts.get(name, 0)
        for name, count in pool.cards.items()
        if count > splash_counts.get(name, 0)
    }
    target_base = (TARGET_DECK_SIZE - DEFAULT_LANDS) - len(picked_splash)
    base_spells = _sample_spells_from_pool(
        remaining_pool, base_set, target_base, mode="curve", rng=rng
    )
    nb_lands = _select_on_color_fixing_lands(
        pool.cards, all_colors, splash_color=splash_color, max_nonbasic_lands=4
    )
    return _assemble_candidate(
        pool,
        [*base_spells, *picked_splash],
        nb_lands,
        core_colors=base_pair,
        splash_color=splash_color,
        total_lands=DEFAULT_LANDS,
        tag=tag,
    )


def generate_color_core_candidates(
    pool: Pool,
    *,
    max_candidates: int = 12,
    min_viable_depth: int = 18,
    seed: int = 0,
) -> list[CandidateDeck]:
    """Generate diverse legal 40-card builds across viable 2-color cores and splashes."""
    rng = np.random.default_rng(seed)
    ranked = rank_two_color_cores(pool.cards)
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

    # 1. Diverse builds across viable 2-color cores.
    per_core_modes: list[tuple[Literal["curve", "random"], ...]] = [
        ("curve", "random", "random"),
        ("curve", "random"),
        ("curve",),
        ("curve",),
        ("curve",),
        ("curve",),
    ]
    for rank_idx, ((c1, c2), _, _) in enumerate(viable):
        allowed = frozenset((c1, c2))
        nb_lands = _select_on_color_fixing_lands(
            pool.cards, allowed, max_nonbasic_lands=4
        )
        for sample_idx, mode in enumerate(per_core_modes[rank_idx]):
            spells = _sample_spells_from_pool(
                pool.cards,
                allowed,
                TARGET_DECK_SIZE - DEFAULT_LANDS,
                mode=mode,
                rng=rng,
            )
            tag = f"core-{WUBRG_LETTERS[c1]}{WUBRG_LETTERS[c2]}-{mode}-{sample_idx}"
            _add(
                _assemble_candidate(
                    pool,
                    spells,
                    nb_lands,
                    core_colors=(c1, c2),
                    splash_color=None,
                    total_lands=DEFAULT_LANDS,
                    tag=tag,
                )
            )

    # 2. 2-color + splash builds where fixing exists in the pool.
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
        tag = (
            f"splash-{WUBRG_LETTERS[base_pair[0]]}{WUBRG_LETTERS[base_pair[1]]}"
            f"+{WUBRG_LETTERS[splash_c]}"
        )
        _add(_build_splash_candidate(pool, base_pair, splash_c, rng=rng, tag=tag))

    # 3. Top up to `max_candidates` with additional cuts of the top-2 cores if slots remain.
    attempts = 0
    while len(candidates) < max_candidates and attempts < 24:
        pair = viable[attempts % min(2, len(viable))][0]
        allowed = frozenset(pair)
        nb_lands = _select_on_color_fixing_lands(
            pool.cards, allowed, max_nonbasic_lands=4
        )
        mode: Literal["curve", "random"] = "random" if attempts % 2 == 0 else "curve"
        spells = _sample_spells_from_pool(
            pool.cards,
            allowed,
            TARGET_DECK_SIZE - DEFAULT_LANDS,
            mode=mode,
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
                tag=f"topup-{WUBRG_LETTERS[pair[0]]}{WUBRG_LETTERS[pair[1]]}-{attempts}",
            )
        )
        attempts += 1

    return candidates


# ---------------------------------------------------------------------------
# Stage C local-swap + 16/17/18 land-count + basic-split neighbor generator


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


def generate_local_neighbors(
    pool: Pool,
    parent: CandidateDeck,
    *,
    count: int,
    include_land_grid: bool,
    allow_two_card_swap: bool,
    rng: np.random.Generator,
    tag_prefix: str,
) -> list[CandidateDeck]:
    """Generate distinct legal local-swap / 16-17-18 land / basic-split neighbors."""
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

    # 1. Explicit 16 / 17 / 18 land-count variants around parent.
    if include_land_grid:
        for target_lands in LAND_COUNT_GRID:
            if target_lands == parent.total_lands:
                continue
            delta = target_lands - parent.total_lands
            new_spells = list(main_spell_list)
            if delta < 0:
                # Fewer lands -> add (-delta) in-color sideboard spells.
                need = -delta
                if len(sb_spells) < need:
                    continue
                picks = rng.choice(len(sb_spells), size=need, replace=False)
                new_spells.extend(sb_spells[int(i)] for i in picks.tolist())
            else:
                # More lands -> cut `delta` maindeck spells.
                if len(new_spells) <= delta + 1:
                    continue
                drops = set(
                    rng.choice(len(new_spells), size=delta, replace=False).tolist()
                )
                new_spells = [s for idx, s in enumerate(new_spells) if idx not in drops]
            _try_add(
                _assemble_candidate(
                    pool,
                    new_spells,
                    nb_lands,
                    core_colors=parent.core_colors,
                    splash_color=parent.splash_color,
                    total_lands=target_lands,
                    tag=f"{tag_prefix}-lands{target_lands}",
                )
            )

    # 2. Basic-land ratio shift (+1 one active basic, -1 another active basic).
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
                )
            )
        except ValueError:
            pass

    # 3. 1-card and optional 2-card in-color sideboard swaps.
    attempts = 0
    max_attempts = max(24, count * 8)
    while (
        len(neighbors) < count
        and attempts < max_attempts
        and sb_spells
        and main_spell_list
    ):
        k = (
            2
            if (
                allow_two_card_swap
                and attempts % 3 == 2
                and len(sb_spells) >= 2
                and len(main_spell_list) >= 2
            )
            else 1
        )
        drop_idx = set(rng.choice(len(main_spell_list), size=k, replace=False).tolist())
        add_idx = rng.choice(len(sb_spells), size=k, replace=False).tolist()
        new_spells = [s for idx, s in enumerate(main_spell_list) if idx not in drop_idx]
        new_spells.extend(sb_spells[int(i)] for i in add_idx)
        _try_add(
            _assemble_candidate(
                pool,
                new_spells,
                nb_lands,
                core_colors=parent.core_colors,
                splash_color=parent.splash_color,
                total_lands=parent.total_lands,
                tag=f"{tag_prefix}-swap{k}-{attempts}",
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
                # Track recent seat-0 win-probability estimates from the critic V(s).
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


class DeckSearchConfig(StrictModel):
    """Hyperparameters for all 4 zero-human-data search stages."""

    max_candidates: int = Field(default=12, ge=4)
    min_viable_depth: int = Field(default=18, ge=10)
    # Stage B successive halving (12 -> 6 -> 3 -> top-2 + winner)
    stage_b_r1_opponents: int = Field(default=2, ge=1)
    stage_b_r2_opponents: int = Field(default=3, ge=1)
    stage_b_r3_deals: int = Field(default=2, ge=1)
    # Stage C local swap + 16/17/18 land search
    stage_c_rounds: int = Field(default=3, ge=1)
    stage_c_elite0_neighbors: tuple[int, ...] = (5, 4, 4)
    stage_c_elite1_neighbors: tuple[int, ...] = (3, 2, 2)
    stage_c_final_deals: int = Field(default=2, ge=1)
    # Stage D value-guided early-truncation pre-filter
    stage_d_value_steps: int = Field(default=24, ge=4)
    stage_d_r1_opponents: int = Field(default=4, ge=1)
    stage_d_swap_neighbors_e0: int = Field(default=8, ge=2)
    stage_d_swap_neighbors_e1: int = Field(default=4, ge=1)
    stage_d_final_deals: int = Field(default=1, ge=1)
    # Common engine caps
    full_game_max_steps: int = Field(default=10_000, ge=20)
    streams: int = Field(default=128, ge=2)
    seed: int = Field(default=354_001, ge=0)


@dataclass(frozen=True)
class StageSearchOutput:
    """Outputs and telemetry for one search stage over a set of pools."""

    stage: StageName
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


def _paired_round_robin_pairs(n: int, opponents_per_item: int) -> list[tuple[int, int]]:
    """Deterministic balanced undirected pairings on `0..n-1` (no self-pairs)."""
    if n <= 1:
        return []
    k = min(opponents_per_item, n - 1)
    pairs: set[tuple[int, int]] = set()
    # Connect each index to cyclic offsets; guarantees near-regular degree k.
    offsets = [1 + (step // 2) * (1 if step % 2 == 0 else -1) for step in range(k)]
    for i in range(n):
        for off in offsets:
            j = (i + off) % n
            if i == j:
                continue
            a, b = (i, j) if i < j else (j, i)
            pairs.add((a, b))
    # If odd n * k leaves any node under-covered, add a few chord edges.
    degree = Counter[int]()
    for a, b in pairs:
        degree[a] += 1
        degree[b] += 1
    for i in range(n):
        for j in range(i + 1, n):
            if degree[i] >= k:
                break
            if (i, j) not in pairs and degree[j] < k:
                pairs.add((i, j))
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
    use_value_tail: bool,
) -> tuple[list[list[float]], int, int]:
    """Play balanced CRN play/draw pairs across all pools in one vectorized batch."""
    requests: list[SearchGameRequest] = []
    # Track `(pool_idx, idx_a, idx_b, swapped)` for every request.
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
                # Common Random Numbers: deal seed shared across pairs in the same deal slot.
                deal_seed = seed_base + p_idx * 1_000 + deal_ord * 17
                pol_seed = seed_base + p_idx * 10_000 + pair_ord * 13 + deal_ord * 31
                requests.append(SearchGameRequest(di, dj, deal_seed, pol_seed))
                meta.append((p_idx, i, j, False))
                requests.append(SearchGameRequest(dj, di, deal_seed, pol_seed + 1))
                meta.append((p_idx, i, j, True))

    result = scorer(requests, max_steps, use_value_tail)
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


# ---------------------------------------------------------------------------
# Stage B: Zero-human CRN successive halving over color cores


def run_stage_b_search(
    pools: Sequence[Pool],
    scorer: BatchScorer,
    config: DeckSearchConfig,
    *,
    initial_candidates: Sequence[Sequence[CandidateDeck]] | None = None,
) -> StageSearchOutput:
    """Run Stage B (`tournament-color-core`): 12 -> 6 -> 3 -> top-2 + #1 champion."""
    started = perf_counter()
    if initial_candidates is None:
        pool_cands = [
            generate_color_core_candidates(
                pool,
                max_candidates=config.max_candidates,
                min_viable_depth=config.min_viable_depth,
                seed=config.seed + 100 + i,
            )
            for i, pool in enumerate(pools)
        ]
    else:
        pool_cands = [list(cands) for cands in initial_candidates]

    total_games = 0
    total_failed = 0

    # Round 1: all candidates -> keep top half (<= 6).
    r1_pairs = [
        _paired_round_robin_pairs(len(cands), config.stage_b_r1_opponents)
        for cands in pool_cands
    ]
    r1_scores, g1, f1 = _run_crn_tournament_round(
        pools,
        pool_cands,
        r1_pairs,
        deals_per_pair=1,
        seed_base=config.seed + 10_000,
        scorer=scorer,
        max_steps=config.full_game_max_steps,
        use_value_tail=False,
    )
    total_games += g1
    total_failed += f1

    r2_cands: list[list[CandidateDeck]] = []
    r2_orig_idx: list[list[int]] = []
    for cands, scores in zip(pool_cands, r1_scores, strict=True):
        keep = max(3, min(6, (len(cands) + 1) // 2))
        order = sorted(range(len(cands)), key=lambda i: (-scores[i], i))[:keep]
        r2_orig_idx.append(order)
        r2_cands.append([cands[i] for i in order])

    # Round 2: <= 6 survivors -> keep top 3.
    r2_pairs = [
        _paired_round_robin_pairs(len(cands), config.stage_b_r2_opponents)
        for cands in r2_cands
    ]
    r2_scores, g2, f2 = _run_crn_tournament_round(
        pools,
        r2_cands,
        r2_pairs,
        deals_per_pair=1,
        seed_base=config.seed + 20_000,
        scorer=scorer,
        max_steps=config.full_game_max_steps,
        use_value_tail=False,
    )
    total_games += g2
    total_failed += f2

    r3_cands: list[list[CandidateDeck]] = []
    for cands, scores in zip(r2_cands, r2_scores, strict=True):
        keep = min(3, len(cands))
        order = sorted(range(len(cands)), key=lambda i: (-scores[i], i))[:keep]
        r3_cands.append([cands[i] for i in order])

    # Round 3: full round-robin among top 3 -> winner + top-2 elites.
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
        use_value_tail=False,
    )
    total_games += g3
    total_failed += f3

    winners: list[CandidateDeck] = []
    elites: list[tuple[CandidateDeck, ...]] = []
    for cands, scores in zip(r3_cands, r3_scores, strict=True):
        order = sorted(range(len(cands)), key=lambda i: (-scores[i], i))
        winners.append(cands[order[0]])
        elites.append(tuple(cands[i] for i in order[:2]))

    # Also build combined score vector over initial candidates for Stage D correlation diagnostics.
    combined_scores: list[tuple[float, ...]] = []
    for p_idx, scores_r1 in enumerate(r1_scores):
        merged = list(scores_r1)
        for local_i, orig_i in enumerate(r2_orig_idx[p_idx]):
            merged[orig_i] = 0.4 * merged[orig_i] + 0.6 * r2_scores[p_idx][local_i]
        combined_scores.append(tuple(merged))

    return StageSearchOutput(
        stage="tournament-color-core",
        decks=tuple(winners),
        elites=tuple(elites),
        wall_seconds=perf_counter() - started,
        full_games=total_games,
        truncated_games=0,
        failed_games=total_failed,
        candidate_scores=tuple(combined_scores),
        extra={"initial_candidate_counts": [len(c) for c in pool_cands]},
    )


# ---------------------------------------------------------------------------
# Stage C: Multi-round batched CRN local-swap + 16/17/18 land refinement


def _score_neighbors_against_elites(
    pools: Sequence[Pool],
    elites_per_pool: Sequence[tuple[CandidateDeck, ...]],
    neighbors_e0: Sequence[Sequence[CandidateDeck]],
    neighbors_e1: Sequence[Sequence[CandidateDeck]],
    *,
    seed_base: int,
    scorer: BatchScorer,
    max_steps: int,
    use_value_tail: bool,
) -> tuple[list[list[float]], list[list[float]], list[float], list[float], int, int]:
    """Score each elite's neighbors with CRN against both elites (preventing mirror overfit)."""
    requests: list[SearchGameRequest] = []
    # tag: ("e0_vs_e1", p_idx, swapped) or ("n0", p_idx, n_idx, vs_idx, swapped) or ("n1", ...)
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

        # Anchor matchup e0 vs e1 (gives exact baseline CRN score for e0 & e1).
        requests.append(SearchGameRequest(d0, d1, deal_b, pol_base))
        meta.append(("anchor", p_idx, 0, 1, False))
        requests.append(SearchGameRequest(d1, d0, deal_b, pol_base + 1))
        meta.append(("anchor", p_idx, 0, 1, True))

        for n_idx, cand in enumerate(neighbors_e0[p_idx]):
            dn = _get(p_idx, cand)
            # Play 2 legs vs parent e0 (deal_a) + 2 legs vs rival e1 (deal_b).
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
            # Play 2 legs vs parent e1 (deal_a) + 2 legs vs rival e0 (deal_b).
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

    result = scorer(requests, max_steps, use_value_tail)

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

    # Incumbent baseline: 0.50 against itself + anchor win rate against the rival elite.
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


def run_stage_c_search(
    pools: Sequence[Pool],
    stage_b_output: StageSearchOutput,
    scorer: BatchScorer,
    config: DeckSearchConfig,
) -> StageSearchOutput:
    """Run Stage C (`core-plus-swap-search`): multi-round CRN local-swap + 16/17/18 land search."""
    started = perf_counter()
    elites: list[tuple[CandidateDeck, ...]] = list(stage_b_output.elites)
    total_games = 0
    total_failed = 0
    swaps_accepted = 0

    for round_idx in range(config.stage_c_rounds):
        k0 = config.stage_c_elite0_neighbors[
            min(round_idx, len(config.stage_c_elite0_neighbors) - 1)
        ]
        k1 = config.stage_c_elite1_neighbors[
            min(round_idx, len(config.stage_c_elite1_neighbors) - 1)
        ]
        include_lands = round_idx in (0, config.stage_c_rounds - 1)
        allow_two = round_idx >= 1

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
                generate_local_neighbors(
                    pool,
                    e0,
                    count=k0,
                    include_land_grid=include_lands,
                    allow_two_card_swap=allow_two,
                    rng=rng0,
                    tag_prefix=f"r{round_idx + 1}-e0",
                )
            )
            neighbors_e1.append(
                generate_local_neighbors(
                    pool,
                    e1,
                    count=k1,
                    include_land_grid=(round_idx == 0),
                    allow_two_card_swap=False,
                    rng=rng1,
                    tag_prefix=f"r{round_idx + 1}-e1",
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
                use_value_tail=False,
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
                    e0 = neighbors_e0[p_idx][best_i]
                    swaps_accepted += 1
            if n1_scores[p_idx]:
                best_j = int(np.argmax(n1_scores[p_idx]))
                if n1_scores[p_idx][best_j] > e1_base[p_idx] + 1e-6:
                    e1 = neighbors_e1[p_idx][best_j]
                    swaps_accepted += 1
            next_elites.append((e0, e1) if e1.signature != e0.signature else (e0,))
        elites = next_elites

    # Finalist playoff: deduplicated `{elite_0, elite_1, stage_b_winner}` per pool.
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
        use_value_tail=False,
    )
    total_games += g_fin
    total_failed += f_fin

    winners: list[CandidateDeck] = []
    final_elites: list[tuple[CandidateDeck, ...]] = []
    changed_from_b = 0
    for p_idx, (cands, scores) in enumerate(zip(finalists, final_scores, strict=True)):
        order = sorted(range(len(cands)), key=lambda i: (-scores[i], i))
        winner = cands[order[0]]
        if winner.signature != stage_b_output.decks[p_idx].signature:
            changed_from_b += 1
        winners.append(winner)
        final_elites.append(tuple(cands[i] for i in order[:2]))

    return StageSearchOutput(
        stage="core-plus-swap-search",
        decks=tuple(winners),
        elites=tuple(final_elites),
        wall_seconds=perf_counter() - started,
        full_games=total_games,
        truncated_games=0,
        failed_games=total_failed,
        extra={
            "swaps_accepted": swaps_accepted,
            "changed_from_stage_b": changed_from_b,
            "land_count_histogram": dict(
                sorted(Counter(d.total_lands for d in winners).items())
            ),
        },
    )


# ---------------------------------------------------------------------------
# Stage D: Early-horizon `V(s)` pre-filter + compact full-game playoffs


def run_stage_d_search(
    pools: Sequence[Pool],
    scorer: BatchScorer,
    config: DeckSearchConfig,
    *,
    initial_candidates: Sequence[Sequence[CandidateDeck]] | None = None,
) -> StageSearchOutput:
    """Run Stage D (`value-guided-core-search`): fast `V(s)` core+swap pre-filter."""
    started = perf_counter()
    if initial_candidates is None:
        pool_cands = [
            generate_color_core_candidates(
                pool,
                max_candidates=config.max_candidates,
                min_viable_depth=config.min_viable_depth,
                seed=config.seed + 100 + i,
            )
            for i, pool in enumerate(pools)
        ]
    else:
        pool_cands = [list(cands) for cands in initial_candidates]

    full_games = 0
    trunc_games = 0
    total_failed = 0

    # Phase D1: Early-horizon truncated `V(s)` screen over all initial candidates (12 -> 3).
    d1_pairs = [
        _paired_round_robin_pairs(len(cands), config.stage_d_r1_opponents)
        for cands in pool_cands
    ]
    d1_scores, g_d1, f_d1 = _run_crn_tournament_round(
        pools,
        pool_cands,
        d1_pairs,
        deals_per_pair=1,
        seed_base=config.seed + 500_000,
        scorer=scorer,
        max_steps=config.stage_d_value_steps,
        use_value_tail=True,
    )
    trunc_games += g_d1
    total_failed += f_d1

    top3_cands: list[list[CandidateDeck]] = []
    for cands, scores in zip(pool_cands, d1_scores, strict=True):
        keep = min(3, len(cands))
        order = sorted(range(len(cands)), key=lambda i: (-scores[i], i))[:keep]
        top3_cands.append([cands[i] for i in order])

    # Phase D2: Full-game CRN playoff on top-3 surviving cores -> top-2 elites.
    d2_pairs = [
        list(itertools.combinations(range(len(cands)), 2)) for cands in top3_cands
    ]
    d2_scores, g_d2, f_d2 = _run_crn_tournament_round(
        pools,
        top3_cands,
        d2_pairs,
        deals_per_pair=config.stage_b_r3_deals,
        seed_base=config.seed + 550_000,
        scorer=scorer,
        max_steps=config.full_game_max_steps,
        use_value_tail=False,
    )
    full_games += g_d2
    total_failed += f_d2

    elites: list[tuple[CandidateDeck, ...]] = []
    for cands, scores in zip(top3_cands, d2_scores, strict=True):
        order = sorted(range(len(cands)), key=lambda i: (-scores[i], i))
        elites.append(tuple(cands[i] for i in order[:2]))

    # Phase D3: `V(s)`-guided pre-filter over 12 local-swap + 16/17/18 land neighbors.
    neighbors_e0: list[list[CandidateDeck]] = []
    neighbors_e1: list[list[CandidateDeck]] = []
    for p_idx, (pool, pool_elites) in enumerate(zip(pools, elites, strict=True)):
        rng0 = np.random.default_rng(config.seed + 600_000 + p_idx * 2)
        rng1 = np.random.default_rng(config.seed + 600_000 + p_idx * 2 + 1)
        e0 = pool_elites[0]
        e1 = pool_elites[1] if len(pool_elites) > 1 else pool_elites[0]
        neighbors_e0.append(
            generate_local_neighbors(
                pool,
                e0,
                count=config.stage_d_swap_neighbors_e0,
                include_land_grid=True,
                allow_two_card_swap=True,
                rng=rng0,
                tag_prefix="d-e0",
            )
        )
        neighbors_e1.append(
            generate_local_neighbors(
                pool,
                e1,
                count=config.stage_d_swap_neighbors_e1,
                include_land_grid=True,
                allow_two_card_swap=False,
                rng=rng1,
                tag_prefix="d-e1",
            )
        )

    n0_v, n1_v, _, _, g_d3, f_d3 = _score_neighbors_against_elites(
        pools,
        elites,
        neighbors_e0,
        neighbors_e1,
        seed_base=config.seed + 650_000,
        scorer=scorer,
        max_steps=config.stage_d_value_steps,
        use_value_tail=True,
    )
    trunc_games += g_d3
    total_failed += f_d3

    # Compact full-game finalist playoff: `{e0, e1, best_v_n0, best_v_n1}` (deduped).
    finalists: list[list[CandidateDeck]] = []
    for p_idx, pool_elites in enumerate(elites):
        picked: list[CandidateDeck] = list(pool_elites)
        if n0_v[p_idx]:
            best_i = int(np.argmax(n0_v[p_idx]))
            picked.append(neighbors_e0[p_idx][best_i])
        if n1_v[p_idx]:
            best_j = int(np.argmax(n1_v[p_idx]))
            picked.append(neighbors_e1[p_idx][best_j])
        uniq: list[CandidateDeck] = []
        seen_sig: set[tuple[tuple[str, int], ...]] = set()
        for cand in picked:
            if cand.signature not in seen_sig:
                seen_sig.add(cand.signature)
                uniq.append(cand)
        finalists.append(uniq)

    fin_pairs = [
        list(itertools.combinations(range(len(cands)), 2)) for cands in finalists
    ]
    fin_scores, g_fin, f_fin = _run_crn_tournament_round(
        pools,
        finalists,
        fin_pairs,
        deals_per_pair=config.stage_d_final_deals,
        seed_base=config.seed + 700_000,
        scorer=scorer,
        max_steps=config.full_game_max_steps,
        use_value_tail=False,
    )
    full_games += g_fin
    total_failed += f_fin

    winners: list[CandidateDeck] = []
    final_elites: list[tuple[CandidateDeck, ...]] = []
    for cands, scores in zip(finalists, fin_scores, strict=True):
        order = sorted(range(len(cands)), key=lambda i: (-scores[i], i))
        winners.append(cands[order[0]])
        final_elites.append(tuple(cands[i] for i in order[:2]))

    return StageSearchOutput(
        stage="value-guided-core-search",
        decks=tuple(winners),
        elites=tuple(final_elites),
        wall_seconds=perf_counter() - started,
        full_games=full_games,
        truncated_games=trunc_games,
        failed_games=total_failed,
        candidate_scores=tuple(tuple(row) for row in d1_scores),
        extra={
            "value_steps": config.stage_d_value_steps,
            "land_count_histogram": dict(
                sorted(Counter(d.total_lands for d in winners).items())
            ),
        },
    )


# ---------------------------------------------------------------------------
# Diagnostics (matching Stage 2 Test 1 / Stage 2.1 definitions)


def compute_deck_diagnostics(decks: Sequence[managym.Deck]) -> dict[str, float]:
    """Compute structural deck diagnostics (size, stop@40, lands, spell colors, pip alignment)."""
    if not decks:
        return {}
    info, _ = catalog_deck_info()
    sizes: list[int] = []
    lands: list[int] = []
    basics: list[int] = []
    nb_lands: list[int] = []
    colors_used: list[int] = []
    pip_cosines: list[float] = []
    pip_l1_aligns: list[float] = []
    pip_covered_3src: list[float] = []
    stop_40 = 0

    for d in decks:
        total = sum(d.main.values())
        sizes.append(total)
        if total == TARGET_DECK_SIZE:
            stop_40 += 1
        land_n = 0
        basic_n = 0
        nb_land_n = 0
        pips = np.zeros(5, dtype=np.float64)
        sources = np.zeros(5, dtype=np.float64)
        for name, cnt in d.main.items():
            card = info.get(name)
            if card is None:
                continue
            for c in range(5):
                if card.produced_colors[c]:
                    sources[c] += cnt
            if card.is_land:
                land_n += cnt
                if card.is_basic:
                    basic_n += cnt
                else:
                    nb_land_n += cnt
            else:
                for c in range(5):
                    pips[c] += card.pips[c] * cnt
        lands.append(land_n)
        basics.append(basic_n)
        nb_lands.append(nb_land_n)
        colors_used.append(int(np.sum(pips > 0.0)))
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
        "mean_spell_colors": float(np.mean(colors_used)),
        "mana_pip_cosine": float(np.mean(pip_cosines)),
        "mana_pip_l1_align": float(np.mean(pip_l1_aligns)),
        "pip_covered_3src_rate": float(np.mean(pip_covered_3src)),
    }


def value_rank_correlation(
    stage_b_scores: Sequence[Sequence[float]],
    stage_d_scores: Sequence[Sequence[float]],
) -> dict[str, float]:
    """Within-pool Spearman & Pearson correlation between Stage D `V(s)` and Stage B full-game win rate."""
    spearmans: list[float] = []
    pearsons: list[float] = []
    top1_agreement = 0
    top3_overlap: list[float] = []
    compared = 0

    for b_row, d_row in zip(stage_b_scores, stage_d_scores, strict=True):
        if len(b_row) != len(d_row) or len(b_row) < 3:
            continue
        x = np.asarray(b_row, dtype=np.float64)
        y = np.asarray(d_row, dtype=np.float64)
        compared += 1
        if np.argmax(x) == np.argmax(y):
            top1_agreement += 1
        b_top3 = set(np.argsort(-x)[:3].tolist())
        d_top3 = set(np.argsort(-y)[:3].tolist())
        top3_overlap.append(len(b_top3 & d_top3) / 3.0)
        if np.std(x) > 1e-8 and np.std(y) > 1e-8:
            pearsons.append(float(np.corrcoef(x, y)[0, 1]))
            rx = np.argsort(np.argsort(x)).astype(np.float64)
            ry = np.argsort(np.argsort(y)).astype(np.float64)
            spearmans.append(float(np.corrcoef(rx, ry)[0, 1]))

    return {
        "pools_compared": float(compared),
        "mean_spearman": float(np.mean(spearmans)) if spearmans else 0.0,
        "mean_pearson": float(np.mean(pearsons)) if pearsons else 0.0,
        "top1_agreement": float(top1_agreement / max(1, compared)),
        "top3_overlap": float(np.mean(top3_overlap)) if top3_overlap else 0.0,
    }
