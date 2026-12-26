"""Torch-free zero-shot card feature baselines, 5! WUBRG symmetry, PCA, and role probes.

Internal exploratory module (off `PUBLIC_MODULES`):
- `WubrgTokenSymmetry` builds exact `5! = 120` color-permutation tables over
  `ProgramCatalog` (`Color::White..Color::Green`, `Plains..Forest`, and
  positional `[W, U, B, R, G]` mana/cost/phyrexian integer spans).
- `catalog_card_features` / `card_stats_and_sources` supply the 21D
  `deck_stats + colored_sources` incumbent baseline.
- `fit_pca_basis` / `project_pca` fit strictly source-only low-rank PCA
  projections (zero target-set leakage) for regularized RL Scene hybrids.
- `unseen_role_examples`, `collapse_diagnostics`, and `role_coherence_metrics`
  implement the zero-leakage Standard + Cube unseen functional role probe.
"""

from __future__ import annotations

from collections import Counter
from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from functools import cache
from itertools import permutations
import json
from pathlib import Path
import re
from typing import Literal

import numpy as np

from manabot.belief.deck_belief import FormatCards
from manabot.belief.deck_stats import STATS_NAMES
from manabot.policy.input import ProgramCatalog, program_catalog
from manabot.semantic.learning import TOKEN_KINDS
import managym

WUBRG_COLORS: tuple[str, ...] = ("White", "Blue", "Black", "Red", "Green")
WUBRG_BASICS: tuple[str, ...] = ("Plains", "Island", "Swamp", "Mountain", "Forest")
WUBRG_PERMS: tuple[tuple[int, int, int, int, int], ...] = tuple(permutations(range(5)))
NUM_WUBRG_PERMS = len(WUBRG_PERMS)  # 5! = 120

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

_COLOR_ORDER = ("W", "U", "B", "R", "G", "C")
_COLOR_INDEX = {c: i for i, c in enumerate(_COLOR_ORDER)}

RoleName = Literal["removal", "ramp", "sweeper", "cantrip", "trick"]
ROLE_NAMES: tuple[RoleName, ...] = ("removal", "ramp", "sweeper", "cantrip", "trick")


# ---------------------------------------------------------------------------
# Exact 5! = 120 WUBRG color-permutation symmetry over CatalogTokens


@dataclass(frozen=True, slots=True)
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

    symmetry = WubrgTokenSymmetry(
        word_remap=word_remap,
        inv_perms=inv_perms,
        array_field_words=array_field_words,
        open_bracket_word=open_bracket_word,
        int_word=int_word,
    )
    _WUBRG_SYMMETRY_CACHE[id(cat)] = symmetry
    return symmetry


# ---------------------------------------------------------------------------
# 21D hand-crafted incumbent baseline (`deck_stats + colored_sources`)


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
    return catalog_card_features()[cards.columns].copy()


# ---------------------------------------------------------------------------
# Strictly source-only PCA projection (zero target-set leakage)


@dataclass(frozen=True, slots=True)
class PcaBasis:
    """Frozen centered linear PCA projection fit strictly on source-set cards."""

    mean: np.ndarray  # float32 [D]
    components: np.ndarray  # float32 [k, D], orthonormal rows
    explained_variance_ratio: float


def fit_pca_basis(source_embeddings: np.ndarray, k: int) -> PcaBasis:
    """Fit top-`k` principal components strictly on `source_embeddings` `[N, D]`."""
    x = np.asarray(source_embeddings, dtype=np.float64)
    if x.ndim != 2 or len(x) < 2:
        raise ValueError("fit_pca_basis expects a 2D array with >= 2 rows")
    if k <= 0:
        raise ValueError("PCA rank k must be positive")
    mean = x.mean(axis=0)
    centered = x - mean[None, :]
    _, s, vt = np.linalg.svd(centered, full_matrices=False)
    rank = min(k, vt.shape[0])
    comps = vt[:rank].copy()
    if rank < k:
        pad = np.zeros((k - rank, vt.shape[1]), dtype=np.float64)
        comps = np.concatenate((comps, pad), axis=0)
    var = s**2
    total_var = float(var.sum())
    ratio = float(var[:rank].sum() / total_var) if total_var > 0.0 else 0.0
    return PcaBasis(
        mean=mean.astype(np.float32),
        components=comps.astype(np.float32),
        explained_variance_ratio=ratio,
    )


def project_pca(embeddings: np.ndarray, basis: PcaBasis) -> np.ndarray:
    """Project `embeddings` `[N, D]` onto `basis` -> float32 `[N, k]`."""
    x = np.asarray(embeddings, dtype=np.float32)
    return ((x - basis.mean[None, :]) @ basis.components.T).astype(np.float32)


def set_card_definitions(sets: Sequence[str]) -> tuple[int, ...]:
    """Return sorted unique eligible `card_def_id`s appearing in `sets`."""
    pool = managym.content_pool(managym.WORLD_SETUP)
    eligible: dict[str, int] = {
        row["registry_name"]: int(row["card_def_id"])
        for row in pool["definitions"]
        if row["eligibility"] == "eligible" and row.get("kind", "card") == "card"
    }
    names = {
        row["registry_name"]
        for row in managym.set_cards([s.lower() for s in sets])
        if row["eligibility"] == "eligible" and row["registry_name"] in eligible
    }
    return tuple(sorted(eligible[name] for name in names))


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
