"""Torch-free card feature baselines, legal one-card swaps, and role probes.

Supplies the `deck_stats + colored_sources` representation (Track 6 13D stats
plus explicit WUBRGC mana sources and fixing flags), `managym.format.Limited`
verified one-card swaps for deck ranking, and zero-leakage unseen Standard/Cube
functional role coherence and representation collapse diagnostics.
"""

from __future__ import annotations

from collections import Counter
from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from functools import cache
import json
from pathlib import Path
import re
from typing import Literal

import numpy as np

from manabot.belief.deck_belief import FormatCards
from manabot.belief.deck_stats import STATS_NAMES, deck_stats, summarize
from manabot.pools import Pool, Population
import managym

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
CARD_FEATURE_NAMES: tuple[str, ...] = (*STATS_NAMES, *SOURCE_NAMES)
CARD_FEATURE_DIM = len(CARD_FEATURE_NAMES)  # 13 + 8 = 21
DECK_SUMMARY_DIM = len(STATS_NAMES) + 7  # 13D summarize + 6D sources + fixing = 20

_COLOR_ORDER = ("W", "U", "B", "R", "G", "C")
_COLOR_INDEX = {c: i for i, c in enumerate(_COLOR_ORDER)}
_BASIC_NAMES = frozenset({"Plains", "Island", "Swamp", "Mountain", "Forest"})

RoleName = Literal["removal", "ramp", "sweeper", "cantrip", "trick"]
ROLE_NAMES: tuple[RoleName, ...] = ("removal", "ramp", "sweeper", "cantrip", "trick")


def _extract_mana_sources(definition: Mapping[str, object]) -> np.ndarray:
    """Return 6D WUBRGC mana-source indicator vector for one card definition."""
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
    outputs = re.findall(r"\badd ([^.;\n]+)", lower)
    for output in outputs:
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
def catalog_card_features() -> np.ndarray:
    """21D per-card heuristic features `[catalog_defs, 21]` for every definition."""
    definitions = json.loads(managym.card_definitions_json())
    table = np.zeros((len(definitions), CARD_FEATURE_DIM), dtype=np.float32)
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


def card_stats_and_sources(cards: FormatCards) -> np.ndarray:
    """Per-card 21D `deck_stats + colored_sources` table aligned to `cards`."""
    out = catalog_card_features()[cards.columns].copy()
    out.flags.writeable = False
    return out


def summarize_with_sources(cards: FormatCards, decks: np.ndarray) -> np.ndarray:
    """20D deck summary: 13D `deck_stats.summarize` + 6D colored sources + fixing."""
    base = summarize(deck_stats(cards), decks)
    feat = card_stats_and_sources(cards)
    full = decks.astype(np.float32, copy=False)
    # Normalize colored mana source counts by nominal 17-land Limited mana base.
    sources = (full @ feat[:, len(STATS_NAMES) : len(STATS_NAMES) + 6]) / 17.0
    fixing = (full @ feat[:, len(STATS_NAMES) + 7 : len(STATS_NAMES) + 8]) / 17.0
    return np.concatenate((base, sources, fixing), axis=-1).astype(np.float32)


def card_slot_buckets() -> np.ndarray:
    """Coarse 6-bucket card role/curve index `[catalog_defs]` for Deck-JEPA prompts.

    0 = basic land, 1 = nonbasic land, 2 = low-MV creature (<=3),
    3 = high-MV creature (4+), 4 = instant/sorcery, 5 = other nonland.
    """
    definitions = json.loads(managym.card_definitions_json())
    buckets = np.zeros(len(definitions), dtype=np.int64)
    for i, definition in enumerate(definitions):
        types = set(definition["types"].get("types", ()))
        supertypes = set(definition.get("supertypes") or ())
        if "Land" in types:
            buckets[i] = 0 if "basic" in supertypes else 1
        elif "Creature" in types:
            mv = (definition.get("mana_cost") or {}).get("mana_value", 0)
            buckets[i] = 2 if mv <= 3 else 3
        elif "Instant" in types or "Sorcery" in types:
            buckets[i] = 4
        else:
            buckets[i] = 5
    return buckets


