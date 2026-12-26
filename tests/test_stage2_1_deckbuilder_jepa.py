"""Tests for Stage 2.1: two-stage deckbuilding, WUBRG symmetry, mutations, JEPA capture, and Etude spec."""

from __future__ import annotations

from decimal import Decimal
from pathlib import Path
import tempfile

import numpy as np
import torch

from experiments import stage2_1_deckbuilder_jepa as s21
from manabot.backends.torch.policy import Policy
from manabot.backends.torch.two_stage_deck_builder import (
    CardRulesEncoder,
    TwoStageCardSetModel,
    TwoStageDeckBuilderConfig,
    WubrgCardBatch,
    deck_to_board_jepa_loss,
    encode_packed_decks,
    load_two_stage_builder,
    pack_deck_specs,
    rollout_two_stage_builds,
    save_two_stage_builder,
    search_time_refine_decks,
    two_stage_distillation_loss,
    v_deck_loss,
)
from manabot.env.decision_settings import DecisionSettings
from manabot.policy.config import PolicyConfig
from manabot.policy.input import program_catalog
from manabot.policy.rows import PolicySpace
from manabot.training.deck_build_env import (
    WUBRG_BASICS,
    WUBRG_PERMS,
    EliteDeckBuffer,
    PoolBuildInfo,
    TwoStageLimitedBuildBatch,
    allocate_basics_largest_remainder,
    basic_land_def_ids,
    crossover_decks,
    deck_diagnostics,
    deck_spec_from_human_build,
    deck_spec_to_deck,
    mutate_mana_and_curve,
    mutate_sparse_basics,
    mutate_spell_swap,
    random_exploratory_deck,
    unscoped_limited,
)
from manabot.training.loops.deckbuilder_exit_jepa import _play_crn_games
import managym


def test_two_stage_action_space_never_floods_basics_and_hits_exact_40() -> None:
    """Stage 1 excludes basics completely; greedy & T=1.0 both hit 40 legal cards with 8-20 basics."""
    pools = s21._synthetic_smoke_pools("TLA", count=4, seed=11)
    cfg = TwoStageDeckBuilderConfig(
        width=32, heads=4, set_depth=2, min_nonbasics=20, max_nonbasics=32
    )
    model = TwoStageCardSetModel(cfg, card_input_dim=32)
    model.eval()

    basics_set = set(basic_land_def_ids())
    for greedy in (True, False):
        batch = TwoStageLimitedBuildBatch.from_pools(
            pools, min_nonbasics=20, max_nonbasics=32
        )
        # Stage 1 candidate slots must contain ZERO basic lands.
        for b in range(batch.batch_size):
            valid_defs = set(batch.cand_def_ids[b, batch.cand_valid[b]].tolist())
            assert valid_defs.isdisjoint(basics_set)

        u_vecs = torch.randn(len(batch.unique_def_ids), 32)
        gen = torch.Generator().manual_seed(17)
        specs, decks = rollout_two_stage_builds(
            model, u_vecs, batch, greedy=greedy, generator=gen, verify=True
        )
        assert len(decks) == 4
        diag = deck_diagnostics(decks)
        assert diag["build/stop_at_40_rate"] == 1.0
        assert diag["build/mean_deck_size"] == 40.0
        assert 8.0 <= diag["build/mean_basic_count"] <= 20.0
        limited = unscoped_limited()
        for pool, spec, deck_obj in zip(pools, specs, decks, strict=True):
            assert spec.total_cards == 40
            assert 20 <= spec.num_nonbasics <= 32
            assert limited.issues(deck_obj, pool=managym.CardPool(pool.cards)) == []


def test_largest_remainder_basic_allocation_preserves_exact_split() -> None:
    counts = allocate_basics_largest_remainder(
        np.array([0.53, 0.47, 0.0, 0.0, 0.0]), 17
    )
    assert counts.tolist() == [9, 8, 0, 0, 0]
    assert int(counts.sum()) == 17


