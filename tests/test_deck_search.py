"""Tests for zero-human-data search-based Limited deckbuilder and experiment."""

from __future__ import annotations

from collections.abc import Sequence
from pathlib import Path
import subprocess
import sys

import numpy as np
import pytest

from experiments import search_deckbuilder_ceiling as exp
from manabot.eval.deck_search import (
    WUBRG_BASICS,
    DeckSearchConfig,
    SearchGameBatchResult,
    SearchGameRequest,
    allocate_basics,
    build_stage_a_decks,
    catalog_deck_info,
    compute_deck_diagnostics,
    generate_color_core_candidates,
    generate_local_neighbors,
    run_stage_b_search,
    run_stage_c_search,
    run_stage_d_search,
    value_rank_correlation,
    verify_limited_deck,
)
from manabot.pools import Pool

REPO_ROOT = Path(__file__).resolve().parents[1]


def _make_synthetic_pool(pool_id: str = "synth-pool-1", *, seed: int = 11) -> Pool:
    """Build a realistic 41-card multi-color Limited pool with fixing lands offline."""
    rng = np.random.default_rng(seed)
    info, _ = catalog_deck_info()

    by_color: dict[int, list[str]] = {c: [] for c in range(5)}
    fixing_lands: list[str] = []
    for name, card in sorted(info.items()):
        if card.is_basic:
            continue
        if card.is_land:
            if card.is_fixing and card.produced_colors[0] and card.produced_colors[2]:
                fixing_lands.append(name)
        elif len(card.required_colors) == 1 and not card.hybrid_groups:
            c = next(iter(card.required_colors))
            by_color[c].append(name)

    assert len(by_color[0]) >= 16 and len(by_color[1]) >= 16
    assert len(by_color[2]) >= 8 and len(by_color[3]) >= 5

    cards: dict[str, int] = {}
    # Deep W/U core (14 W + 14 U = 28 castable), plus 6 B splashable + 4 R + 2 W/B fixing lands.
    for c, count in ((0, 14), (1, 14), (2, 6), (3, 4)):
        picks = rng.choice(by_color[c], size=count, replace=False).tolist()
        for name in picks:
            cards[name] = 1
    for name in fixing_lands[:2]:
        cards[name] = 1

    # Deliberately nonsensical human_build (distinct from optimal) to prove search never reads it.
    nonlands = [n for n in cards if not info[n].is_land]
    human_build = {n: 1 for n in nonlands[:23]}
    human_build["Plains"] = 9
    human_build["Island"] = 8
    return Pool(id=pool_id, cards=cards, human_build=human_build, split="held_out")


def test_deck_search_imports_without_torch_or_mlx() -> None:
    probe = (
        "import sys; import manabot.eval.deck_search; "
        "assert 'torch' not in sys.modules and 'mlx' not in sys.modules; "
        "assert not hasattr(manabot.eval.deck_search, '__all__')"
    )
    subprocess.run([sys.executable, "-c", probe], cwd=REPO_ROOT, check=True)


def test_verify_limited_deck_enforces_exact_40_and_pool_bounds() -> None:
    pool = _make_synthetic_pool()
    (stage_a,) = build_stage_a_decks([pool], seed_base=42)
    deck = stage_a.to_deck(pool.cards, verify=True)
    assert sum(deck.main.values()) == 40

    # Reject 39-card deck.
    short = dict(deck.main)
    first_basic = next(b for b in WUBRG_BASICS if short.get(b, 0) > 1)
    short[first_basic] -= 1
    with pytest.raises(ValueError, match="expected 40-card deck"):
        verify_limited_deck(pool.cards, short, require_exact_40=True)

    # Reject exceeding pool copies.
    nonbasic = next(n for n in deck.main if n not in WUBRG_BASICS)
    over = dict(deck.main)
    over[nonbasic] += 1
    over[first_basic] -= 1
    with pytest.raises(ValueError):
        verify_limited_deck(pool.cards, over, require_exact_40=True)


def test_stage_a_ignores_human_build_and_stays_two_color() -> None:
    pool = _make_synthetic_pool()
    # Mutate human_build to another legal subset; Stage A must be byte-identical.
    alt_pool = pool.model_copy(update={"human_build": {"Plains": 40}})
    (a1,) = build_stage_a_decks([pool], seed_base=101)
    (a2,) = build_stage_a_decks([alt_pool], seed_base=101)
    assert a1 == a2
    diag = compute_deck_diagnostics([a1.to_deck(pool.cards, verify=True)])
    assert diag["stop_at_40_rate"] == 1.0
    assert diag["mean_land_count"] == 17.0
    assert diag["mean_spell_colors"] <= 2.0


def test_stage_b_candidates_include_splash_when_fixing_exists() -> None:
    pool = _make_synthetic_pool(seed=17)
    cands = generate_color_core_candidates(pool, max_candidates=12, seed=7)
    assert 4 <= len(cands) <= 12
    assert len({c.signature for c in cands}) == len(cands)
    assert any(c.splash_color is not None for c in cands)
    for cand in cands:
        deck = cand.to_deck(pool.cards, verify=True)
        assert sum(deck.main.values()) == 40


def test_allocate_basics_covers_splash_and_sums_to_budget() -> None:
    pool = _make_synthetic_pool(seed=23)
    info, _ = catalog_deck_info()
    spells: dict[str, int] = {}
    for name in pool.cards:
        if not info[name].is_land and len(spells) < 23:
            spells[name] = 1
    nb_lands = {n: 1 for n in pool.cards if info[n].is_land}
    basics = allocate_basics(spells, nb_lands, total_lands=17, splash_color=2)
    assert sum(basics.values()) + sum(nb_lands.values()) == 17


