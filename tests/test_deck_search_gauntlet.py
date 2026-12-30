"""Tests for Stage 2.2C cross-pool zero-human gauntlet + dual-pilot deck search."""

from __future__ import annotations

from collections import Counter
from collections.abc import Sequence
from pathlib import Path
import subprocess
import sys

import numpy as np
import pytest

from experiments import search_deckbuilder_gauntlet as exp
from manabot.eval.deck_search_gauntlet import (
    DEFAULT_LANDS,
    DeckSearchGauntletConfig,
    SearchGameBatchResult,
    SearchGameRequest,
    allocate_basics,
    build_zero_human_gauntlet,
    catalog_deck_info,
    compute_deck_diagnostics,
    generate_v1_core_candidates,
    generate_v1_swap_neighbors,
    pearson_corr,
    rank_two_color_cores,
    run_gauntlet_search,
    run_rank_correlation_diagnostic,
    run_stage_c_v1_baseline,
    select_gauntlet_schedule,
    spearman_corr,
    verify_limited_deck,
)
from manabot.pools import Pool

REPO_ROOT = Path(__file__).resolve().parents[1]


def _make_synthetic_pool(
    pool_id: str,
    *,
    primary_pair: tuple[int, int] = (0, 1),
    split: str = "held_out",
    seed: int = 11,
    extra_lands: Sequence[str] = (),
) -> Pool:
    """Build a legal multi-color Limited pool offline with controlled deepest color pair."""
    rng = np.random.default_rng(seed)
    info, _ = catalog_deck_info()

    by_color_mv: dict[tuple[int, str], list[str]] = {
        (c, bucket): [] for c in range(5) for bucket in ("low", "mid", "high")
    }
    dual_lands: list[str] = []
    for name, card in sorted(info.items()):
        if card.is_basic:
            continue
        if card.is_land:
            if sum(card.unconditional_colors) == 2:
                dual_lands.append(name)
        elif len(card.required_colors) == 1 and not card.hybrid_groups:
            c = next(iter(card.required_colors))
            bucket = (
                "low"
                if card.mana_value <= 2
                else ("mid" if card.mana_value <= 4 else "high")
            )
            by_color_mv[(c, bucket)].append(name)

    cards: dict[str, int] = {}
    other_colors = [c for c in range(5) if c not in primary_pair]
    # Deep primary pair (15 + 15 = 30 castable across low/mid/high) + secondary colors.
    for c in primary_pair:
        for bucket, cnt in (("low", 6), ("mid", 5), ("high", 4)):
            picks = rng.choice(
                by_color_mv[(c, bucket)], size=cnt, replace=False
            ).tolist()
            for name in picks:
                cards[name] = 1
    for c, cnt in ((other_colors[0], 6), (other_colors[1], 4)):
        pool_c = by_color_mv[(c, "low")] + by_color_mv[(c, "mid")]
        picks = rng.choice(pool_c, size=cnt, replace=False).tolist()
        for name in picks:
            cards[name] = 1
    if dual_lands:
        cards[dual_lands[seed % len(dual_lands)]] = 1
    for name in extra_lands:
        if name in info:
            cards[name] = cards.get(name, 0) + 1

    nonlands = [n for n in cards if not info[n].is_land]
    human_build = {n: 1 for n in nonlands[:23]}
    human_build["Plains"] = 9
    human_build["Island"] = 8
    return Pool(id=pool_id, cards=cards, human_build=human_build, split=split)  # type: ignore[arg-type]


def _make_synthetic_train_pools(count: int = 30) -> list[Pool]:
    import itertools

    pairs = list(itertools.combinations(range(5), 2))
    pools: list[Pool] = []
    for i in range(count):
        pair = pairs[i % len(pairs)]
        pools.append(
            _make_synthetic_pool(
                f"train-pool-{i:03d}",
                primary_pair=pair,
                split="train",
                seed=1_000 + i * 17,
            )
        )
    return pools


