"""Stage 2.4 Sealed dealing, search and multi-mode distillation."""

from collections import Counter
from collections.abc import Sequence

import numpy as np
import pytest

from manabot.training.deck_build_env import (
    BASIC_SET,
    DeckSpec,
    PoolBuildInfo,
    deck_spec_to_deck,
    mode_diversity_metrics,
    nonbasic_jaccard_distance,
    pool_to_counts,
    sample_two_color_core_deck,
)
from manabot.training.sealed_pools import (
    EVAL_SETS,
    EXTENDED_EVAL_SETS,
    TRAIN_SETS,
    deal_sealed_pool,
    deal_sealed_pools,
    run_sealed_stage_c_oracle,
)
import managym
from managym.format import BoosterCollation, Limited


@pytest.mark.parametrize("code", (*TRAIN_SETS, *EXTENDED_EVAL_SETS))
def test_six_paper_boosters_and_no_human_data(code: str) -> None:
    first, second = deal_sealed_pools(code, count=2, seed=71)
    packs = BoosterCollation.of_set(code.lower(), arena=False).open_packs(71, 6)
    cards = Counter()
    for pack in packs:
        cards.update(pack.cards)
    assert sum(cards.values()) == 84
    raw = managym.CardPool(dict(cards))
    Limited.of_boosters([code.lower()]).build(raw)
    assert (
        first.cards
        == pool_to_counts(raw)
        == {name: n for name, n in cards.items() if name not in BASIC_SET}
    )
    assert not first.human_build
    assert first.split == ("train" if code in TRAIN_SETS else "held_out")
    assert second == deal_sealed_pool(code.lower(), 72)
    assert first.id != second.id and first.cards != second.cards


def test_only_disjoint_sealed_sets_are_admitted() -> None:
    assert set(TRAIN_SETS) == {"FIN", "SPM", "SOS", "HOB", "TMT"}
    assert set(EVAL_SETS) == {"TLA", "FDN", "DFT"}
    assert set(EXTENDED_EVAL_SETS) == {*EVAL_SETS, "EOE", "TDM"}
    for code in ("msh", "zzz"):
        with pytest.raises(ValueError, match="unsupported Sealed set"):
            deal_sealed_pool(code, 1)


def test_oracle_crosses_seats_halves_and_refines_legal_builds() -> None:
    pool = deal_sealed_pool("FDN", 7)
    info = PoolBuildInfo.from_pool(pool)
    sizes = []
    finalists = []
    limited = Limited.of_boosters(["fdn"])
    raw = managym.CardPool(pool.cards)

    def play(games: Sequence[tuple[managym.Deck, managym.Deck, int]]) -> list[int]:
        sizes.append(len(games))
        finalists.append(games[0][1])
        for (a, b, seed), (x, y, other) in zip(games[::2], games[1::2], strict=True):
            assert seed == other and a is y and b is x
            assert sum(a.main.values()) == sum(b.main.values()) == 40
            assert not limited.issues(a, pool=raw)
            assert not limited.issues(b, pool=raw)
        # Force the second finalist to win regardless of seat.
        return [-1, 1] * (len(games) // 2)

    winner = run_sealed_stage_c_oracle(info, play, seed=11)
    assert sizes[:3] == [24, 12, 6]
    assert len(sizes) == 6 and sizes[-1] == 8
    assert winner.total_cards == 40
    assert deck_spec_to_deck(info, winner).main == finalists[-1].main
    assert winner == run_sealed_stage_c_oracle(info, play, seed=11)
    assert not limited.issues(deck_spec_to_deck(info, winner), pool=raw)
    with pytest.raises(ValueError, match="finite score"):
        run_sealed_stage_c_oracle(info, lambda games: [np.nan] * len(games), seed=11)


def test_diversity_counts_copies_and_ignores_basic_swaps_in_jaccard() -> None:
    a = DeckSpec((2, 1), (18, 19, 0, 0, 0))
    b = DeckSpec((1, 2), (19, 18, 0, 0, 0))
    assert nonbasic_jaccard_distance(a, b) == 0.5
    info = PoolBuildInfo.from_pool(deal_sealed_pool("FIN", 90))
    rng = np.random.default_rng(10)
    first, second = [
        sample_two_color_core_deck(
            info, rng, core_rank=i, total_lands=n, allow_splash=False
        )
        for i, n in ((0, 16), (1, 18))
    ]
    metrics = mode_diversity_metrics(info, [first, first, second])
    assert metrics["unique_deck_ratio"] == pytest.approx(2 / 3)
    assert metrics["land_spread"] == 2
    assert metrics["distinct_primary_pairs"] == 2
    assert metrics["wubrg_tv"] > 0
    assert metrics["pairwise_jaccard_dist"] == pytest.approx(
        2 * nonbasic_jaccard_distance(first, second) / 3
    )


def test_wider_core_sampler_reaches_all_six_pairs() -> None:
    info = PoolBuildInfo.from_pool(deal_sealed_pool("SPM", 99))
    rng = np.random.default_rng(15)
    pairs = {
        tuple(i for i, n in enumerate(spec.basic_counts) if n)
        for spec in (
            sample_two_color_core_deck(info, rng, max_core_rank=6, allow_splash=False)
            for _ in range(64)
        )
    }
    assert len(pairs) == 6