def test_allocate_basics_never_adds_off_color_basic_for_hybrid_spell() -> None:
    info, _ = catalog_deck_info()
    hybrid = next(
        (
            c
            for c in info.values()
            if not c.is_land and c.hybrid_groups and not c.required_colors
        ),
        None,
    )
    if hybrid is None:
        pytest.skip("no pure hybrid card in catalog")
    c0, c1 = sorted(hybrid.hybrid_groups[0])[:2]
    other = next(c for c in range(5) if c not in (c0, c1))
    basics = allocate_basics(
        {hybrid.name: 4},
        {},
        total_lands=17,
        allowed_colors=frozenset((c0, other)),
    )
    assert WUBRG_BASICS[c1] not in basics
    assert sum(basics.values()) == 17


def test_local_neighbors_cover_land_grid_and_swaps() -> None:
    pool = _make_synthetic_pool(seed=29)
    (parent,) = build_stage_a_decks([pool], seed_base=31)
    rng = np.random.default_rng(99)
    neighbors = generate_local_neighbors(
        pool,
        parent,
        count=8,
        include_land_grid=True,
        allow_two_card_swap=True,
        rng=rng,
        tag_prefix="test",
    )
    assert len(neighbors) >= 6
    land_counts = {n.total_lands for n in neighbors}
    assert 16 in land_counts and 18 in land_counts
    for n in neighbors:
        assert n.signature != parent.signature
        deck = n.to_deck(pool.cards, verify=True)
        assert sum(deck.main.values()) == 40


def test_stages_b_c_d_select_stronger_planted_cards_and_use_value_tail() -> None:
    pools = [_make_synthetic_pool(f"p-{i}", seed=40 + i) for i in range(2)]
    info, _ = catalog_deck_info()

    # Deterministic synthetic card power table (known only to the mock game scorer).
    power: dict[str, float] = {}
    for idx, name in enumerate(sorted(info)):
        if info[name].is_land:
            power[name] = 0.0
        else:
            power[name] = float((idx * 17) % 100) / 100.0

    def _deck_strength(main: dict[str, int]) -> float:
        lands = sum(cnt for n, cnt in main.items() if info[n].is_land)
        # Prefer 16 lands slightly so Stage C land search has a clear gradient.
        land_bonus = -0.3 * abs(lands - 16)
        spell_power = sum(
            power[n] * cnt for n, cnt in main.items() if not info[n].is_land
        )
        return spell_power + land_bonus

    calls: list[tuple[int, bool]] = []

    def mock_scorer(
        requests: Sequence[SearchGameRequest],
        max_steps: int,
        use_value_tail: bool,
    ) -> SearchGameBatchResult:
        calls.append((max_steps, use_value_tail))
        scores: list[float] = []
        for req in requests:
            sa = _deck_strength(req.deck_a.main)
            sb = _deck_strength(req.deck_b.main)
            diff = sa - sb
            if use_value_tail:
                # Smooth value probability correlated with true strength.
                prob = float(1.0 / (1.0 + np.exp(-0.8 * diff)))
                scores.append(prob)
            else:
                scores.append(1.0 if diff > 0 else (0.0 if diff < 0 else 0.5))
        return SearchGameBatchResult(
            scores_a=tuple(scores),
            completed=len(requests),
            failed=0,
            wall_seconds=0.001,
        )

    cfg = DeckSearchConfig(
        max_candidates=8,
        stage_b_r1_opponents=2,
        stage_b_r2_opponents=2,
        stage_b_r3_deals=1,
        stage_c_rounds=2,
        stage_c_elite0_neighbors=(4, 4),
        stage_c_elite1_neighbors=(2, 2),
        stage_c_final_deals=1,
        stage_d_value_steps=16,
        stage_d_r1_opponents=3,
        stage_d_swap_neighbors_e0=4,
        stage_d_swap_neighbors_e1=2,
        stage_d_final_deals=1,
        full_game_max_steps=100,
        streams=32,
        seed=500,
    )

    initial = [
        generate_color_core_candidates(
            p, max_candidates=cfg.max_candidates, seed=600 + i
        )
        for i, p in enumerate(pools)
    ]
    stage_b = run_stage_b_search(pools, mock_scorer, cfg, initial_candidates=initial)
    stage_c = run_stage_c_search(pools, stage_b, mock_scorer, cfg)
    stage_d = run_stage_d_search(pools, mock_scorer, cfg, initial_candidates=initial)

    assert len(stage_b.decks) == 2
    assert len(stage_c.decks) == 2
    assert len(stage_d.decks) == 2
    assert stage_b.full_games > 0 and stage_b.truncated_games == 0
    assert stage_c.full_games > 0 and stage_c.truncated_games == 0
    assert stage_d.truncated_games > 0 and stage_d.full_games > 0
    assert any(use_v and steps == 16 for steps, use_v in calls)

    # Stage C must never regress below Stage B on the deterministic planted objective.
    for b_deck, c_deck in zip(stage_b.decks, stage_c.decks, strict=True):
        assert (
            _deck_strength(c_deck.main_dict) >= _deck_strength(b_deck.main_dict) - 1e-9
        )

    corr = value_rank_correlation(stage_b.candidate_scores, stage_d.candidate_scores)
    assert corr["pools_compared"] == 2.0
    assert corr["mean_spearman"] > 0.3


def test_experiment_interface_is_well_formed() -> None:
    assert exp.training_jobs() == []
    rep = exp.report()
    assert rep.tier == "experiment"
    assert "zero-human-data" in rep.tags
    assert "MSH" not in exp.EVAL_SETS