def test_deck_search_gauntlet_imports_without_torch_or_mlx_and_is_internal() -> None:
    probe = (
        "import sys; import manabot.eval.deck_search_gauntlet as m; "
        "assert 'torch' not in sys.modules and 'mlx' not in sys.modules; "
        "assert not hasattr(m, '__all__')"
    )
    subprocess.run([sys.executable, "-c", probe], cwd=REPO_ROOT, check=True)


def test_mana_parser_fix_handles_chosen_color_filter_mono_and_mdfc_lands() -> None:
    info, _ = catalog_deck_info()

    if "Night Market" in info:
        nm = info["Night Market"]
        assert nm.is_land and nm.is_fixing and nm.is_cycling_land
        assert all(nm.unconditional_colors)

    if "Agna Qel'a" in info:
        aq = info["Agna Qel'a"]
        assert aq.is_land and not aq.is_fixing and aq.is_utility_land
        assert aq.unconditional_colors == (False, True, False, False, False)

    if "Rumble Arena" in info:
        ra = info["Rumble Arena"]
        assert ra.is_land and ra.is_utility_land
        assert not any(ra.unconditional_colors)
        assert all(ra.produced_colors)

    if "Brightclimb Pathway" in info:
        bp = info["Brightclimb Pathway"]
        assert bp.is_land and bp.is_mdfc_land and bp.is_fixing
        assert bp.unconditional_colors[0] and bp.unconditional_colors[2]

    # Balanced basic allocation accounts for mono nonbasic colored sources.
    w_spell = next(
        c.name
        for c in info.values()
        if not c.is_land and c.pips == (1.0, 0.0, 0.0, 0.0, 0.0) and not c.hybrid_groups
    )
    u_spell = next(
        c.name
        for c in info.values()
        if not c.is_land and c.pips == (0.0, 1.0, 0.0, 0.0, 0.0) and not c.hybrid_groups
    )
    if "Agna Qel'a" in info:
        basics = allocate_basics(
            {w_spell: 11, u_spell: 12},
            {"Agna Qel'a": 2},
            total_lands=17,
            allowed_colors=frozenset((0, 1)),
        )
        assert sum(basics.values()) == 15
        assert basics["Plains"] > basics["Island"]
        assert abs(basics["Plains"] - (basics["Island"] + 2)) <= 1


def test_zero_human_gauntlet_is_disjoint_covers_all_10_pairs_and_ignores_human_builds() -> (
    None
):
    train_pools = _make_synthetic_train_pools(30)
    excluded = frozenset({"train-pool-000", "train-pool-001", "held-eval-001"})

    gauntlet = build_zero_human_gauntlet(
        train_pools,
        excluded_pool_ids=excluded,
        gauntlet_size=20,
        seed=590_000,
    )
    assert len(gauntlet) == 20
    pool_ids = {g.pool_id for g in gauntlet}
    assert len(pool_ids) == 20
    assert pool_ids.isdisjoint(excluded)

    # Covers all 10 color pairs (2 decks each) and balanced aggro/low/balanced/value curves.
    pair_counts = Counter(g.color_pair for g in gauntlet)
    assert len(pair_counts) == 10
    assert all(cnt == 2 for cnt in pair_counts.values())
    profile_counts = Counter(g.profile for g in gauntlet)
    assert profile_counts == {
        "aggro16": 5,
        "low17": 5,
        "balanced17": 5,
        "value18": 5,
    }

    # Verify every gauntlet deck is a legal 40-card Limited deck.
    by_id = {p.id: p for p in train_pools}
    for g in gauntlet:
        d = verify_limited_deck(
            by_id[g.pool_id].cards, dict(g.main), require_exact_40=True
        )
        assert sum(d.main.values()) == 40

    # Strict zero-human-data invariance: scrambling every pool's `human_build` must produce
    # byte-identical gauntlet decks.
    scrambled = [
        Pool(
            id=p.id,
            cards=dict(p.cards),
            human_build={"Plains": 40},
            split=p.split,
        )
        for p in train_pools
    ]
    gauntlet_scrambled = build_zero_human_gauntlet(
        scrambled,
        excluded_pool_ids=excluded,
        gauntlet_size=20,
        seed=590_000,
    )
    assert gauntlet_scrambled == gauntlet

    # Rejects any held_out pool accidentally passed into gauntlet construction.
    bad_pool = _make_synthetic_pool("held-bad", split="held_out", seed=42)
    with pytest.raises(ValueError, match="expected 'train'"):
        build_zero_human_gauntlet(
            [*train_pools, bad_pool],
            excluded_pool_ids=frozenset(),
            gauntlet_size=10,
        )