# ---------------------------------------------------------------------------
# Probe 2: Verified legal one-card swaps via managym.format.Limited.build


@dataclass(frozen=True, slots=True)
class SwapPair:
    swap_id: str
    population: Population
    pool_id: str
    base_main: dict[str, int]
    alt_main: dict[str, int]
    base_sideboard: dict[str, int]
    alt_sideboard: dict[str, int]
    cut_card: str
    add_card: str
    on_color: bool


def _pool_to_card_pool(pool_cards: Mapping[str, int]) -> managym.CardPool:
    return managym.CardPool(dict(pool_cards))


def verify_limited_build(
    fmt: managym.format.Limited,
    pool_cards: Mapping[str, int],
    main: Mapping[str, int],
) -> bool:
    """Verify `main` is constructible from `pool_cards` through `Limited.build`."""
    card_pool = _pool_to_card_pool(pool_cards)
    if fmt.issues(managym.Deck(dict(main)), pool=card_pool):
        return False
    build = fmt.build(card_pool, max_cards=max(60, sum(main.values())))
    for name in sorted(main):
        for _ in range(main[name]):
            if build.available.get(name, 0) <= 0:
                return False
            build.select(name)
    return bool(build.can_stop) and dict(build.deck) == dict(main)


def _sideboard_from_pool(
    pool_cards: Mapping[str, int], main: Mapping[str, int]
) -> dict[str, int]:
    return {
        name: count - main.get(name, 0)
        for name, count in pool_cards.items()
        if count > main.get(name, 0)
    }


@cache
def _card_color_masks() -> dict[str, int]:
    """5-bit WUBRG color requirement mask per card name."""
    definitions = json.loads(managym.card_definitions_json())
    masks: dict[str, int] = {}
    for d in definitions:
        if d.get("is_token"):
            continue
        name = d["name"]
        if name in masks:
            continue
        cost = d.get("mana_cost") or {}
        mask = 0
        raw = cost.get("cost") or ()
        for i in range(min(5, len(raw))):
            if raw[i] > 0:
                mask |= 1 << i
        if mask == 0:
            for c in d.get("color_override") or ():
                idx = {"White": 0, "Blue": 1, "Black": 2, "Red": 3, "Green": 4}.get(c)
                if idx is not None:
                    mask |= 1 << idx
        masks[name] = mask
    return masks


def _deck_color_mask(main: Mapping[str, int], color_masks: Mapping[str, int]) -> int:
    basic_bits = {"Plains": 1, "Island": 2, "Swamp": 4, "Mountain": 8, "Forest": 16}
    mask = 0
    for name in main:
        mask |= basic_bits.get(name, 0)
        mask |= color_masks.get(name, 0)
    return mask


