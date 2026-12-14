"""The 17Lands trophy pool corpus and Limited format of each complete set.

`read_population_pools` returns a whole frozen split with stable positions.
`playable_population_pools` keeps the pools the installed engine supports, so
its positions move when cards are authored: only a pool's `id` names the same
pool across worlds. Deal seeds belong to the experiment that schedules deals.
"""

from functools import cache
import os
from pathlib import Path

from etude.spec import Input

from manabot.data import ROOT as ROOT, DataManifest, load_manifest
from manabot.pools import (
    LEGACY_POOL_PATHS as LEGACY_POOL_PATHS,
    POPULATIONS as POPULATIONS,
    Pool,
    PoolSplit,
    Population as Population,
    corpus_relpath as corpus_relpath,
    read_pools as read_pools,
)
import managym


def pool_input_name(population: Population) -> str:
    if population not in POPULATIONS:
        raise KeyError(population)
    return "pools.json" if population == "TLA" else f"{population.lower()}_pools.json"


def corpus_input(
    population: Population, *, manifest: DataManifest | None = None
) -> Input:
    path = corpus_relpath(population)
    if manifest is None:
        manifest = load_manifest()
    entry = manifest.files[path]
    return Input(
        name=pool_input_name(population),
        key=f"sha256/{entry.sha256}",
        sha256=entry.sha256,
        size_bytes=entry.bytes,
        uri=(ROOT / path).as_uri(),
    )


def corpus_path(population: Population) -> Path:
    directory = os.environ.get("ETUDE_INPUTS_DIR")
    if directory:
        return Path(directory) / pool_input_name(population)
    return ROOT / corpus_relpath(population)


def limited_format(population: Population) -> managym.format.Limited:
    if population not in POPULATIONS:
        raise KeyError(population)
    return managym.format.Limited.of_boosters([population.lower()])


def read_population_pools(population: Population, split: PoolSplit) -> tuple[Pool, ...]:
    return read_pools(corpus_path(population), corpus_input(population).sha256, split)


def playable_population_pools(
    population: Population, split: PoolSplit
) -> tuple[Pool, ...]:
    return read_playable_pools(
        corpus_path(population), corpus_input(population).sha256, split
    )


def unsupported_pool_cards(pool: Pool) -> list[str]:
    return managym.unsupported_cards([*pool.cards, *pool.human_build])


@cache
def read_playable_pools(
    path: Path, expected_sha256: str, split: PoolSplit
) -> tuple[Pool, ...]:
    return tuple(
        pool
        for pool in read_pools(path, expected_sha256, split)
        if not unsupported_pool_cards(pool)
    )


def deck(pool: Pool) -> managym.Deck:
    side = {
        name: n - pool.human_build.get(name, 0)
        for name, n in pool.cards.items()
        if n > pool.human_build.get(name, 0)
    }
    return managym.Deck(pool.human_build, side)