def test_v1_search_space_omits_rejected_v2_land_steps_and_core_anchoring() -> None:
    pool = _make_synthetic_pool(
        "eval-pool-0", primary_pair=(0, 1), split="held_out", seed=23
    )
    cands = generate_v1_core_candidates(pool, max_candidates=12, seed=7)
    assert len(cands) == 12
    assert all(c.total_lands == DEFAULT_LANDS for c in cands)
    assert any(not c.is_rank1_core for c in cands)

    # Local swap neighbors strictly preserve 17 lands (no rejected 16/18-land steps).
    neighbors = generate_v1_swap_neighbors(
        pool,
        cands[0],
        count=6,
        rng=np.random.default_rng(123),
        tag_prefix="test",
    )
    assert neighbors
    for n in neighbors:
        assert n.total_lands == DEFAULT_LANDS
        assert "-landstep-" not in n.tag
        deck = n.to_deck(pool.cards, verify=True)
        assert sum(deck.main.values()) == 40

    # Verify ZERO rank-1 core anchoring / +8 pp switch margin:
    # A non-rank-1 core beating rank-1 by only +0.02 (well below v2's +0.08 bar) must win!
    train_pools = _make_synthetic_train_pools(20)
    gauntlet = build_zero_human_gauntlet(
        train_pools, excluded_pool_ids=frozenset(), gauntlet_size=10, seed=7
    )
    rank1_pair = rank_two_color_cores(pool.cards)[0][0]
    info, _ = catalog_deck_info()

    def _deck_is_rank1(main: dict[str, int]) -> bool:
        allowed = frozenset(rank1_pair)
        return all(info[n].is_land or info[n].castable_in(allowed) for n in main)

    # Scorer gives non-rank-1 decks a slight +0.02 edge (0.52 vs 0.50).
    def _slight_rival_scorer(
        requests: Sequence[SearchGameRequest], max_steps: int, use_value: bool
    ) -> SearchGameBatchResult:
        del max_steps, use_value
        scores = []
        for req in requests:
            a_r1 = _deck_is_rank1(dict(req.deck_a.main))
            b_r1 = _deck_is_rank1(dict(req.deck_b.main))
            if a_r1 == b_r1:
                scores.append(0.50)
            else:
                # Favor non-rank-1 deck slightly (+0.02 over 0.50)
                scores.append(0.49 if a_r1 else 0.51)
        return SearchGameBatchResult(tuple(scores), len(requests), 0, 0.01)

    cfg = DeckSearchGauntletConfig(
        gauntlet_size=10,
        max_candidates=6,
        stage_b_r1_opponents=2,
        stage_b_r1_keep=4,
        stage_b_r2_opponents=2,
        stage_b_r2_keep=2,
        stage_b_r3_opponents=2,
        stage_c_rounds=1,
        stage_c_neighbors=(2,),
        stage_c_round_opponents=2,
        stage_c_final_opponents=2,
        diagnostic_pools_per_set=2,
        diagnostic_opponents=2,
    )
    out = run_gauntlet_search(
        "gauntlet-single-pilot",
        [pool],
        gauntlet,
        (_slight_rival_scorer,),
        cfg,
    )
    assert not out.decks[0].is_rank1_core


