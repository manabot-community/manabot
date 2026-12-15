"""Turn complete-deck profiles into matched-set rosters and a factorial schedule."""

from collections import Counter
from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from itertools import product
from typing import Literal

import numpy as np

from manabot.belief.deck_stats import COLOR_DIM, MACRO_SCALES, MACRO_START
from manabot.training.deck_schedule import DeckSchedule, DeckStage

type Arm = Literal["flat-all", "expand-set", "expand-archetype", "expand-piecewise"]
type MacroArchetype = Literal["fast", "slow", "all"]
_MV_WEIGHTS = np.array([1.0, 2.0, 3.0, 4.0, 5.5], dtype=np.float32)
_MV_START = COLOR_DIM + 3
ARMS: tuple[Arm, ...] = (
    "flat-all",
    "expand-set",
    "expand-archetype",
    "expand-piecewise",
)
_COLORS = "WUBRG"
_GUILDS = {
    frozenset(guild): guild
    for guild in ("UW", "BU", "BR", "GR", "GW", "WB", "UR", "BG", "RW", "GU")
}
_DEPTHS = (1, 3, 6, 10)
_KNOTS = 10


def guild_labels(profiles: np.ndarray) -> tuple[str, ...]:
    """Take the two largest positive WUBRG pips, folding mono/colorless decks."""
    pips = profiles[:, :COLOR_DIM]
    top = np.argsort(-pips, axis=1, kind="stable")[:, :2]
    pairs = [
        frozenset(_COLORS[i] for i in row if pips[j, i] > 0)
        for j, row in enumerate(top)
    ]
    counts = Counter(_GUILDS[pair] for pair in pairs if len(pair) == 2)
    labels = _GUILDS | {
        pair: min(
            (guild for colors, guild in _GUILDS.items() if pair <= colors),
            key=lambda guild: (-counts[guild], guild),
        )
        for pair in set(pairs)
        if len(pair) < 2
    }
    return tuple(labels[pair] for pair in pairs)


def order_guilds(
    profiles_by_set: Mapping[str, np.ndarray],
    labels_by_set: Mapping[str, Sequence[str]],
) -> tuple[str, ...]:
    """Start with the largest mean share, then follow single-link centroid distance."""
    shares: Counter[str] = Counter()
    centroids: dict[str, list[np.ndarray]] = {}
    for population, profiles in profiles_by_set.items():
        labels = np.asarray(labels_by_set[population])
        scaled = np.concatenate(
            (profiles[:, :COLOR_DIM] / 0.2, profiles[:, MACRO_START:] / MACRO_SCALES),
            axis=1,
        )
        for guild, count in Counter(labels_by_set[population]).items():
            shares[guild] += count / len(profiles)
            centroids.setdefault(guild, []).append(scaled[labels == guild].mean(axis=0))
    centers = {guild: np.mean(rows, axis=0) for guild, rows in centroids.items()}
    remaining = set(centers)
    order: list[str] = []
    while remaining:
        nearest = min(
            remaining,
            key=lambda guild: (
                min(
                    (
                        np.linalg.norm(centers[guild] - centers[active])
                        for active in order
                    ),
                    default=0.0,
                ),
                -shares[guild],
                guild,
            ),
        )
        order.append(nearest)
        remaining.remove(nearest)
    return tuple(order)


@dataclass(frozen=True, slots=True)
class GuildGroup:
    population: str
    depth: int
    members: tuple[int, ...]

    @property
    def name(self) -> str:
        suffix = "all" if self.depth == _DEPTHS[-1] else f"k{self.depth}"
        return f"{self.population}-{suffix}"


@dataclass(frozen=True, slots=True)
class GuildCurriculum:
    guild_order: tuple[str, ...]
    cell_counts: dict[str, dict[str, int]]
    groups: tuple[GuildGroup, ...]
    schedule: DeckSchedule