def legal_one_card_swaps(
    pools: Sequence[Pool],
    population: Population,
    *,
    count: int,
    seed: int,
    on_color_fraction: float = 0.75,
    verify_with_build: bool = True,
) -> tuple[SwapPair, ...]:
    """Generate distinct legal one-card swaps from `pools` verified by `Limited.build`.

    Each swap removes one nonbasic from `pool.human_build` and adds one unused
    nonbasic from `pool.cards - pool.human_build`. Stratified into `on_color`
    swaps (added card's color pips are a subset of the deck's colors) and
    splash/off-color swaps so representation probes cannot succeed by color
    matching alone.
    """
    fmt = managym.format.Limited.of_boosters([population.lower()])
    color_masks = _card_color_masks()
    rng = np.random.default_rng(seed)
    order = rng.permutation(len(pools))
    target_on_color = round(count * on_color_fraction)
    target_off_color = count - target_on_color

    on_swaps: list[SwapPair] = []
    off_swaps: list[SwapPair] = []

    for idx in order:
        if len(on_swaps) >= target_on_color and len(off_swaps) >= target_off_color:
            break
        pool = pools[int(idx)]
        if managym.unsupported_cards([*pool.cards, *pool.human_build]):
            continue
        base_main = dict(pool.human_build)
        sideboard = _sideboard_from_pool(pool.cards, base_main)
        cuttable = sorted(name for name in base_main if name not in _BASIC_NAMES)
        addable = sorted(name for name in sideboard if name not in _BASIC_NAMES)
        if not cuttable or not addable:
            continue

        deck_mask = _deck_color_mask(base_main, color_masks)
        on_adds = [
            c for c in addable if (color_masks.get(c, 0) & ~deck_mask) == 0
        ]
        off_adds = [
            c for c in addable if (color_masks.get(c, 0) & ~deck_mask) != 0
        ]

        want_on = len(on_swaps) < target_on_color and bool(on_adds)
        want_off = len(off_swaps) < target_off_color and bool(off_adds)
        if not want_on and not want_off:
            continue
        choose_on = want_on and (
            not want_off or len(on_swaps) * max(1, target_off_color) <= len(off_swaps) * max(1, target_on_color)
        )
        candidates = on_adds if choose_on else off_adds
        add_card = str(candidates[int(rng.integers(len(candidates)))])
        cut_choices = [c for c in cuttable if c != add_card]
        if not cut_choices:
            continue
        cut_card = str(cut_choices[int(rng.integers(len(cut_choices)))])

        alt_main = dict(base_main)
        alt_main[cut_card] -= 1
        if alt_main[cut_card] <= 0:
            del alt_main[cut_card]
        alt_main[add_card] = alt_main.get(add_card, 0) + 1

        if verify_with_build:
            if not verify_limited_build(fmt, pool.cards, base_main):
                continue
            if not verify_limited_build(fmt, pool.cards, alt_main):
                continue

        bucket = on_swaps if choose_on else off_swaps
        swap_id = f"{population.lower()}-swap-{len(on_swaps) + len(off_swaps):03d}"
        bucket.append(
            SwapPair(
                swap_id=swap_id,
                population=population,
                pool_id=pool.id,
                base_main=base_main,
                alt_main=alt_main,
                base_sideboard=sideboard,
                alt_sideboard=_sideboard_from_pool(pool.cards, alt_main),
                cut_card=cut_card,
                add_card=add_card,
                on_color=choose_on,
            )
        )

    combined = [*on_swaps, *off_swaps]
    # Re-index swap_ids deterministically after merging on-color and off-color slices.
    return tuple(
        SwapPair(
            swap_id=f"{population.lower()}-swap-{i:03d}",
            population=s.population,
            pool_id=s.pool_id,
            base_main=s.base_main,
            alt_main=s.alt_main,
            base_sideboard=s.base_sideboard,
            alt_sideboard=s.alt_sideboard,
            cut_card=s.cut_card,
            add_card=s.add_card,
            on_color=s.on_color,
        )
        for i, s in enumerate(combined)
    )


# ---------------------------------------------------------------------------
# Probe 3: Unseen Standard / Cube Functional Role Coherence & Collapse


@dataclass(frozen=True, slots=True)
class RoleExample:
    card_def_id: int
    name: str
    role: RoleName
    source: Literal["standard", "cube", "both"]


