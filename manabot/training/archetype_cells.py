"""Three-way within-set macro-archetype partitioning (aggro, midrange, control).

Fits per-set thresholds strictly on training pools using format-independent
`deck_stats.summarize` features (mana curve, creature share, instant/sorcery
share) and reuses those thresholds to classify held-out pools without leakage.
Produces family-aligned `UniformDecks` rosters and normalized group-weight
profiles for specialist and multi-policy league training.
"""

from __future__ import annotations

from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from typing import Literal

import numpy as np

from manabot.belief.deck_belief import format_cards
from manabot.belief.deck_stats import (
    COLOR_DIM,
    MACRO_SCALES,
    MACRO_START,
    deck_stats,
    summarize,
)
from manabot.pools import Pool
from manabot.recipes.limited_pools import Population, deck, limited_format
from manabot.training.decks import UniformDecks
from manabot.training.guild_curriculum import guild_labels
import managym

type MacroArchetype = Literal["aggro", "midrange", "control"]
ARCHETYPES: tuple[MacroArchetype, ...] = ("aggro", "midrange", "control")

type GuildCode = Literal["UW", "BU", "UR", "BR", "GU", "GR", "BG", "GW", "WB", "RW"]
STAGE1B_GUILDS: tuple[GuildCode, ...] = ("RW", "BU", "BG", "GU")
PROFILE_BY_GUILD: dict[GuildCode, int] = {
    guild: idx + 1 for idx, guild in enumerate(STAGE1B_GUILDS)
}

PROFILE_NATURAL = 0
PROFILE_BY_ARCHETYPE: dict[MacroArchetype, int] = {
    "aggro": 1,
    "midrange": 2,
    "control": 3,
}

_MV_WEIGHTS = np.array([1.0, 2.0, 3.0, 4.0, 5.5], dtype=np.float32)
_CREATURE_COL = COLOR_DIM + 1
_SPELL_COL = COLOR_DIM + 2
_MV_START = COLOR_DIM + 3


@dataclass(frozen=True, slots=True)
class ArchetypeSpec:
    """Train-fitted thresholds partitioning one set into aggro / midrange / control."""

    population: str
    mv_cut: float
    sc_mean: float
    sc_std: float
    mv_mean: float
    mv_std: float
    ctrl_cut: float

    def to_dict(self) -> dict[str, object]:
        return {
            "population": self.population,
            "mv_cut": round(self.mv_cut, 6),
            "sc_mean": round(self.sc_mean, 6),
            "sc_std": round(self.sc_std, 6),
            "mv_mean": round(self.mv_mean, 6),
            "mv_std": round(self.mv_std, 6),
            "ctrl_cut": round(self.ctrl_cut, 6),
        }


@dataclass(frozen=True, slots=True)
class ArchetypeGroup:
    """One contiguous `(set, macro-archetype)` deck group inside a set family."""

    population: str
    archetype: MacroArchetype
    family: int
    members: tuple[int, ...]
    mean_mv: float
    mean_creature_share: float
    mean_spell_share: float

    @property
    def name(self) -> str:
        return f"{self.population}-{self.archetype}"