def build_2x2_curriculum(
    arm: Arm,
    profiles_by_set: Mapping[str, np.ndarray],
    *,
    transitions: int,
    blend_transitions: int | None = None,
) -> GuildCurriculum:
    """Expand over the first half of the horizon, then train on the joint mix."""
    if type(transitions) is not int or transitions < 6:
        raise ValueError("transitions must be an integer of at least 6")
    horizon = transitions
    window = horizon // 60 if blend_transitions is None else blend_transitions
    if type(window) is not int or not 0 <= window <= horizon // 6:
        raise ValueError("blend_transitions must fit within each stage")
    edges = [i * horizon // 6 for i in range(4)]
    populations = tuple(profiles_by_set)
    if len(populations) != 4:
        raise ValueError("the 2x2 curriculum requires four sets in expansion order")
    labels = {
        population: guild_labels(rows) for population, rows in profiles_by_set.items()
    }
    order = order_guilds(profiles_by_set, labels)
    set_ramp = arm in ("expand-set", "expand-piecewise")
    guild_ramp = arm in ("expand-archetype", "expand-piecewise")

    # A group key is exactly one set and one allowed prefix of the guild order.
    type GroupKey = tuple[str, int]

    def target(
        set_stage: int, guild_stage: int, fraction: float = 1.0
    ) -> dict[GroupKey, float]:
        active = populations[: set_stage + 1] if set_ramp else populations
        depth = _DEPTHS[guild_stage if guild_ramp else -1]
        return {(population, depth): fraction / len(active) for population in active}

    def joint_target(stage: int, alpha: float) -> dict[GroupKey, float]:
        # Blending the joint endpoints directly would correlate the two ramps.
        ramp = ((stage - 1, 1 - alpha), (stage, alpha))
        weights: Counter[GroupKey] = Counter()
        for (set_stage, set_share), (guild_stage, guild_share) in product(
            ramp, repeat=2
        ):
            weights.update(target(set_stage, guild_stage, set_share * guild_share))
        return dict(weights)

    steps = min(_KNOTS, window)
    knots = [i * window // steps for i in range(1, steps)]
    entries: list[tuple[str, int | None, int, dict[GroupKey, float]]] = []
    first_stage = 0 if set_ramp or guild_ramp else 3
    for stage in range(first_stage, 4):
        name = "joint" if stage == 3 else f"s{stage + 1}"
        length = None if stage == 3 else edges[stage + 1] - edges[stage]
        blend = window if stage > first_stage else 0
        if stage and arm == "expand-piecewise":
            previous = 0
            for step, elapsed in enumerate(knots, start=1):
                span = elapsed - previous
                # Use actual positions when the intervals divide unevenly.
                weights = joint_target(stage, elapsed / window)
                entries.append((f"{name}-blend-{step}", span, span, weights))
                previous = elapsed
            if length is not None:
                length -= previous
            blend = window - previous
        entries.append((name, length, blend, target(stage, stage)))

    keys = tuple(dict.fromkeys(key for *_, weights in entries for key in weights))
    ranks = {guild: i for i, guild in enumerate(order)}
    groups = tuple(
        GuildGroup(
            population,
            depth,
            tuple(
                i for i, guild in enumerate(labels[population]) if ranks[guild] < depth
            ),
        )
        for population, depth in keys
    )
    for group in groups:
        if not group.members:
            raise ValueError(f"empty curriculum group {group.name}")
    stages = []
    for name, length, blend, weights in entries:
        target_weights = tuple(weights.get(key, 0.0) for key in keys)
        stage_config = DeckStage(
            name=name,
            weights=target_weights,
            transitions=length,
            blend_transitions=blend,
        )
        stages.append(stage_config)
    return GuildCurriculum(
        guild_order=order,
        cell_counts={
            population: dict(Counter(rows)) for population, rows in labels.items()
        },
        groups=groups,
        schedule=DeckSchedule(
            groups=tuple(group.name for group in groups), stages=tuple(stages)
        ),
    )


@dataclass(frozen=True, slots=True)
class ArchetypeCell:
    """One `(set, guild, macro-archetype)` deck group inside a set family."""

    population: str
    guild: str
    archetype: MacroArchetype
    family: int
    members: tuple[int, ...]
    mean_mv: float

    @property
    def name(self) -> str:
        return f"{self.population}-{self.guild}-{self.archetype}"


@dataclass(frozen=True, slots=True)
class ArchetypeCells:
    """Adaptive Set x Color-Pair x Macro-Archetype partition with family IDs."""

    populations: tuple[str, ...]
    cells: tuple[ArchetypeCell, ...]
    # Natural uniform-9set weights: (1 / num_sets) * (|cell| / |set|).
    proportional_weights: tuple[float, ...]
    # Exploration floor weights: (1 / num_sets) * (1 / num_cells_in_set).
    balanced_weights: tuple[float, ...]

    @property
    def group_names(self) -> tuple[str, ...]:
        return tuple(cell.name for cell in self.cells)

    @property
    def group_families(self) -> tuple[int, ...]:
        return tuple(cell.family for cell in self.cells)

    def schedule(
        self,
        *,
        weights: Sequence[float] | None = None,
        same_group_prob: float = 0.0,
        same_family_prob: float = 1.0,
        stage_name: str = "archetypes",
    ) -> DeckSchedule:
        initial = tuple(
            self.proportional_weights if weights is None else map(float, weights)
        )
        return DeckSchedule(
            groups=self.group_names,
            stages=(DeckStage(name=stage_name, weights=initial),),
            same_group_prob=same_group_prob,
            group_families=self.group_families,
            same_family_prob=same_family_prob,
        )


def average_mana_value(profiles: np.ndarray) -> np.ndarray:
    """Expected nonland mana value proxy from `deck_stats.summarize` rows."""
    return profiles[:, _MV_START : _MV_START + len(_MV_WEIGHTS)] @ _MV_WEIGHTS


def build_archetype_cells(
    profiles_by_set: Mapping[str, np.ndarray],
    *,
    split_threshold: int = 150,
) -> ArchetypeCells:
    """Partition each `(set, guild)` into fast/aggro vs slow/midrange-control when `n >= split_threshold`."""
    if split_threshold < 2:
        raise ValueError("split_threshold must be at least 2")
    populations = tuple(profiles_by_set)
    if not populations:
        raise ValueError("profiles_by_set must be nonempty")
    cells: list[ArchetypeCell] = []
    cells_per_set: list[int] = []
    set_sizes: list[int] = []
    for family, population in enumerate(populations):
        profiles = profiles_by_set[population]
        if len(profiles) == 0:
            raise ValueError(f"empty deck profiles for {population}")
        guilds = guild_labels(profiles)
        mvs = average_mana_value(profiles)
        by_guild: dict[str, list[int]] = {}
        for index, guild in enumerate(guilds):
            by_guild.setdefault(guild, []).append(index)
        set_cell_count = 0
        for guild in sorted(by_guild):
            members = by_guild[guild]
            if len(members) >= split_threshold:
                order = np.argsort(
                    np.asarray([mvs[i] for i in members], dtype=np.float64),
                    kind="stable",
                )
                ordered = [members[int(pos)] for pos in order]
                mid = len(ordered) // 2
                for label, chunk in (("fast", ordered[:mid]), ("slow", ordered[mid:])):
                    cells.append(
                        ArchetypeCell(
                            population=population,
                            guild=guild,
                            archetype=label,
                            family=family,
                            members=tuple(chunk),
                            mean_mv=float(np.mean([mvs[i] for i in chunk])),
                        )
                    )
                    set_cell_count += 1
            else:
                cells.append(
                    ArchetypeCell(
                        population=population,
                        guild=guild,
                        archetype="all",
                        family=family,
                        members=tuple(members),
                        mean_mv=float(np.mean([mvs[i] for i in members])),
                    )
                )
                set_cell_count += 1
        cells_per_set.append(set_cell_count)
        set_sizes.append(len(profiles))
    num_sets = len(populations)
    proportional = tuple(
        (1.0 / num_sets) * (len(cell.members) / set_sizes[cell.family])
        for cell in cells
    )
    balanced = tuple(
        (1.0 / num_sets) * (1.0 / cells_per_set[cell.family]) for cell in cells
    )
    return ArchetypeCells(
        populations=populations,
        cells=tuple(cells),
        proportional_weights=proportional,
        balanced_weights=balanced,
    )