def _classify_functional_role(definition: Mapping[str, object]) -> RoleName | None:
    types = set(definition["types"].get("types", ()))  # type: ignore[index]
    if "Land" in types:
        return None
    text = str(definition.get("text_box") or "").lower()
    mv = int((definition.get("mana_cost") or {}).get("mana_value", 0))  # type: ignore[union-attr]
    is_spell = bool(types & {"Instant", "Sorcery"})
    is_instant = "Instant" in types
    roles: list[RoleName] = []

    if is_spell and re.search(
        r"(destroy|exile) all (creatures|nonland|permanents)"
        r"|all creatures get -\d+/-\d+"
        r"|deals \d+ damage to each creature",
        text,
    ):
        roles.append("sweeper")

    if definition.get("mana_abilities") or re.search(
        r"\{t\}[^:\n]*:\s*add\b"
        r"|search your library for (a|up to two) [^.\n]*land card[^.\n]*onto the battlefield",
        text,
    ):
        roles.append("ramp")

    if (
        is_spell
        and mv <= 2
        and re.search(
            r"\bdraw a card\b|\bdraw two cards\b"
            r"|look at the top \d+ cards of your library.*into your hand",
            text,
        )
        and not re.search(r"destroy|exile|damage|gets \+|counter target", text)
    ):
        roles.append("cantrip")

    if (
        is_instant
        and re.search(
            r"target creature[^.\n]*gets \+\d+/\+\d+ until end of turn"
            r"|creatures you control get \+\d+/\+\d+ until end of turn"
            r"|target creature[^.\n]*gains "
            r"(indestructible|hexproof|first strike|double strike|lifelink|deathtouch) "
            r"until end of turn",
            text,
        )
        and not re.search(r"destroy target|exile target", text)
    ):
        roles.append("trick")

    if (
        is_spell
        and re.search(
            r"(destroy|exile) target (creature|nonland|artifact|enchantment|planeswalker|permanent)"
            r"|deals \d+ damage to target (creature|any target)"
            r"|target creature gets -\d+/-\d+",
            text,
        )
        and "sweeper" not in roles
    ):
        roles.append("removal")

    return roles[0] if len(roles) == 1 else None


def read_cube_staple_names(path: Path) -> frozenset[str]:
    if not path.is_file():
        return frozenset()
    names: set[str] = set()
    for line in path.read_text(encoding="utf-8").splitlines()[1:]:
        parts = line.split("\t")
        if len(parts) >= 3 and parts[2].strip():
            names.add(parts[2].strip())
    return frozenset(names)


def unseen_card_definitions(
    *,
    excluded_sets: Sequence[str],
    standard_sets: Sequence[str],
    cube_names: frozenset[str] = frozenset(),
) -> tuple[tuple[int, str, Literal["standard", "cube", "both"]], ...]:
    """Return `(card_def_id, name, source)` for eligible unseen Standard/Cube cards."""
    pool = managym.content_pool(managym.WORLD_SETUP)
    eligible: dict[str, int] = {
        row["registry_name"]: int(row["card_def_id"])
        for row in pool["definitions"]
        if row["eligibility"] == "eligible" and row.get("kind", "card") == "card"
    }
    excluded = {
        row["registry_name"]
        for row in managym.set_cards([s.lower() for s in excluded_sets])
        if row["eligibility"] == "eligible"
    }
    std_names = {
        row["registry_name"]
        for row in managym.set_cards([s.lower() for s in standard_sets])
        if row["eligibility"] == "eligible"
    } - excluded
    cube_only = (cube_names & eligible.keys()) - excluded

    rows: list[tuple[int, str, Literal["standard", "cube", "both"]]] = []
    for name in sorted(std_names | cube_only):
        in_std = name in std_names
        in_cube = name in cube_only
        source: Literal["standard", "cube", "both"] = (
            "both" if (in_std and in_cube) else "standard" if in_std else "cube"
        )
        rows.append((eligible[name], name, source))
    return tuple(rows)


def unseen_role_examples(
    *,
    excluded_sets: Sequence[str],
    standard_sets: Sequence[str],
    cube_names: frozenset[str] = frozenset(),
) -> tuple[RoleExample, ...]:
    """Unambiguous functional role examples strictly disjoint from `excluded_sets`."""
    definitions = json.loads(managym.card_definitions_json())
    examples: list[RoleExample] = []
    for def_id, name, source in unseen_card_definitions(
        excluded_sets=excluded_sets,
        standard_sets=standard_sets,
        cube_names=cube_names,
    ):
        role = _classify_functional_role(definitions[def_id])
        if role is not None:
            examples.append(RoleExample(def_id, name, role, source))
    return tuple(examples)