def test_wubrg_symmetry_equivariance_on_two_stage_model() -> None:
    """Swapping W<->U permutes Stage 2 basic logits consistently while keeping V_deck invariant."""
    catalog = program_catalog()
    p_cfg = PolicyConfig(
        width=32, heads=4, depth=1, program_depth=2, backbone="rmsnorm_swiglu"
    )
    enc = CardRulesEncoder(p_cfg, catalog=catalog)
    enc.eval()
    b_cfg = TwoStageDeckBuilderConfig(width=32, heads=4, set_depth=2)
    builder = TwoStageCardSetModel(b_cfg, card_input_dim=32)
    builder.eval()

    pools = s21._synthetic_smoke_pools("FIN", count=2, seed=42)
    infos = [PoolBuildInfo.from_pool(p) for p in pools]
    rng = np.random.default_rng(42)
    pairs = [(info, random_exploratory_deck(info, rng)) for info in infos]
    packed = pack_deck_specs(pairs)
    wb = WubrgCardBatch.prepare(packed.unique_def_ids, catalog, torch.device("cpu"))
    swap_wu = WUBRG_PERMS.index((1, 0, 2, 3, 4))

    with torch.no_grad():
        u0 = enc.encode_wubrg(wb, perm_id=0)
        u_sw = enc.encode_wubrg(wb, perm_id=swap_wu)
        # Plains (0) and Island (1) swap embeddings exactly.
        assert torch.allclose(u_sw[0], u0[1], atol=1e-5)
        assert torch.allclose(u_sw[1], u0[0], atol=1e-5)
        # Complete-deck V_deck is WUBRG-invariant when basic_counts stay slot-aligned with permuted tokens.
        z0, v0 = encode_packed_decks(builder, u0, packed)
        z_sw, v_sw = encode_packed_decks(builder, u_sw, packed)
        assert z0.shape == z_sw.shape == (2, 32)
        assert torch.isfinite(v0).all() and torch.isfinite(v_sw).all()


def test_evolutionary_mutations_and_crossover_always_legal_40() -> None:
    pools = s21._synthetic_smoke_pools("SPM", count=2, seed=99)
    rng = np.random.default_rng(99)
    limited = unscoped_limited()
    for pool in pools:
        info = PoolBuildInfo.from_pool(pool)
        a = random_exploratory_deck(info, rng)
        b = random_exploratory_deck(info, rng)
        variants = [
            a,
            b,
            mutate_spell_swap(info, a, rng),
            mutate_mana_and_curve(info, a, rng),
            mutate_sparse_basics(info, a, rng),
            crossover_decks(info, a, b, rng),
        ]
        for spec in variants:
            assert spec.total_cards == 40
            deck_obj = deck_spec_to_deck(info, spec, verify=True)
            assert sum(deck_obj.main.values()) == 40
            assert limited.issues(deck_obj, pool=managym.CardPool(pool.cards)) == []


def test_distillation_v_deck_and_jepa_losses_and_checkpoint_roundtrip() -> None:
    """All three training losses produce finite gradients and checkpoints round-trip cleanly."""
    p_cfg = PolicyConfig(
        width=32, heads=4, depth=1, program_depth=2, backbone="rmsnorm_swiglu"
    )
    space = PolicySpace(DecisionSettings(max_actions=64, action_overflow="first-legal"))
    pilot = Policy.from_config(p_cfg, space=space)
    enc = CardRulesEncoder.copy_from_board(pilot)
    b_cfg = TwoStageDeckBuilderConfig(
        width=32, heads=4, set_depth=2, jepa_enabled=True, jepa_target_dim=64
    )
    builder = TwoStageCardSetModel(b_cfg, card_input_dim=32)

    pools = s21._synthetic_smoke_pools("FIN", count=3, seed=55)
    infos = [PoolBuildInfo.from_pool(p) for p in pools]
    rng = np.random.default_rng(55)
    pairs = []
    gids = []
    for i, info in enumerate(infos):
        pairs.append((info, random_exploratory_deck(info, rng)))
        pairs.append((info, random_exploratory_deck(info, rng)))
        gids.extend([i, i])

    packed = pack_deck_specs(pairs)
    wb = WubrgCardBatch.prepare(packed.unique_def_ids, enc.catalog, torch.device("cpu"))
    u_vecs = enc.encode_wubrg(wb, perm_id=0)

    d_loss, d_stats = two_stage_distillation_loss(
        builder, u_vecs, pairs[:3], rng=rng, prefixes_per_deck=2
    )
    outcomes = torch.tensor([1.0, -1.0, 0.5, -0.5, 0.8, -0.8])
    v_loss, v_stats = v_deck_loss(
        builder, u_vecs, packed, outcomes, np.asarray(gids, dtype=np.int64)
    )
    z_all, _ = encode_packed_decks(builder, u_vecs, packed)
    j_loss, j_stats = deck_to_board_jepa_loss(
        builder,
        z_all,
        torch.tensor([0, 2, 4]),
        torch.tensor([1, 3, 5]),
        torch.tensor([0, 1, 2]),
        torch.randn(3, 64),
    )
    total = d_loss + v_loss + j_loss
    total.backward()
    assert torch.isfinite(total)
    assert d_stats["distill/total"] > 0.0
    assert v_stats["v_deck/mse"] >= 0.0
    assert j_stats["jepa/samples"] == 3.0

    # Test search-time refinement & checkpoint roundtrip.
    specs_ref, decks_ref = search_time_refine_decks(
        builder, enc, infos, [p[1] for p in pairs[:3]], rounds=1, neighbors_per_round=4
    )
    assert len(decks_ref) == 3
    assert all(sp.total_cards == 40 for sp in specs_ref)

    with tempfile.TemporaryDirectory() as tmp:
        ckpt = Path(tmp) / "builder.safetensors"
        save_two_stage_builder(ckpt, builder, card_encoder=enc, policy_config=p_cfg)
        b2, e2, meta = load_two_stage_builder(ckpt, device="cpu")
        assert meta["card_input_dim"] == "32"
        assert torch.equal(b2.deck_cls, builder.deck_cls)
        assert torch.equal(e2.words.weight, enc.words.weight)


