"""Tests for zero-human-data Search Deckbuilder v2 (`manabot.eval.deck_search_v2`)."""

from __future__ import annotations

from collections import Counter
from collections.abc import Sequence
from pathlib import Path
import subprocess
import sys

import numpy as np
import pytest

from experiments import search_deckbuilder_v2 as exp
from manabot.eval.deck_search_v2 import (
    DeckSearchV2Config,
    SearchGameBatchResult,
    SearchGameRequest,
    allocate_basics,
    build_stage_a_decks,
    catalog_deck_info,
    classify_pool_nonbasic_lands,
    compute_deck_diagnostics,
    generate_local_neighbors_v2,
    generate_v2_candidates,
    paired_round_robin_pairs,
    run_stage_b_v2_search,
    run_stage_c_v1_baseline,
    run_stage_c_v2_search,
)
from manabot.pools import Pool

REPO_ROOT = Path(__file__).resolve().parents[1]


def _make_synthetic_pool(
    pool_id: str = "synth-pool-v2",
    *,
    seed: int = 11,
    extra_lands: Sequence[str] = (),
) -> Pool:
    """Build a realistic multi-color Limited pool offline with rich curve + optional utility lands."""
    rng = np.random.default_rng(seed)
    info, _ = catalog_deck_info()

    by_color_mv: dict[tuple[int, str], list[str]] = {
        (c, bucket): [] for c in range(5) for bucket in ("low", "mid", "high")
    }
    wb_fixing: list[str] = []
    for name, card in sorted(info.items()):
        if card.is_basic:
            continue
        if card.is_land:
            if (
                sum(card.unconditional_colors) == 2
                and card.unconditional_colors[0]
                and card.unconditional_colors[2]
            ):
                wb_fixing.append(name)
        elif len(card.required_colors) == 1 and not card.hybrid_groups:
            c = next(iter(card.required_colors))
            bucket = (
                "low"
                if card.mana_value <= 2
                else ("mid" if card.mana_value <= 4 else "high")
            )
            by_color_mv[(c, bucket)].append(name)

    cards: dict[str, int] = {}
    # Deep W/U core with balanced curve (15 W + 15 U = 30 castable across low/mid/high),
    # plus 6 B + 4 R + 2 W/B fixing lands.
    for c in (0, 1):
        for bucket, cnt in (("low", 6), ("mid", 5), ("high", 4)):
            picks = rng.choice(
                by_color_mv[(c, bucket)], size=cnt, replace=False
            ).tolist()
            for name in picks:
                cards[name] = 1
    for c, cnt in ((2, 6), (3, 4)):
        pool_c = by_color_mv[(c, "low")] + by_color_mv[(c, "mid")]
        picks = rng.choice(pool_c, size=cnt, replace=False).tolist()
        for name in picks:
            cards[name] = 1
    for name in wb_fixing[:2]:
        cards[name] = 1
    for name in extra_lands:
        if name in info:
            cards[name] = cards.get(name, 0) + 1

    nonlands = [n for n in cards if not info[n].is_land]
    human_build = {n: 1 for n in nonlands[:23]}
    human_build["Plains"] = 9
    human_build["Island"] = 8
    return Pool(id=pool_id, cards=cards, human_build=human_build, split="held_out")


def test_deck_search_v2_imports_without_torch_or_mlx() -> None:
    probe = (
        "import sys; import manabot.eval.deck_search_v2; "
        "assert 'torch' not in sys.modules and 'mlx' not in sys.modules; "
        "assert not hasattr(manabot.eval.deck_search_v2, '__all__')"
    )
    subprocess.run([sys.executable, "-c", probe], cwd=REPO_ROOT, check=True)


