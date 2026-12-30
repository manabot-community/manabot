"""Tests for Stage 2.2: fixed Stage 2 basic allocator, Color-Plan, AR & MDLM, zero-human cores, and Etude spec."""

from __future__ import annotations

from decimal import Decimal
from pathlib import Path
import tempfile

import numpy as np
import torch

from experiments import stage2_2_deckbuilder as s22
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
    reallocate_basics_with_model,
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
    COLOR_PLANS,
    NUM_COLOR_PLANS,
    WUBRG_BASICS,
    EliteDeckBuffer,
    PoolBuildInfo,
    TwoStageLimitedBuildBatch,
    allocate_basics_largest_remainder,
    basic_land_def_ids,
    crossover_decks,
    deck_diagnostics,
    deck_spec_from_human_build,
    deck_spec_to_deck,
    infer_deck_color_plan,
    mutate_mana_and_curve,
    mutate_spell_swap,
    sample_two_color_core_deck,
    unscoped_limited,
)
from manabot.training.loops.deckbuilder_sprint import play_crn_games
import managym


def test_stage2_allocator_is_strictly_invariant_to_sideboard_cards() -> None:
    """Changing sideboard card embeddings must produce exact 0.0 delta on Stage 2 basic logits."""
    cfg = TwoStageDeckBuilderConfig(width=32, heads=4, set_depth=2)
    model = TwoStageCardSetModel(cfg, card_input_dim=32).eval()

    torch.manual_seed(7)
    basic_vecs = torch.randn(2, 5, 32)
    nb_vecs_a = torch.randn(2, 12, 32)
    nb_valid = torch.ones(2, 12, dtype=torch.bool)
    nb_valid[1, 10:] = False
    in_deck_nb = torch.tensor(
        [
            [1, 2, 0, 1, 0, 0, 1, 0, 0, 0, 0, 0],
            [0, 1, 1, 0, 1, 0, 0, 0, 1, 0, 0, 0],
        ],
        dtype=torch.int64,
    )
    nb_vecs_b = nb_vecs_a.clone()
    sideboard_mask = in_deck_nb == 0
    nb_vecs_b[sideboard_mask] = torch.randn_like(nb_vecs_b[sideboard_mask]) * 100.0

    with torch.no_grad():
        logits_a = model.forward_stage2_basics(basic_vecs, nb_vecs_a, nb_valid, in_deck_nb)
        logits_b = model.forward_stage2_basics(basic_vecs, nb_vecs_b, nb_valid, in_deck_nb)

    assert logits_a.shape == (2, 5)
    assert torch.isfinite(logits_a).all()
    assert torch.allclose(logits_a, logits_b, atol=1e-6), (
        f"sideboard leakage detected: max diff={(logits_a - logits_b).abs().max().item()}"
    )


def test_stage2_allocator_breaks_ln5_saddle_point_rapidly() -> None:
    """On synthetic WUBRG-aligned decks, Stage 2 basic CE drops well below 0.85 in 60 steps."""
    torch.manual_seed(13)
    rng = np.random.default_rng(13)
    cfg = TwoStageDeckBuilderConfig(
        width=32, heads=4, set_depth=2, basic_loss_weight=5.0, wubrg_symmetry=False
    )
    model = TwoStageCardSetModel(cfg, card_input_dim=32)

    # Construct 5 orthogonal color prototypes for basics and 40 cards aligned with 2-color pairs.
    proto = torch.eye(5, 32) * 3.0
    basic_vecs = proto.unsqueeze(0).expand(16, 5, 32)
    opt = torch.optim.AdamW(model.stage2_allocator.parameters(), lr=3e-3)

    losses: list[float] = []
    for _ in range(60):
        pairs = [rng.choice(5, size=2, replace=False) for _ in range(16)]
        nb_vecs = torch.zeros(16, 20, 32)
        in_deck = torch.zeros(16, 20, dtype=torch.int64)
        targets = torch.zeros(16, 5)
        for b, (c0, c1) in enumerate(pairs):
            n0 = int(rng.integers(5, 11))
            n1 = 15 - n0
            # Selected nonbasics carry c0 / c1 signal; sideboard carries noise of all 5 colors.
            for m in range(n0):
                nb_vecs[b, m] = proto[c0] + 0.1 * torch.randn(32)
                in_deck[b, m] = 1
            for m in range(n0, 15):
                nb_vecs[b, m] = proto[c1] + 0.1 * torch.randn(32)
                in_deck[b, m] = 1
            for m in range(15, 20):
                nb_vecs[b, m] = proto[int(rng.integers(0, 5))]
                in_deck[b, m] = 0
            targets[b, c0] = n0 / 15.0
            targets[b, c1] = n1 / 15.0

        nb_valid = torch.ones(16, 20, dtype=torch.bool)
        opt.zero_grad(set_to_none=True)
        logits = model.forward_stage2_basics(basic_vecs, nb_vecs, nb_valid, in_deck)
        ce = -(targets * torch.log_softmax(logits, dim=-1)).sum(dim=-1).mean()
        ce.backward()
        opt.step()
        losses.append(float(ce.item()))

    assert losses[-1] < 0.80, f"Stage 2 failed to break ln(5): final CE={losses[-1]:.4f}"