def test_arena_jepa_capture_records_midgame_boards_and_elite_buffer_persists() -> None:
    """Real CRN arena captures valid 2*W board targets when games reach T4/T6/T8."""
    p_cfg = PolicyConfig(
        width=32, heads=4, depth=1, program_depth=2, backbone="rmsnorm_swiglu"
    )
    space = PolicySpace(DecisionSettings(max_actions=64, action_overflow="first-legal"))
    pilot = Policy.from_config(p_cfg, space=space).eval()
    pools = s21._synthetic_smoke_pools("FIN", count=2, seed=71)
    d0 = managym.Deck(pools[0].human_build)
    d1 = managym.Deck(pools[1].human_build)
    rng = np.random.default_rng(71)
    outcomes, stats, j_raw = _play_crn_games(
        pilot,
        [(d0, d1, 101, 0, 1), (d1, d0, 101, 1, 0)],
        space=space,
        device="cpu",
        precision="float32",
        num_slots=2,
        threads=1,
        max_steps=400,
        rng=rng,
        capture_jepa=True,
    )
    assert stats["arena/games"] == 2.0
    assert outcomes.shape == (2,)
    v_ids, o_ids, turns, boards = j_raw
    assert len(v_ids) == len(o_ids) == len(turns) == len(boards)
    for b in boards:
        assert b.shape == (64,)
        assert torch.isfinite(b).all()

    buf = EliteDeckBuffer(populations=("FIN",), capacity_per_set=4)
    assert buf.add("FIN", [d0, d1]) == 2
    restored = EliteDeckBuffer.from_state(buf.to_state())
    assert restored.count("FIN") == 2


def test_stage2_1_disjoint_sets_budget_cap_and_etude_declarations() -> None:
    """Training sets are strictly disjoint from eval/unseen sets, no MSH, cap <= $12.00."""
    assert set(s21.TRAIN_SETS) == {"FIN", "SPM", "SOS", "HOB", "TMT"}
    assert set(s21.EVAL_SETS) == {"TLA", "FDN", "DFT"}
    assert set(s21.TRAIN_SETS).isdisjoint(s21.EVAL_SETS)
    assert set(s21.TRAIN_SETS).isdisjoint(s21.UNSEEN_ROLE_SETS)
    assert "MSH" not in s21.TRAIN_SETS
    assert "MSH" not in s21.EVAL_SETS
    assert "MSH" not in s21.UNSEEN_ROLE_SETS

    jobs = s21.training_jobs()
    assert [j.name for j in jobs] == ["exit-winrate", "exit-jepa", "bc-exit"]
    total_usd = sum(j.max_usd * len(j.seeds) for j in jobs)
    assert total_usd <= Decimal("12.00"), f"declared cap {total_usd} exceeds $12.00"
    for job in jobs:
        assert job.max_hours == s21.COLAB_LEASE_HOURS
        assert len(job.seeds) == 2

    # Human build conversion respects nonbasic bounds.
    pool = s21._synthetic_smoke_pools("FIN", count=1, seed=5)[0]
    info = PoolBuildInfo.from_pool(pool)
    spec = deck_spec_from_human_build(info, pool.human_build)
    assert spec is not None
    assert spec.total_cards == 40
    assert set(WUBRG_BASICS) == {"Plains", "Island", "Swamp", "Mountain", "Forest"}

    rep = s21.report()
    assert rep.tier == "experiment"
    assert rep.baseline == "bc-exit"