def test_gauntlet_dual_pilot_splits_exact_50_50_and_matches_budget() -> None:
    train_pools = _make_synthetic_train_pools(24)
    eval_pools = [
        _make_synthetic_pool(
            f"eval-{i}", primary_pair=(0, 1), split="held_out", seed=50 + i
        )
        for i in range(2)
    ]
    gauntlet = build_zero_human_gauntlet(
        train_pools,
        excluded_pool_ids=frozenset(p.id for p in eval_pools),
        gauntlet_size=20,
        seed=590_000,
    )

    # Full production default config (~164-172 games/pool).
    cfg = DeckSearchGauntletConfig()

    def _const_scorer(val: float):
        def _score(
            requests: Sequence[SearchGameRequest], max_steps: int, use_value: bool
        ) -> SearchGameBatchResult:
            del max_steps, use_value
            return SearchGameBatchResult(
                tuple(val for _ in requests), len(requests), 0, 0.01
            )

        return _score

    shared = [
        generate_v1_core_candidates(
            p, max_candidates=cfg.max_candidates, seed=cfg.seed + i
        )
        for i, p in enumerate(eval_pools)
    ]
    single = run_gauntlet_search(
        "gauntlet-single-pilot",
        eval_pools,
        gauntlet,
        (_const_scorer(0.55),),
        cfg,
        initial_candidates=shared,
    )
    dual = run_gauntlet_search(
        "gauntlet-dual-pilot",
        eval_pools,
        gauntlet,
        (_const_scorer(0.55), _const_scorer(0.45)),
        cfg,
        initial_candidates=shared,
    )

    assert 150.0 <= single.games_per_pool <= 180.0
    assert 150.0 <= dual.games_per_pool <= 180.0
    assert single.pilot_game_counts == (single.full_games,)
    assert len(dual.pilot_game_counts) == 2
    assert dual.pilot_game_counts[0] == dual.pilot_game_counts[1]
    assert sum(dual.pilot_game_counts) == dual.full_games

    # Opponent schedule uses 18 distinct gauntlet decks out of 20 per pool.
    sched = select_gauntlet_schedule(gauntlet, pool_index=0, total_needed=18, seed=123)
    assert len(sched) == 18
    assert len(set(sched)) == 18

    # Odd opponent counts rejected to preserve exact 50/50 dual-pilot invariant.
    with pytest.raises(ValueError, match="must be even"):
        DeckSearchGauntletConfig(stage_b_r1_opponents=3)