def test_both_ar_and_mdlm_decoders_produce_exact_40_legal_decks() -> None:
    """Both autoregressive and MDLM modes hit stop@40 = 100% with legal pools and zero basics in Stage 1."""
    pools = s22._synthetic_smoke_pools("TLA", count=4, seed=11)
    basics_set = set(basic_land_def_ids())
    limited = unscoped_limited()

    for mode in ("autoregressive", "mdlm"):
        cfg = TwoStageDeckBuilderConfig(
            width=32,
            heads=4,
            set_depth=2,
            decoder_mode=mode,
            min_nonbasics=20,
            max_nonbasics=32,
            mdlm_steps=4,
        )
        model = TwoStageCardSetModel(cfg, card_input_dim=32).eval()
        for greedy in (True, False):
            batch = TwoStageLimitedBuildBatch.from_pools(
                pools, min_nonbasics=20, max_nonbasics=32
            )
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
            for pool, spec, deck_obj in zip(pools, specs, decks, strict=True):
                assert spec.total_cards == 40
                assert 20 <= spec.num_nonbasics <= 32
                assert limited.issues(deck_obj, pool=managym.CardPool(pool.cards)) == []


def test_zero_human_two_color_core_seeding_hits_mana_quality_bar() -> None:
    """Zero-human 2-color-core seeding builds coherent 40-card 2-color decks with aligned mana."""
    pools = s22._synthetic_smoke_pools("FDN", count=6, seed=29)
    rng = np.random.default_rng(29)
    decks = []
    for pool in pools:
        info = PoolBuildInfo.from_pool(pool)
        spec = sample_two_color_core_deck(info, rng, core_rank=0, allow_splash=False)
        assert spec.total_cards == 40
        plan_id = infer_deck_color_plan(info, spec)
        assert 0 <= plan_id < NUM_COLOR_PLANS
        assert len(COLOR_PLANS[plan_id]) <= 3
        decks.append(deck_spec_to_deck(info, spec, verify=True))

    diag = deck_diagnostics(decks)
    assert diag["build/stop_at_40_rate"] == 1.0
    assert diag["build/mana_pip_cosine"] > 0.90
    assert diag["build/on_color_basic_share"] >= 0.90
    assert 16.0 <= diag["build/mean_land_count"] <= 18.0