@dataclass(frozen=True, slots=True)
class ArchetypePartition:
    """Nine-set (or multi-set) macro-archetype groups, family IDs, and weight profiles."""

    populations: tuple[str, ...]
    groups: tuple[ArchetypeGroup, ...]
    specs: Mapping[str, ArchetypeSpec]

    @property
    def group_names(self) -> tuple[str, ...]:
        return tuple(group.name for group in self.groups)

    @property
    def group_families(self) -> tuple[int, ...]:
        return tuple(group.family for group in self.groups)

    def natural_weights(self) -> tuple[float, ...]:
        """Equal 1/num_sets per set, proportional to archetype share within each set."""
        set_totals: dict[int, int] = {}
        for group in self.groups:
            set_totals[group.family] = set_totals.get(group.family, 0) + len(
                group.members
            )
        num_sets = len(self.populations)
        return tuple(
            (1.0 / num_sets) * (len(group.members) / set_totals[group.family])
            for group in self.groups
        )

    def specialist_weights(
        self, target: MacroArchetype, *, focus: float = 0.80
    ) -> tuple[float, ...]:
        """Give `focus` mass to `target` and `1 - focus` to anchor archetypes per set."""
        if not 0.0 < focus <= 1.0:
            raise ValueError("specialist focus must lie in (0, 1]")
        other_totals: dict[int, int] = {}
        for group in self.groups:
            if group.archetype != target:
                other_totals[group.family] = other_totals.get(group.family, 0) + len(
                    group.members
                )
        num_sets = len(self.populations)
        weights: list[float] = []
        for group in self.groups:
            if group.archetype == target:
                weights.append(focus / num_sets)
            else:
                denom = other_totals[group.family]
                weights.append(
                    ((1.0 - focus) / num_sets) * (len(group.members) / denom)
                )
        return tuple(weights)

    def weight_profiles(self, *, focus: float = 0.80) -> tuple[tuple[float, ...], ...]:
        """Ordered `(natural, aggro, midrange, control)` profiles for Rust slot routing."""
        return (
            self.natural_weights(),
            self.specialist_weights("aggro", focus=focus),
            self.specialist_weights("midrange", focus=focus),
            self.specialist_weights("control", focus=focus),
        )

    def classify(
        self, population: str, profiles: np.ndarray
    ) -> tuple[MacroArchetype, ...]:
        """Classify decks from `population` using train-fitted thresholds."""
        return classify_archetypes(profiles, self.specs[population])

    def audit(self) -> dict[str, object]:
        return {
            "populations": list(self.populations),
            "num_groups": len(self.groups),
            "specs": {pop: self.specs[pop].to_dict() for pop in self.populations},
            "groups": [
                {
                    "name": g.name,
                    "population": g.population,
                    "archetype": g.archetype,
                    "family": g.family,
                    "count": len(g.members),
                    "mean_mv": round(g.mean_mv, 3),
                    "mean_creatures_per_40": round(g.mean_creature_share * 40.0, 2),
                    "mean_spells_per_40": round(g.mean_spell_share * 40.0, 2),
                }
                for g in self.groups
            ],
        }


def average_mana_value(profiles: np.ndarray) -> np.ndarray:
    """Expected nonland mana value proxy from `deck_stats.summarize` rows."""
    return profiles[:, _MV_START : _MV_START + len(_MV_WEIGHTS)] @ _MV_WEIGHTS


def pool_profiles(population: Population, pools: Sequence[Pool]) -> np.ndarray:
    """Summarize `human_build` decks for `pools` in `population`."""
    cards = format_cards(limited_format(population))
    counts = np.empty((len(pools), len(cards.names)), dtype=np.float32)
    for index, pool in enumerate(pools):
        counts[index] = cards.counts(pool.human_build)
    return summarize(deck_stats(cards), counts)