def test_rank_correlation_diagnostic_separates_aligned_gauntlet_from_noisy_same_pool() -> (
    None
):
    train_pools = _make_synthetic_train_pools(20)
    eval_pools = [
        _make_synthetic_pool(
            f"diag-{i}",
            primary_pair=(i % 5, (i + 1) % 5),
            split="held_out",
            seed=90 + i,
        )
        for i in range(4)
    ]
    gauntlet = build_zero_human_gauntlet(
        train_pools, excluded_pool_ids=frozenset(), gauntlet_size=10, seed=12
    )
    info, _ = catalog_deck_info()

    # Define a latent deck strength (fraction of low-MV <=2 spells) so gauntlet and human
    # referee both reward true low-curve decks, while same-pool mirrors are inverted/noisy!
    def _strength(main: dict[str, int]) -> float:
        low = sum(
            cnt
            for n, cnt in main.items()
            if not info[n].is_land and info[n].mana_value <= 2
        )
        return low / 23.0

    gauntlet_sigs = {tuple(sorted(g.main)) for g in gauntlet}

    def _mock_scorer(
        requests: Sequence[SearchGameRequest], max_steps: int, use_value: bool
    ) -> SearchGameBatchResult:
        del max_steps, use_value
        scores = []
        for req in requests:
            sig_a = tuple(sorted(req.deck_a.main.items()))
            sig_b = tuple(sorted(req.deck_b.main.items()))
            is_gauntlet = (sig_a in gauntlet_sigs) or (sig_b in gauntlet_sigs)
            sa = _strength(dict(req.deck_a.main))
            sb = _strength(dict(req.deck_b.main))
            if is_gauntlet:
                # Gauntlet tracks true strength closely.
                scores.append(float(np.clip(0.5 + (sa - sb), 0.0, 1.0)))
            else:
                # Same-pool mirrors are anti-correlated / non-transitive.
                scores.append(float(np.clip(0.5 - 0.5 * (sa - sb), 0.0, 1.0)))
        return SearchGameBatchResult(tuple(scores), len(requests), 0, 0.01)

    def _human_ref_scorer(
        requests: Sequence[SearchGameRequest], max_steps: int, use_value: bool
    ) -> SearchGameBatchResult:
        del max_steps, use_value
        scores = []
        for req in requests:
            sa = _strength(dict(req.deck_a.main))
            sb = _strength(dict(req.deck_b.main))
            scores.append(float(np.clip(0.5 + (sa - sb), 0.0, 1.0)))
        return SearchGameBatchResult(tuple(scores), len(requests), 0, 0.01)

    cfg = DeckSearchGauntletConfig(
        gauntlet_size=10,
        max_candidates=6,
        diagnostic_pools_per_set=4,
        diagnostic_opponents=4,
    )
    humans = [
        verify_limited_deck(p.cards, p.human_build, require_exact_40=True)
        for p in eval_pools
    ]
    diag = run_rank_correlation_diagnostic(
        eval_pools,
        humans,
        gauntlet,
        geo_scorer=_mock_scorer,
        flat_scorer=_mock_scorer,
        referee_scorer=_human_ref_scorer,
        config=cfg,
    )
    objs = diag["summary"]["objectives"]
    assert objs["gauntlet_single_geo"]["within_pool_spearman"]["mean"] > 0.8
    assert objs["gauntlet_dual"]["within_pool_spearman"]["mean"] > 0.8
    assert objs["same_pool_geo"]["within_pool_spearman"]["mean"] < -0.5
    assert (
        diag["summary"]["vs_human_split_half_ceiling"]["within_pool_spearman"]["mean"]
        > 0.9
    )
    assert spearman_corr([1.0, 2.0, 3.0], [10.0, 20.0, 30.0]) == pytest.approx(1.0)
    assert pearson_corr([1.0, 1.0, 1.0], [1.0, 2.0, 3.0]) == 0.0


def test_v1_fallback_and_diagnostics_run_cleanly() -> None:
    pool = _make_synthetic_pool(
        "fallback-0", primary_pair=(2, 3), split="held_out", seed=77
    )

    def _flat(
        requests: Sequence[SearchGameRequest], max_steps: int, use_value: bool
    ) -> SearchGameBatchResult:
        del max_steps, use_value
        return SearchGameBatchResult(
            tuple(0.5 for _ in requests), len(requests), 0, 0.01
        )

    out = run_stage_c_v1_baseline(
        [pool],
        _flat,
        max_candidates=6,
        r1_opponents=1,
        r2_opponents=2,
        r3_deals=1,
        c_rounds=1,
        c_neighbors=2,
        c_final_deals=1,
    )
    deck = out.decks[0].to_deck(pool.cards, verify=True)
    diag = compute_deck_diagnostics([deck])
    assert diag["stop_at_40_rate"] == 1.0
    assert diag["mean_land_count"] == 17.0


def test_experiment_declaration_zero_gpu_and_pinned_refs() -> None:
    assert exp.training_jobs() == []
    rep = exp.report()
    assert rep.tier == "experiment"
    assert rep.verdict == "rejected"
    assert (REPO_ROOT / "experiments/reports/search_deckbuilder_gauntlet.md").is_file()

    # All 3 pinned checkpoints are distinct and SHA-256 pinned.
    shas = {
        exp.GEO_FAST_U2500.artifact.sha256,
        exp.FLAT_9SET_U2500.artifact.sha256,
        exp.TLA_PURE_RL_S91002.artifact.sha256,
    }
    assert len(shas) == 3
    for ref in (exp.GEO_FAST_U2500, exp.FLAT_9SET_U2500, exp.TLA_PURE_RL_S91002):
        assert ref.artifact.uri.startswith("r2://manabot/jobs/")
        assert len(ref.artifact.sha256) == 64
