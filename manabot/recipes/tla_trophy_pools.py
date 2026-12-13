"""TLA defaults shared by the standing recipe and frozen experiments."""

from pathlib import Path

from etude.spec import Input

from manabot.pools import Pool, PoolSplit, corpus_relpath, read_pools as read_pools
from manabot.recipes import limited_pools
from manabot.recipes.limited_pools import (
    ROOT as ROOT,
    deck as deck,
    read_playable_pools as read_playable_pools,
    unsupported_pool_cards as unsupported_pool_cards,
)

POOLS = corpus_relpath("TLA")


def corpus_input() -> Input:
    return limited_pools.corpus_input("TLA")


def corpus_path() -> Path:
    return limited_pools.corpus_path("TLA")


def playable(split: PoolSplit) -> tuple[Pool, ...]:
    return limited_pools.playable_population_pools("TLA", split)
