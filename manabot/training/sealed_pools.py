"""Seeded six-pack Sealed deals and Stage C search under an injected referee."""

from collections.abc import Callable, Sequence
from dataclasses import dataclass
from functools import cache

import numpy as np

from manabot.pools import Pool, Population
from manabot.training.deck_build_env import (
    TARGET_DECK_SIZE,
    DeckSpec,
    PoolBuildInfo,
    allocate_pip_aligned_basics,
    catalog_card_rules_facts,
    deck_spec_to_deck,
    pool_to_counts,
    rank_pool_two_color_cores,
    sample_two_color_core_deck,
)
import managym
from managym.format import BoosterCollation, Limited

TRAIN_SETS: tuple[Population, ...] = ("FIN", "SPM", "SOS", "HOB", "TMT")
EVAL_SETS: tuple[Population, ...] = ("TLA", "FDN", "DFT")
EXTENDED_EVAL_SETS: tuple[Population, ...] = (*EVAL_SETS, "EOE", "TDM")


@cache
def _sealed_format(code: str) -> tuple[BoosterCollation, Limited]:
    if code not in (*TRAIN_SETS, *EXTENDED_EVAL_SETS):
        raise ValueError(f"unsupported Sealed set: {code}")
    return BoosterCollation.of_set(code.lower(), arena=False), Limited.of_boosters(
        [code.lower()]
    )


def deal_sealed_pool(set_code: str, seed: int) -> Pool:
    """Validate the full paper deal before moving basics to the unlimited station."""
    code = set_code.upper()
    collation, limited = _sealed_format(code)
    raw = collation.open_sealed(seed=seed, packs=6)
    if sum(raw.cards.values()) != 84:
        raise ValueError(f"{code} seed {seed}: expected 84 cards in six boosters")
    limited.build(raw)
    return Pool(
        id=f"sealed-{code}-{seed}",
        cards=pool_to_counts(raw),
        human_build={},
        split="train" if code in TRAIN_SETS else "held_out",
    )


def deal_sealed_pools(set_code: str, *, seed: int, count: int) -> tuple[Pool, ...]:
    """Replay a contiguous range of deal seeds, independent of search RNG."""
    if count < 1:
        raise ValueError("count must be positive")
    return tuple(deal_sealed_pool(set_code, seed + i) for i in range(count))


# One finite seat-zero payoff per game, in request order. Paired differences
# work for both signed game outcomes and win points with draws worth half.
BatchPlayFn = Callable[
    [Sequence[tuple[managym.Deck, managym.Deck, int]]], Sequence[float] | np.ndarray
]


@dataclass(frozen=True)
class SealedOracleConfig:
    refinement_rounds: int = 2
    playoff_seeds: int = 4
    deals_per_edge: int = 4

    def __post_init__(self) -> None:
        if (
            self.refinement_rounds < 0
            or self.playoff_seeds < 1
            or self.deals_per_edge < 1
        ):
            raise ValueError("invalid Sealed oracle round counts")


def _core_candidates(info: PoolBuildInfo, rng: np.random.Generator) -> list[DeckSpec]:
    """Cover eight deep pairs, then try one small splash per pair with real fixing."""
    cores = [
        (rank, pair, depth)
        for rank, (pair, depth) in enumerate(rank_pool_two_color_cores(info)[:8])
        if depth >= 22
    ]
    if not cores:
        raise ValueError(f"{info.pool_id}: no two-color core with 22 spells")
    _, by_id = catalog_card_rules_facts()
    facts = [by_id[cid] for cid in info.nonbasic_def_ids]
    candidates: list[DeckSpec] = []
    for rank, _, depth in cores:
        core = sample_two_color_core_deck(
            info,
            rng,
            core_rank=rank,
            allow_splash=False,
            total_lands=max(17, TARGET_DECK_SIZE - depth),
        )
        candidates.append(core)
    for (_, pair, _), core in zip(cores, candidates.copy(), strict=True):
        allowed = frozenset(pair)
        # A single off-color pip and a dual already in the deck keep this a splash.
        fixing = {
            c
            for f, n in zip(facts, core.nonbasic_counts, strict=True)
            if n and f.is_land and any(f.produced_colors[p] for p in pair)
            for c in range(5)
            if c not in allowed and f.produced_colors[c]
        }
        options = [
            (i, c)
            for i, f in enumerate(facts)
            if not f.is_land and f.off_color_pips(allowed) == 1
            for c in sorted(fixing)
            if f.castable_in(allowed | {c})
        ]
        if options:
            add, splash = options[int(rng.integers(len(options)))]
            nb = list(core.nonbasic_counts)
            remove = [i for i, n in enumerate(nb) if n and not facts[i].is_land]
            nb[int(rng.choice(remove))] -= 1
            nb[add] += 1
            basics = allocate_pip_aligned_basics(
                info,
                nb,
                core.num_basics,
                allowed_colors=allowed | {splash},
                splash_color=splash,
            )
            candidates.append(DeckSpec(tuple(nb), basics))
        if len(candidates) >= 12:
            break
    for i in range(12 - len(candidates)):
        rank, _, depth = cores[i % len(cores)]
        candidates.append(
            sample_two_color_core_deck(
                info,
                rng,
                core_rank=rank,
                allow_splash=False,
                low_curve_bias=True,
                total_lands=max(16 + i % 3, TARGET_DECK_SIZE - depth),
            )
        )
    return candidates