def fit_archetype_spec(population: str, profiles: np.ndarray) -> ArchetypeSpec:
    """Fit aggro (low-curve tertile) vs midrange (creature) vs control (spell/high-curve)."""
    if len(profiles) < 3:
        raise ValueError(f"need at least 3 decks to fit archetypes for {population}")
    mv = average_mana_value(profiles)
    mv_cut = float(np.quantile(mv, 1.0 / 3.0))
    non_aggro = mv > mv_cut
    if int(non_aggro.sum()) < 2:
        # Degenerate ties at the tertile: break strictly by rank order.
        order = np.argsort(mv, kind="stable")
        non_aggro = np.zeros(len(profiles), dtype=bool)
        non_aggro[order[len(order) // 3 :]] = True
        mv_cut = float(mv[order[len(order) // 3 - 1]])
    sc = profiles[:, _SPELL_COL] - profiles[:, _CREATURE_COL]
    sc_mean = float(sc[non_aggro].mean())
    sc_std = float(sc[non_aggro].std() + 1e-6)
    mv_mean = float(mv[non_aggro].mean())
    mv_std = float(mv[non_aggro].std() + 1e-6)
    ctrl_score = (sc - sc_mean) / sc_std + 0.5 * (mv - mv_mean) / mv_std
    ctrl_cut = float(np.median(ctrl_score[non_aggro]))
    return ArchetypeSpec(
        population=population,
        mv_cut=mv_cut,
        sc_mean=sc_mean,
        sc_std=sc_std,
        mv_mean=mv_mean,
        mv_std=mv_std,
        ctrl_cut=ctrl_cut,
    )


def classify_archetypes(
    profiles: np.ndarray, spec: ArchetypeSpec
) -> tuple[MacroArchetype, ...]:
    """Assign each deck profile row to `aggro`, `midrange`, or `control`."""
    mv = average_mana_value(profiles)
    sc = profiles[:, _SPELL_COL] - profiles[:, _CREATURE_COL]
    ctrl_score = (sc - spec.sc_mean) / spec.sc_std + 0.5 * (
        mv - spec.mv_mean
    ) / spec.mv_std
    labels: list[MacroArchetype] = []
    for i in range(len(profiles)):
        if float(mv[i]) <= spec.mv_cut:
            labels.append("aggro")
        elif float(ctrl_score[i]) >= spec.ctrl_cut:
            labels.append("control")
        else:
            labels.append("midrange")
    return tuple(labels)


def build_archetype_partition(
    profiles_by_set: Mapping[str, np.ndarray],
) -> ArchetypePartition:
    """Partition each set into three balanced macro-archetype groups."""
    populations = tuple(profiles_by_set)
    if not populations:
        raise ValueError("profiles_by_set must be nonempty")
    groups: list[ArchetypeGroup] = []
    specs: dict[str, ArchetypeSpec] = {}
    for family, population in enumerate(populations):
        profiles = profiles_by_set[population]
        spec = fit_archetype_spec(population, profiles)
        specs[population] = spec
        labels = classify_archetypes(profiles, spec)
        mv = average_mana_value(profiles)
        creatures = profiles[:, _CREATURE_COL]
        spells = profiles[:, _SPELL_COL]
        by_arch: dict[MacroArchetype, list[int]] = {arch: [] for arch in ARCHETYPES}
        for idx, arch in enumerate(labels):
            by_arch[arch].append(idx)
        # Guard against degenerate tie splits by ensuring each archetype is non-empty.
        if any(not by_arch[arch] for arch in ARCHETYPES):
            order = np.argsort(mv, kind="stable").tolist()
            n = len(order)
            t1 = max(1, n // 3)
            t2 = max(t1 + 1, (2 * n) // 3)
            by_arch = {
                "aggro": order[:t1],
                "midrange": order[t1:t2],
                "control": order[t2:],
            }
        for arch in ARCHETYPES:
            members = tuple(by_arch[arch])
            if not members:
                raise ValueError(f"empty archetype {population}-{arch}")
            idx_arr = np.asarray(members, dtype=np.intp)
            groups.append(
                ArchetypeGroup(
                    population=population,
                    archetype=arch,
                    family=family,
                    members=members,
                    mean_mv=float(mv[idx_arr].mean()),
                    mean_creature_share=float(creatures[idx_arr].mean()),
                    mean_spell_share=float(spells[idx_arr].mean()),
                )
            )
    return ArchetypePartition(
        populations=populations,
        groups=tuple(groups),
        specs=specs,
    )


def build_archetype_roster(
    train_by_set: Mapping[Population, Sequence[Pool]],
) -> tuple[UniformDecks, ArchetypePartition]:
    """Build a family-grouped `UniformDecks` roster and fitted `ArchetypePartition`."""
    profiles_by_set = {
        pop: pool_profiles(pop, pools) for pop, pools in train_by_set.items()
    }
    partition = build_archetype_partition(profiles_by_set)
    decks_by_set = {
        pop: tuple(deck(pool) for pool in pools) for pop, pools in train_by_set.items()
    }
    decks: list[managym.Deck] = []
    entry_ids: list[str] = []
    group_sizes: list[int] = []
    for group in partition.groups:
        pop = group.population
        pop_pools = train_by_set[pop]  # type: ignore[index]
        pop_decks = decks_by_set[pop]  # type: ignore[index]
        for member in group.members:
            decks.append(pop_decks[member])
            entry_ids.append(f"{group.name}:{pop_pools[member].id}")
        group_sizes.append(len(group.members))
    source = UniformDecks(
        decks=tuple(decks),
        entry_ids=tuple(entry_ids),
        group_sizes=tuple(group_sizes),
        decklists="closed",
        sampling="uniform-independent-v1",
    )
    return source, partition


# ---------------------------------------------------------------------------
# Color-pair (guild) partitioning on the shared Track 6 Color x Macro coordinates


def standardized_deck_coords(profiles: np.ndarray) -> tuple[np.ndarray, np.ndarray]:
    """Split `deck_stats.summarize` rows into standardized `(color, macro)` axes.

    Matches `manabot.training.guild_curriculum.order_guilds` scaling:
    - Color axis (5D): WUBRG pip simplex divided by `0.2`.
    - Macro axis (7D): non-land `creature/spell/mv_1..5p` divided by `MACRO_SCALES`.
    """
    color = profiles[:, :COLOR_DIM] / 0.2
    macro = profiles[:, MACRO_START:] / np.asarray(MACRO_SCALES, dtype=np.float32)
    return color, macro


@dataclass(frozen=True, slots=True)
class GuildDeckGroup:
    """One contiguous `(set, guild)` deck group inside a set family."""

    population: str
    guild: str
    family: int
    members: tuple[int, ...]
    mean_mv: float
    mean_creature_share: float
    mean_spell_share: float

    @property
    def name(self) -> str:
        return f"{self.population}-{self.guild}"


@dataclass(frozen=True, slots=True)
class GuildPartition:
    """Multi-set color-pair (guild) groups, family IDs, and specialist weight profiles."""

    populations: tuple[str, ...]
    groups: tuple[GuildDeckGroup, ...]
    target_guilds: tuple[GuildCode, ...] = STAGE1B_GUILDS

    @property
    def group_names(self) -> tuple[str, ...]:
        return tuple(group.name for group in self.groups)

    @property
    def group_families(self) -> tuple[int, ...]:
        return tuple(group.family for group in self.groups)

    def natural_weights(self) -> tuple[float, ...]:
        """Equal `1 / num_sets` per set, proportional to natural guild share within each set."""
        set_totals: dict[int, int] = {}
        for group in self.groups:
            set_totals[group.family] = set_totals.get(group.family, 0) + len(
                group.members
            )
        num_sets = len(self.populations)
        return tuple(
            (1.0 / num_sets) * (len(group.members) / set_totals[group.family])
            for group in self.groups
        )

    def specialist_weights(
        self, target: str, *, focus: float = 0.80
    ) -> tuple[float, ...]:
        """Give `focus` mass to `target` guild and `1 - focus` to other guilds per set."""
        if not 0.0 < focus <= 1.0:
            raise ValueError("specialist focus must lie in (0, 1]")
        has_target: set[int] = set()
        other_totals: dict[int, int] = {}
        for group in self.groups:
            if group.guild == target:
                has_target.add(group.family)
            else:
                other_totals[group.family] = other_totals.get(group.family, 0) + len(
                    group.members
                )
        missing = [
            self.populations[fam]
            for fam in range(len(self.populations))
            if fam not in has_target
        ]
        if missing:
            raise ValueError(f"target guild {target!r} missing from sets {missing}")
        num_sets = len(self.populations)
        weights: list[float] = []
        for group in self.groups:
            if group.guild == target:
                weights.append(focus / num_sets)
            else:
                denom = other_totals[group.family]
                weights.append(
                    ((1.0 - focus) / num_sets) * (len(group.members) / denom)
                )
        return tuple(weights)

    def weight_profiles(
        self,
        *,
        target_guilds: Sequence[str] | None = None,
        focus: float = 0.80,
    ) -> tuple[tuple[float, ...], ...]:
        """Ordered `(natural, *target_guilds)` weight profiles for Rust slot routing."""
        targets = self.target_guilds if target_guilds is None else tuple(target_guilds)
        return (
            self.natural_weights(),
            *(self.specialist_weights(guild, focus=focus) for guild in targets),
        )

    def classify(self, profiles: np.ndarray) -> tuple[str, ...]:
        """Classify decks using `manabot.training.guild_curriculum.guild_labels`."""
        return guild_labels(profiles)

    def audit(self) -> dict[str, object]:
        return {
            "populations": list(self.populations),
            "target_guilds": list(self.target_guilds),
            "num_groups": len(self.groups),
            "groups": [
                {
                    "name": g.name,
                    "population": g.population,
                    "guild": g.guild,
                    "family": g.family,
                    "count": len(g.members),
                    "mean_mv": round(g.mean_mv, 3),
                    "mean_creatures_per_40": round(g.mean_creature_share * 40.0, 2),
                    "mean_spells_per_40": round(g.mean_spell_share * 40.0, 2),
                }
                for g in self.groups
            ],
        }


def build_guild_partition(
    profiles_by_set: Mapping[str, np.ndarray],
    *,
    target_guilds: tuple[GuildCode, ...] = STAGE1B_GUILDS,
) -> GuildPartition:
    """Partition each set by canonical 2-color guild (`guild_labels`)."""
    populations = tuple(profiles_by_set)
    if not populations:
        raise ValueError("profiles_by_set must be nonempty")
    groups: list[GuildDeckGroup] = []
    for family, population in enumerate(populations):
        profiles = profiles_by_set[population]
        labels = guild_labels(profiles)
        mv = average_mana_value(profiles)
        creatures = profiles[:, _CREATURE_COL]
        spells = profiles[:, _SPELL_COL]
        by_guild: dict[str, list[int]] = {}
        for idx, guild in enumerate(labels):
            by_guild.setdefault(guild, []).append(idx)
        for guild in sorted(by_guild):
            members = tuple(by_guild[guild])
            idx_arr = np.asarray(members, dtype=np.intp)
            groups.append(
                GuildDeckGroup(
                    population=population,
                    guild=guild,
                    family=family,
                    members=members,
                    mean_mv=float(mv[idx_arr].mean()),
                    mean_creature_share=float(creatures[idx_arr].mean()),
                    mean_spell_share=float(spells[idx_arr].mean()),
                )
            )
    return GuildPartition(
        populations=populations,
        groups=tuple(groups),
        target_guilds=target_guilds,
    )


def build_guild_roster(
    train_by_set: Mapping[Population, Sequence[Pool]],
    *,
    target_guilds: tuple[GuildCode, ...] = STAGE1B_GUILDS,
) -> tuple[UniformDecks, GuildPartition]:
    """Build a family-grouped `UniformDecks` roster and `GuildPartition`."""
    profiles_by_set = {
        pop: pool_profiles(pop, pools) for pop, pools in train_by_set.items()
    }
    partition = build_guild_partition(profiles_by_set, target_guilds=target_guilds)
    decks_by_set = {
        pop: tuple(deck(pool) for pool in pools) for pop, pools in train_by_set.items()
    }
    decks: list[managym.Deck] = []
    entry_ids: list[str] = []
    group_sizes: list[int] = []
    for group in partition.groups:
        pop = group.population
        pop_pools = train_by_set[pop]  # type: ignore[index]
        pop_decks = decks_by_set[pop]  # type: ignore[index]
        for member in group.members:
            decks.append(pop_decks[member])
            entry_ids.append(f"{group.name}:{pop_pools[member].id}")
        group_sizes.append(len(group.members))
    source = UniformDecks(
        decks=tuple(decks),
        entry_ids=tuple(entry_ids),
        group_sizes=tuple(group_sizes),
        decklists="closed",
        sampling="uniform-independent-v1",
    )
    return source, partition