def test_catalog_classifies_chosen_color_mono_utility_and_mdfc_lands() -> None:
    info, _ = catalog_deck_info()

    # Chosen-color cycling land (Night Market) must be recognized as 5-color fixing + cycling.
    if "Night Market" in info:
        nm = info["Night Market"]
        assert nm.is_land and nm.is_fixing and nm.is_cycling_land
        assert all(nm.unconditional_colors)

    # On-color mono utility land (Agna Qel'a -> Blue only).
    if "Agna Qel'a" in info:
        aq = info["Agna Qel'a"]
        assert aq.is_land and not aq.is_fixing and aq.is_utility_land
        assert aq.unconditional_colors == (False, True, False, False, False)

    # Filtered/colorless utility land (Rumble Arena) must NOT claim unconditional 5-color mana.
    if "Rumble Arena" in info:
        ra = info["Rumble Arena"]
        assert ra.is_land and ra.is_utility_land
        assert not any(ra.unconditional_colors)
        assert all(ra.produced_colors)

    # MDFC land//land (Brightclimb Pathway) gets both faces' colors.
    if "Brightclimb Pathway" in info:
        bp = info["Brightclimb Pathway"]
        assert bp.is_land and bp.is_mdfc_land and bp.is_fixing
        assert bp.unconditional_colors[0] and bp.unconditional_colors[2]


def test_allocate_basics_balances_mono_nonbasic_lands_and_conditional_utility() -> None:
    info, _ = catalog_deck_info()
    # Pick 10 pure W spells and 10 pure U spells (equal 50/50 pip demand).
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
    spells = {w_spell: 11, u_spell: 12}

    # With 2 Blue mono-color nonbasic lands, basics must allocate MORE Plains than Islands
    # so total White and Blue sources stay balanced.
    if "Agna Qel'a" in info:
        basics = allocate_basics(
            spells,
            {"Agna Qel'a": 2},
            total_lands=17,
            allowed_colors=frozenset((0, 1)),
        )
        assert sum(basics.values()) == 15
        assert basics["Plains"] > basics["Island"]
        total_w = basics["Plains"]
        total_u = basics["Island"] + 2
        assert abs(total_w - total_u) <= 1


def test_fix2_exposes_mono_and_utility_nonbasic_lands_in_seeding_and_swaps() -> None:
    info, _ = catalog_deck_info()
    extras = [
        name
        for name in (
            "Agna Qel'a",
            "Abandoned Air Temple",
            "Rumble Arena",
            "Night Market",
        )
        if name in info
    ]
    if len(extras) < 2:
        pytest.skip("expected TLA/DFT utility lands not in catalog")

    pool = _make_synthetic_pool(seed=19, extra_lands=extras)
    tiers = classify_pool_nonbasic_lands(pool.cards, frozenset((0, 1)))
    if "Night Market" in info:
        assert "Night Market" in tiers["fixing"]
    if "Agna Qel'a" in info:
        assert "Agna Qel'a" in tiers["mono"]
    if "Rumble Arena" in info:
        assert "Rumble Arena" in tiers["utility"]

    # v2 candidates must include mono/utility lands in seeding (unlike v1).
    cands = generate_v2_candidates(pool, max_candidates=10, seed=7)
    r1_cands = [c for c in cands if c.is_rank1_core]
    assert any(
        any(land in c.main_dict for land in ("Agna Qel'a", "Abandoned Air Temple"))
        for c in r1_cands
    )
    assert any("Rumble Arena" in c.main_dict for c in r1_cands)

    # Local neighbors must generate both nonbasic-add (when sideboard nonbasics exist)
    # and nonbasic-drop mutations.
    parent = next(
        c for c in r1_cands if c.total_lands == 16
    )  # aggro16 omits Rumble Arena
    neighbors = generate_local_neighbors_v2(
        pool,
        parent,
        count=8,
        include_land_step=True,
        include_nonbasic_swaps=True,
        rng=np.random.default_rng(123),
        tag_prefix="test",
    )
    tags = [n.tag for n in neighbors]
    assert any("-nb-add" in t for t in tags), tags
    assert any("-nb-drop" in t for t in tags), tags
    assert any("-landstep-" in t for t in tags), tags
    for n in neighbors:
        deck = n.to_deck(pool.cards, verify=True)
        assert sum(deck.main.values()) == 40