def _neighbors(
    info: PoolBuildInfo, elite: DeckSpec, rng: np.random.Generator
) -> list[DeckSpec]:
    """Retain fixing and change only castable spells or the number of basics."""
    _, by_id = catalog_card_rules_facts()
    facts = [by_id[cid] for cid in info.nonbasic_def_ids]
    colors = frozenset(i for i, n in enumerate(elite.basic_counts) if n)
    spells = [
        i
        for i, n in enumerate(elite.nonbasic_counts)
        if not facts[i].is_land
        for _ in range(n)
    ]
    side = [
        i
        for i, (n, cap) in enumerate(
            zip(elite.nonbasic_counts, info.nonbasic_caps, strict=True)
        )
        if not facts[i].is_land and facts[i].castable_in(colors)
        for _ in range(cap - n)
    ]
    lands = TARGET_DECK_SIZE - len(spells)
    variants = [elite]
    changes = [(1, 1), (2, 2)] + [
        (max(0, t - lands), max(0, lands - t)) for t in (16, 17, 18) if t != lands
    ]
    for cut, add in changes:
        if cut > len(spells) or add > len(side):
            continue
        nb = list(elite.nonbasic_counts)
        for i in rng.choice(spells, size=cut, replace=False):
            nb[i] -= 1
        for i in rng.choice(side, size=add, replace=False):
            nb[i] += 1
        basics = allocate_pip_aligned_basics(
            info, nb, TARGET_DECK_SIZE - sum(nb), allowed_colors=colors
        )
        variants.append(DeckSpec(tuple(nb), basics))
    return list(dict.fromkeys(variants))


def run_sealed_stage_c_oracle(
    info: PoolBuildInfo,
    play_batch: BatchPlayFn,
    *,
    seed: int,
    config: SealedOracleConfig = SealedOracleConfig(),
) -> DeckSpec:
    """Halve a core tournament to two elites, refine against each other, then play off."""
    rng = np.random.default_rng(seed)

    @cache
    def deck(spec: DeckSpec) -> managym.Deck:
        return deck_spec_to_deck(info, spec, verify=True)

    def paired_scores(
        pairs: Sequence[tuple[DeckSpec, DeckSpec]], repeats: int
    ) -> np.ndarray:
        games = []
        for _ in range(repeats):
            deal = int(rng.integers(1, 2**31 - 1))
            for a, b in pairs:
                games.extend(((deck(a), deck(b), deal), (deck(b), deck(a), deal)))
        scores = np.asarray(play_batch(games), dtype=np.float64)
        if scores.shape != (len(games),) or not np.isfinite(scores).all():
            raise ValueError("expected one finite score per Sealed oracle game")
        crossed = scores.reshape(repeats, len(pairs), 2)
        return (crossed[:, :, 0] - crossed[:, :, 1]).mean(axis=0)

    candidates = _core_candidates(info, rng)
    while len(candidates) > 2:
        # A shuffled ring gives everyone two opponents even at the 3 -> 2 cut.
        rng.shuffle(candidates)
        edges = list(zip(candidates, candidates[1:] + candidates[:1], strict=True))
        wins = paired_scores(edges, config.deals_per_edge)
        totals = wins - np.roll(wins, 1)
        order = np.argsort(-totals, kind="stable")
        candidates = [candidates[i] for i in order[: (len(candidates) + 1) // 2]]

    a, b = candidates
    for _ in range(config.refinement_rounds):
        left, right = _neighbors(info, a, rng), _neighbors(info, b, rng)
        scores = paired_scores(
            [(s, b) for s in left] + [(s, a) for s in right], config.deals_per_edge
        )
        a = left[int(scores[: len(left)].argmax())]
        b = right[int(scores[len(left) :].argmax())]
    return a if paired_scores([(a, b)], config.playoff_seeds)[0] >= 0 else b