def test_ar_mdlm_jepa_losses_refinement_and_checkpoint_roundtrip() -> None:
    """AR, MDLM, V_deck, and JEPA losses produce finite grads; refinement & checkpoints round-trip."""
    p_cfg = PolicyConfig(
        width=32, heads=4, depth=1, program_depth=2, backbone="rmsnorm_swiglu"
    )
    space = PolicySpace(DecisionSettings(max_actions=64, action_overflow="first-legal"))
    pilot = Policy.from_config(p_cfg, space=space)
    pools = s22._synthetic_smoke_pools("FIN", count=3, seed=55)
    infos = [PoolBuildInfo.from_pool(p) for p in pools]
    rng = np.random.default_rng(55)
    pairs = []
    gids = []
    for i, info in enumerate(infos):
        pairs.append((info, sample_two_color_core_deck(info, rng, core_rank=0)))
        pairs.append((info, sample_two_color_core_deck(info, rng, core_rank=1)))
        gids.extend([i, i])
    packed = pack_deck_specs(pairs)

    for mode in ("autoregressive", "mdlm"):
        enc = CardRulesEncoder.copy_from_board(pilot, syntax_dim=32)
        b_cfg = TwoStageDeckBuilderConfig(
            width=32,
            heads=4,
            set_depth=2,
            syntax_dim=32,
            decoder_mode=mode,
            jepa_enabled=(mode == "autoregressive"),
            jepa_target_dim=64,
            mdlm_steps=4,
        )
        builder = TwoStageCardSetModel(b_cfg, card_input_dim=enc.width)
        wb = WubrgCardBatch.prepare(packed.unique_def_ids, enc.catalog, torch.device("cpu"))
        u_vecs = enc.encode_wubrg(wb, perm_id=0)

        d_loss, d_stats = two_stage_distillation_loss(
            builder, u_vecs, pairs[:3], rng=rng, prefixes_per_deck=2
        )
        outcomes = torch.tensor([1.0, -1.0, 0.5, -0.5, 0.8, -0.8])
        v_loss, v_stats = v_deck_loss(
            builder, u_vecs, packed, outcomes, np.asarray(gids, dtype=np.int64)
        )
        total = d_loss + v_loss
        if mode == "autoregressive":
            z_all, _ = encode_packed_decks(builder, u_vecs, packed)
            j_loss, j_stats = deck_to_board_jepa_loss(
                builder,
                z_all,
                torch.tensor([0, 2, 4]),
                torch.tensor([1, 3, 5]),
                torch.tensor([0, 1, 2]),
                torch.randn(3, 64),
            )
            assert j_stats["jepa/samples"] == 3.0
            total = total + j_loss

        total.backward()
        assert torch.isfinite(total)
        assert d_stats["distill/stage2_basic_ce"] > 0.0
        assert d_stats["distill/plan_ce"] > 0.0
        assert v_stats["v_deck/mse"] >= 0.0

        # Refinement (local swaps for AR, multi-card re-masking for MDLM) + basic reallocation.
        reallocated = reallocate_basics_with_model(builder, enc, pairs[:3])
        assert all(sp.total_cards == 40 for sp in reallocated)
        specs_ref, decks_ref = search_time_refine_decks(
            builder, enc, infos, [p[1] for p in pairs[:3]], rounds=1, neighbors_per_round=4
        )
        assert len(decks_ref) == 3
        assert all(sp.total_cards == 40 for sp in specs_ref)

        with tempfile.TemporaryDirectory() as tmp:
            ckpt = Path(tmp) / f"{mode}-builder.safetensors"
            save_two_stage_builder(ckpt, builder, card_encoder=enc, policy_config=p_cfg)
            b2, e2, meta = load_two_stage_builder(ckpt, device="cpu")
            assert meta["card_input_dim"] == str(enc.width)
            assert b2.config.decoder_mode == mode
            assert torch.equal(b2.deck_cls, builder.deck_cls)
            assert torch.equal(e2.words.weight, enc.words.weight)