def test_fix3_v2_candidates_cover_16_17_18_lands_and_low_curve() -> None:
    pool = _make_synthetic_pool(seed=23)
    cands = generate_v2_candidates(pool, max_candidates=10, seed=9)
    r1_cands = [c for c in cands if c.is_rank1_core]
    land_counts = {c.total_lands for c in r1_cands}
    assert {16, 17, 18}.issubset(land_counts), land_counts

    aggro = next(c for c in r1_cands if "aggro16" in c.tag)
    value = next(c for c in r1_cands if "value18" in c.tag)
    d_aggro = compute_deck_diagnostics([aggro.to_deck(pool.cards, verify=True)])
    d_value = compute_deck_diagnostics([value.to_deck(pool.cards, verify=True)])
    assert d_aggro["mean_land_count"] == 16.0
    assert d_value["mean_land_count"] == 18.0
    assert d_aggro["mean_low_mv_spells"] > d_value["mean_low_mv_spells"]
    assert d_aggro["mean_high_mv_spells"] < d_value["mean_high_mv_spells"]


def test_paired_round_robin_pairs_is_exact_k_regular_for_10_and_3() -> None:
    pairs = paired_round_robin_pairs(10, 3)
    assert len(pairs) == 15
    deg = Counter[int]()
    for a, b in pairs:
        assert a < b
        deg[a] += 1
        deg[b] += 1
    assert all(deg[i] == 3 for i in range(10)), deg


def test_fix1_rank1_core_anchor_and_margin_prevent_noisy_core_drift() -> None:
    pool = _make_synthetic_pool(seed=31)
    cands = generate_v2_candidates(pool, max_candidates=10, seed=13)
    r1_sigs = {c.signature for c in cands if c.is_rank1_core}

    # Case 1: Rival core only edges out rank-1 by +4 pp (< 8 pp core_switch_margin).
    # Stage B-v2 must anchor rank-1 through R1/R2 and keep rank-1 as winner!
    r1_games_seen: list[int] = []

    def narrow_rival_scorer(
        requests: Sequence[SearchGameRequest],
        max_steps: int,
        use_value_tail: bool,
    ) -> SearchGameBatchResult:
        del max_steps, use_value_tail
        if not r1_games_seen:
            r1_games_seen.append(len(requests))
        scores: list[float] = []
        for req in requests:
            sig_a = tuple(sorted((k, int(v)) for k, v in req.deck_a.main.items()))
            sig_b = tuple(sorted((k, int(v)) for k, v in req.deck_b.main.items()))
            a_r1 = sig_a in r1_sigs
            b_r1 = sig_b in r1_sigs
            if a_r1 == b_r1:
                scores.append(0.5)
            elif not a_r1 and b_r1:
                scores.append(0.53)  # Rival leads by only +3 pp (< 8 pp margin)
            else:
                scores.append(0.47)
        return SearchGameBatchResult(tuple(scores), len(requests), 0, 0.001)

    cfg = DeckSearchV2Config(
        max_candidates=10,
        stage_b_r1_opponents=3,
        stage_b_r1_deals=2,  # 3 * 2 * 2 = 12 games/candidate = 60 games/pool
        core_switch_margin=0.08,
        seed=700,
    )
    out_keep = run_stage_b_v2_search(
        [pool], narrow_rival_scorer, cfg, initial_candidates=[cands]
    )
    # Round 1 must play exact 12 games/candidate (15 pairs * 2 deals * 2 legs = 60 games).
    assert r1_games_seen[0] == 60
    assert out_keep.decks[0].is_rank1_core
    assert out_keep.extra["core_switch_count"] == 0

    # Case 2: Rival core dominates rank-1 by +25 pp (>= 8 pp margin) -> switch allowed,
    # AND best rank-1 is still retained as elite #2.
    def decisive_rival_scorer(
        requests: Sequence[SearchGameRequest],
        max_steps: int,
        use_value_tail: bool,
    ) -> SearchGameBatchResult:
        del max_steps, use_value_tail
        scores: list[float] = []
        for req in requests:
            sig_a = tuple(sorted((k, int(v)) for k, v in req.deck_a.main.items()))
            sig_b = tuple(sorted((k, int(v)) for k, v in req.deck_b.main.items()))
            a_r1 = sig_a in r1_sigs
            b_r1 = sig_b in r1_sigs
            if a_r1 == b_r1:
                scores.append(0.5)
            elif not a_r1 and b_r1:
                scores.append(0.75)
            else:
                scores.append(0.25)
        return SearchGameBatchResult(tuple(scores), len(requests), 0, 0.001)

    out_switch = run_stage_b_v2_search(
        [pool], decisive_rival_scorer, cfg, initial_candidates=[cands]
    )
    assert not out_switch.decks[0].is_rank1_core
    assert out_switch.extra["core_switch_count"] == 1
    assert out_switch.elites[0][1].is_rank1_core