def collapse_diagnostics(embeddings: np.ndarray) -> dict[str, float]:
    """Effective rank, participation ratio, and per-dimension std health."""
    x = np.asarray(embeddings, dtype=np.float64)
    if x.ndim != 2 or len(x) < 2:
        raise ValueError("collapse_diagnostics expects a 2D array with >= 2 rows")
    stds = x.std(axis=0)
    centered = x - x.mean(axis=0, keepdims=True)
    _, s, _ = np.linalg.svd(centered, full_matrices=False)
    s_pos = s[s > 1e-12]
    if len(s_pos) == 0:
        eff_rank = 0.0
        part_ratio = 0.0
    else:
        p = s_pos / s_pos.sum()
        eff_rank = float(np.exp(-(p * np.log(p)).sum()))
        eig = s_pos**2
        part_ratio = float((eig.sum() ** 2) / np.square(eig).sum())
    return {
        "n_cards": float(len(x)),
        "dim": float(x.shape[1]),
        "eff_rank": eff_rank,
        "eff_rank_ratio": eff_rank / float(min(x.shape)),
        "participation_ratio": part_ratio,
        "dim_std_min": float(stds.min()),
        "dim_std_median": float(np.median(stds)),
        "dim_std_mean": float(stds.mean()),
        "dim_std_max": float(stds.max()),
        "dead_dim_fraction": float((stds < 1e-3).mean()),
    }


def role_coherence_metrics(
    embeddings: np.ndarray,
    labels: Sequence[str],
) -> dict[str, float]:
    """Leave-one-out cosine k-NN role clustering and silhouette score."""
    x = np.asarray(embeddings, dtype=np.float64)
    if len(x) != len(labels) or len(x) < 3:
        raise ValueError("embeddings and labels must match with >= 3 items")
    centered = x - x.mean(axis=0, keepdims=True)
    norms = np.linalg.norm(centered, axis=1, keepdims=True).clip(min=1e-12)
    unit = centered / norms
    sim = unit @ unit.T
    np.fill_diagonal(sim, -np.inf)

    unique = sorted(set(labels))
    label_to_id = {label: i for i, label in enumerate(unique)}
    y = np.array([label_to_id[label] for label in labels], dtype=np.int64)
    n = len(y)
    order = np.argsort(-sim, axis=1)

    knn1_pred = y[order[:, 0]]
    knn1_acc = float((knn1_pred == y).mean())

    k5 = min(5, n - 1)
    k10 = min(10, n - 1)
    nbr5 = y[order[:, :k5]]
    nbr10 = y[order[:, :k10]]
    knn5_purity = float((nbr5 == y[:, None]).mean())
    knn10_purity = float((nbr10 == y[:, None]).mean())

    knn5_pred = np.array(
        [Counter(row.tolist()).most_common(1)[0][0] for row in nbr5], dtype=np.int64
    )
    knn5_acc = float((knn5_pred == y).mean())

    f1s: list[float] = []
    per_role_purity: dict[str, float] = {}
    for label, cid in label_to_id.items():
        mask = y == cid
        tp = int(((knn5_pred == cid) & mask).sum())
        fp = int(((knn5_pred == cid) & ~mask).sum())
        fn = int(((knn5_pred != cid) & mask).sum())
        denom = 2 * tp + fp + fn
        f1s.append(2 * tp / denom if denom > 0 else 0.0)
        per_role_purity[f"purity5_{label}"] = float((nbr5[mask] == cid).mean())

    # Cosine silhouette score.
    dist = 1.0 - (unit @ unit.T)
    sil_vals: list[float] = []
    for i in range(n):
        same = (y == y[i]) & (np.arange(n) != i)
        if not same.any():
            continue
        a = float(dist[i, same].mean())
        b = min(
            float(dist[i, y == cid].mean())
            for cid in range(len(unique))
            if cid != y[i] and (y == cid).any()
        )
        sil_vals.append((b - a) / max(a, b, 1e-12))
    silhouette = float(np.mean(sil_vals)) if sil_vals else 0.0

    return {
        "n_labeled": float(n),
        "knn1_acc": knn1_acc,
        "knn5_acc": knn5_acc,
        "knn5_macro_f1": float(np.mean(f1s)),
        "knn5_purity": knn5_purity,
        "knn10_purity": knn10_purity,
        "cosine_silhouette": silhouette,
        **per_role_purity,
    }