def test_mutations_crossover_and_arena_jepa_capture() -> None:
    """Mutations & crossover stay legal 40-card decks, and CRN arena captures T4/T6/T8 boards."""
    p_cfg = PolicyConfig(
        width=32, heads=4, depth=1, program_depth=2, backbone="rmsnorm_swiglu"
    )
    space = PolicySpace(DecisionSettings(max_actions=64, action_overflow="first-legal"))
    pilot = Policy.from_config(p_cfg, space=space).eval()
    pools = s22._synthetic_smoke_pools("SPM", count=2, seed=71)
    rng = np.random.default_rng(71)
    limited = unscoped_limited()
    for pool in pools:
        info = PoolBuildInfo.from_pool(pool)
        a = sample_two_color_core_deck(info, rng, core_rank=0)
        b = sample_two_color_core_deck(info, rng, core_rank=1)
        for spec in (
            a,
            b,
            mutate_spell_swap(info, a, rng, prefer_on_color=True, reallocate_basics=True),
            mutate_mana_and_curve(info, a, rng, reallocate_basics=True),
            crossover_decks(info, a, b, rng, reallocate_basics=True),
        ):
            assert spec.total_cards == 40
            deck_obj = deck_spec_to_deck(info, spec, verify=True)
            assert limited.issues(deck_obj, pool=managym.CardPool(pool.cards)) == []

    d0 = managym.Deck(pools[0].human_build)
    d1 = managym.Deck(pools[1].human_build)
    outcomes, stats, j_raw = play_crn_games(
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
    for b_tensor in boards:
        assert b_tensor.shape == (64,)
        assert torch.isfinite(b_tensor).all()

    buf = EliteDeckBuffer(populations=("SPM",), capacity_per_set=4)
    assert buf.add("SPM", [d0, d1]) == 2
    assert EliteDeckBuffer.from_state(buf.to_state()).count("SPM") == 2


def test_stage2_2_disjoint_sets_budget_cap_and_etude_declarations() -> None:
    """Strictly disjoint 5-set train vs 3-set eval, zero MSH, Colab cap <= $12.00, unpermuted default."""
    assert set(s22.TRAIN_SETS) == {"FIN", "SPM", "SOS", "HOB", "TMT"}
    assert set(s22.EVAL_SETS) == {"TLA", "FDN", "DFT"}
    assert set(s22.TRAIN_SETS).isdisjoint(s22.EVAL_SETS)
    assert set(s22.TRAIN_SETS).isdisjoint(s22.UNSEEN_ROLE_SETS)
    assert "MSH" not in s22.TRAIN_SETS
    assert "MSH" not in s22.EVAL_SETS
    assert "MSH" not in s22.UNSEEN_ROLE_SETS

    jobs = s22.training_jobs()
    assert [j.name for j in jobs] == [
        "plan-bc-exit",
        "mdlm-bc-exit",
        "plan-exit-jepa-zero-human",
    ]
    total_usd = sum(j.max_usd * len(j.seeds) for j in jobs)
    assert total_usd <= Decimal("12.00"), f"declared cap {total_usd} exceeds $12.00"
    for job in jobs:
        assert job.max_hours == s22.COLAB_LEASE_HOURS
        assert len(job.seeds) == 2
        sprint_cfg = job.config.to_sprint_config()
        assert sprint_cfg.builder.wubrg_symmetry is False
        assert sprint_cfg.builder.basic_loss_weight >= 5.0
        if job.name == "mdlm-bc-exit":
            assert sprint_cfg.builder.decoder_mode == "mdlm"
            assert sprint_cfg.bc_steps > 0
            assert sprint_cfg.builder.jepa_enabled is False
        elif job.name == "plan-bc-exit":
            assert sprint_cfg.builder.decoder_mode == "autoregressive"
            assert sprint_cfg.bc_steps > 0
            assert sprint_cfg.builder.jepa_enabled is False
        else:
            assert sprint_cfg.builder.decoder_mode == "autoregressive"
            assert sprint_cfg.bc_steps == 0
            assert sprint_cfg.builder.jepa_enabled is True

    pool = s22._synthetic_smoke_pools("FIN", count=1, seed=5)[0]
    info = PoolBuildInfo.from_pool(pool)
    spec = deck_spec_from_human_build(info, pool.human_build)
    assert spec is not None
    assert spec.total_cards == 40
    assert allocate_basics_largest_remainder(
        np.array([0.53, 0.47, 0.0, 0.0, 0.0]), 17
    ).tolist() == [9, 8, 0, 0, 0]
    assert set(WUBRG_BASICS) == {"Plains", "Island", "Swamp", "Mountain", "Forest"}

    rep = s22.report()
    assert rep.tier == "experiment"
    assert rep.baseline == "plan-bc-exit"
    assert program_catalog() is not None