def test_stage_c_v2_improves_over_stage_b_v2_and_beats_stage_a_on_planted_objective() -> (
    None
):
    info, _ = catalog_deck_info()
    extras = [n for n in ("Agna Qel'a", "Rumble Arena") if n in info]
    pools = [
        _make_synthetic_pool(f"p-{i}", seed=40 + i, extra_lands=extras)
        for i in range(2)
    ]

    # Planted objective favoring low-curve 16-land builds + utility nonbasic lands.
    def _strength(main: dict[str, int]) -> float:
        lands = sum(cnt for n, cnt in main.items() if info[n].is_land)
        util_bonus = sum(
            0.8 * cnt
            for n, cnt in main.items()
            if info[n].is_land and not info[n].is_basic
        )
        low_bonus = sum(
            0.35 * cnt
            for n, cnt in main.items()
            if not info[n].is_land and info[n].mana_value <= 2
        )
        high_penalty = sum(
            -0.4 * cnt
            for n, cnt in main.items()
            if not info[n].is_land and info[n].mana_value >= 5
        )
        return util_bonus + low_bonus + high_penalty - 0.5 * abs(lands - 16)

    def mock_scorer(
        requests: Sequence[SearchGameRequest],
        max_steps: int,
        use_value_tail: bool,
    ) -> SearchGameBatchResult:
        del max_steps, use_value_tail
        scores = []
        for req in requests:
            diff = _strength(req.deck_a.main) - _strength(req.deck_b.main)
            scores.append(1.0 if diff > 1e-9 else (0.0 if diff < -1e-9 else 0.5))
        return SearchGameBatchResult(tuple(scores), len(requests), 0, 0.001)

    cfg = DeckSearchV2Config(
        max_candidates=8,
        stage_b_r1_opponents=2,
        stage_b_r1_deals=1,
        stage_b_r1_keep=4,
        stage_b_r2_deals=1,
        stage_b_r3_deals=1,
        stage_c_rounds=2,
        stage_c_elite0_neighbors=(5, 4),
        stage_c_elite1_neighbors=(2, 2),
        stage_c_final_deals=1,
        full_game_max_steps=100,
        streams=32,
        seed=800,
    )

    stage_a = build_stage_a_decks(pools, seed_base=800)
    stage_b = run_stage_b_v2_search(pools, mock_scorer, cfg)
    stage_c = run_stage_c_v2_search(pools, stage_b, mock_scorer, cfg)
    stage_v1 = run_stage_c_v1_baseline(
        pools,
        mock_scorer,
        max_candidates=6,
        r1_opponents=2,
        r2_opponents=2,
        r3_deals=1,
        c_rounds=1,
        c_e0=(3,),
        c_e1=(2,),
        c_final_deals=1,
        seed=800,
    )

    assert len(stage_c.decks) == 2 and len(stage_v1.decks) == 2
    for a_d, b_d, c_d in zip(stage_a, stage_b.decks, stage_c.decks, strict=True):
        assert _strength(c_d.main_dict) >= _strength(b_d.main_dict) - 1e-9
        assert _strength(c_d.main_dict) > _strength(a_d.main_dict)


def test_experiment_v2_interface_is_well_formed() -> None:
    assert exp.training_jobs() == []
    rep = exp.report()
    assert rep.tier == "experiment"
    assert "zero-human-data" in rep.tags
    assert "MSH" not in exp.EVAL_SETS
    assert exp.EVAL_DEAL_SEEDS == {"TLA": 93100, "FDN": 93200, "DFT": 93300}
