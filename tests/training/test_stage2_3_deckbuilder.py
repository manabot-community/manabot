"""Tests for Stage 2.3: Circular Plan <-> Spells <-> Live Mana & Bitter-Lesson MDLM Ladder."""

from __future__ import annotations

from decimal import Decimal
from pathlib import Path
import tempfile

import numpy as np
import torch

from experiments import stage2_3_deckbuilder as s23
from manabot.backends.torch.circular_mdlm_deck_builder import (
    MDLM_STATE_IN_DECK,
    MDLM_STATE_MASK,
    CardRulesEncoder,
    CircularMdlmConfig,
    CircularMdlmDeckBuilder,
    WubrgCardBatch,
    circular_mdlm_distillation_loss,
    deck_to_board_jepa_loss,
    encode_packed_decks,
    evaluate_latent_z_diagnostics,
    load_circular_builder,
    pack_deck_specs,
    reallocate_basics_with_model,
    refine_circular_mdlm_decks,
    rollout_circular_mdlm_builds,
    save_circular_builder,
    v_deck_loss,
)
from manabot.backends.torch.policy import Policy
from manabot.env.decision_settings import DecisionSettings
from manabot.policy.config import PolicyConfig
from manabot.policy.input import program_catalog
from manabot.policy.rows import PolicySpace
from manabot.training.deck_build_env import (
    MACRO_PROFILE_DIM,
    PROFILE_COLOR_SLICE,
    PROFILE_CURVE_SLICE,
    PROFILE_LAND_IDX,
    PROFILE_TYPE_SLICE,
    WUBRG_BASICS,
    PoolBuildInfo,
    TwoStageLimitedBuildBatch,
    allocate_basics_largest_remainder,
    basic_land_def_ids,
    catalog_card_features_21d,
    deck_diagnostics,
    deck_spec_from_human_build,
    infer_deck_macro_profile,
    linear_probe_latent_z,
    sample_two_color_core_deck,
    unscoped_limited,
)
from manabot.training.loops.circular_deckbuilder_loop import rung_plan_mode
import managym


def test_stage2_allocator_hard_and_soft_have_zero_sideboard_leakage() -> None:
    """Changing sideboard card embeddings must produce exact 0.0 delta on hard & soft Stage 2 logits."""
    cfg = CircularMdlmConfig(width=32, heads=4, set_depth=2, plan_mode="circular_no_plan")
    model = CircularMdlmDeckBuilder(cfg, card_input_dim=32).eval()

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
    soft_w = torch.tensor(
        [
            [1.0, 0.7, 0.0, 0.4, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.5, 0.0, 0.9, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0],
        ],
        dtype=torch.float32,
    )
    nb_vecs_b = nb_vecs_a.clone()
    sideboard_mask = in_deck_nb == 0
    nb_vecs_b[sideboard_mask] = torch.randn_like(nb_vecs_b[sideboard_mask]) * 100.0

    with torch.no_grad():
        logits_a = model.forward_stage2_basics(basic_vecs, nb_vecs_a, nb_valid, in_deck_nb)
        logits_b = model.forward_stage2_basics(basic_vecs, nb_vecs_b, nb_valid, in_deck_nb)
        soft_a = model.stage2_allocator.forward_soft(nb_vecs_a, nb_valid, soft_w)
        soft_b = model.stage2_allocator.forward_soft(nb_vecs_b, nb_valid, soft_w)

    assert logits_a.shape == (2, 5)
    assert torch.isfinite(logits_a).all()
    assert torch.allclose(logits_a, logits_b, atol=1e-6)
    assert torch.allclose(soft_a, soft_b, atol=1e-6)


def test_stage2_allocator_breaks_ln5_saddle_point_rapidly() -> None:
    """On synthetic WUBRG-aligned decks, Stage 2 basic CE drops well below 0.80 in 60 steps."""
    torch.manual_seed(13)
    rng = np.random.default_rng(13)
    cfg = CircularMdlmConfig(
        width=32, heads=4, set_depth=2, basic_loss_weight=5.0, wubrg_symmetry=False
    )
    model = CircularMdlmDeckBuilder(cfg, card_input_dim=32)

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


def test_circular_live_mana_changes_denoiser_logits_and_revises_plan() -> None:
    """Circular rungs (1, 2, 3) genuinely condition denoiser logits on live mana tokens."""
    torch.manual_seed(23)
    for rung in ("mdlm-circular-profile", "mdlm-circular-latent-z", "mdlm-circular-no-plan"):
        mode = rung_plan_mode(rung)
        cfg = CircularMdlmConfig(
            width=32, heads=4, set_depth=2, syntax_dim=16, plan_mode=mode
        )
        model = CircularMdlmDeckBuilder(cfg, card_input_dim=32).eval()
        basic_vecs = torch.randn(2, 5, 32)
        slot_vecs = torch.randn(2, 10, 32)
        slot_valid = torch.ones(2, 10, dtype=torch.bool)
        ranks = torch.zeros(2, 10, dtype=torch.int64)
        target_nb = torch.tensor([6, 6], dtype=torch.int64)
        rates = torch.tensor([0.8, 0.8], dtype=torch.float32)

        # State A: all MASK vs State B: 2 cards unmasked IN_DECK + prev_probs
        states_a = torch.full((2, 10), MDLM_STATE_MASK, dtype=torch.int64)
        states_b = states_a.clone()
        states_b[:, :2] = MDLM_STATE_IN_DECK
        prev_probs = torch.linspace(0.1, 0.9, 10).unsqueeze(0).expand(2, 10)

        profile = torch.full((2, MACRO_PROFILE_DIM), 0.2) if mode == "circular_profile" else None
        z_plan = torch.randn(2, cfg.latent_dim) if mode == "circular_latent_z" else None

        with torch.no_grad():
            logits_a, aux_a = model.forward_mdlm_denoise(
                basic_vecs, slot_vecs, slot_valid, states_a, ranks, target_nb, rates,
                profile=profile, z_plan=z_plan, prev_probs=None,
            )
            logits_b, aux_b = model.forward_mdlm_denoise(
                basic_vecs, slot_vecs, slot_valid, states_b, ranks, target_nb, rates,
                profile=profile, z_plan=z_plan, prev_probs=prev_probs,
            )

        assert "live_probs" in aux_a and "live_probs" in aux_b
        assert not torch.allclose(logits_a[:, 2:], logits_b[:, 2:], atol=1e-5)
        if mode == "circular_profile":
            assert "revised_profile" in aux_b
            assert aux_b["revised_profile"].shape == (2, MACRO_PROFILE_DIM)
        elif mode == "circular_latent_z":
            assert "revised_z" in aux_b
            assert aux_b["revised_z"].shape == (2, cfg.latent_dim)


def test_all_four_rungs_produce_exact_40_legal_decks() -> None:
    """All 4 rungs hit stop@40 = 100% greedy & stochastic with zero basics in Stage 1."""
    pools = s23._synthetic_smoke_pools("TLA", count=4, seed=11)
    basics_set = set(basic_land_def_ids())
    limited = unscoped_limited()

    for rung in s23.RUNGS:
        cfg = CircularMdlmConfig(
            width=32,
            heads=4,
            set_depth=2,
            syntax_dim=16,
            plan_mode=rung_plan_mode(rung),
            min_nonbasics=20,
            max_nonbasics=32,
            mdlm_steps=4,
            early_one_by_one_steps=4,
        )
        model = CircularMdlmDeckBuilder(cfg, card_input_dim=32).eval()
        for greedy in (True, False):
            batch = TwoStageLimitedBuildBatch.from_pools(
                pools, min_nonbasics=20, max_nonbasics=32
            )
            for b in range(batch.batch_size):
                valid_defs = set(batch.cand_def_ids[b, batch.cand_valid[b]].tolist())
                assert valid_defs.isdisjoint(basics_set)

            u_vecs = torch.randn(len(batch.unique_def_ids), 32)
            gen = torch.Generator().manual_seed(17)
            specs, decks = rollout_circular_mdlm_builds(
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


def test_rung3_no_plan_has_zero_plan_modules_and_uses_1by1_early_unmasking() -> None:
    """Rung 3 deletes plan heads completely and runs 1-by-1 early unmasking for the first 4 steps."""
    cfg = CircularMdlmConfig(
        width=32,
        heads=4,
        set_depth=2,
        syntax_dim=16,
        plan_mode="circular_no_plan",
        mdlm_steps=4,
        early_one_by_one_steps=4,
    )
    model = CircularMdlmDeckBuilder(cfg, card_input_dim=32).eval()
    assert model.color_plan_head is None
    assert model.profile_head is None
    assert model.latent_plan is None
    assert model.live_mana is not None

    # Spy on forward_mdlm_denoise to verify 0 -> 1 -> 2 -> 3 -> 4 committed IN_DECK cards on steps 0..4!
    observed_in_counts: list[int] = []
    orig_forward = model.forward_mdlm_denoise

    def _spy(*args, **kwargs):
        slot_states = args[3]
        observed_in_counts.append(int((slot_states[0] == MDLM_STATE_IN_DECK).sum().item()))
        return orig_forward(*args, **kwargs)

    model.forward_mdlm_denoise = _spy  # type: ignore[method-assign]
    pools = s23._synthetic_smoke_pools("FDN", count=1, seed=41)
    batch = TwoStageLimitedBuildBatch.from_pools(pools, min_nonbasics=20, max_nonbasics=32)
    u_vecs = torch.randn(len(batch.unique_def_ids), 32)
    rollout_circular_mdlm_builds(model, u_vecs, batch, greedy=True, verify=True)

    assert observed_in_counts[:5] == [0, 1, 2, 3, 4], (
        f"Expected 1-by-1 symmetry-breaking unmasking [0, 1, 2, 3, 4], got {observed_in_counts}"
    )


def test_macro_profile_targets_and_all_four_rungs_losses_refinement_checkpoint_roundtrip() -> None:
    """All 4 rungs have finite grads, valid macro-profile targets, refinement, and checkpoint round-trip."""
    p_cfg = PolicyConfig(
        width=32, heads=4, depth=1, program_depth=2, backbone="rmsnorm_swiglu"
    )
    space = PolicySpace(DecisionSettings(max_actions=64, action_overflow="first-legal"))
    pilot = Policy.from_config(p_cfg, space=space)
    pools = s23._synthetic_smoke_pools("FIN", count=6, seed=55)
    infos = [PoolBuildInfo.from_pool(p) for p in pools]
    rng = np.random.default_rng(55)
    pairs = []
    gids = []
    for i, info in enumerate(infos):
        sp0 = sample_two_color_core_deck(info, rng, core_rank=0)
        prof = infer_deck_macro_profile(info, sp0)
        assert prof.shape == (MACRO_PROFILE_DIM,)
        assert np.isclose(prof[PROFILE_COLOR_SLICE].sum(), 1.0, atol=1e-4)
        assert 0.0 <= prof[PROFILE_LAND_IDX] <= 1.0
        assert np.isclose(prof[PROFILE_CURVE_SLICE].sum(), 1.0, atol=1e-4)
        assert np.isclose(prof[PROFILE_TYPE_SLICE].sum(), 1.0, atol=1e-4)
        pairs.append((info, sp0))
        gids.append(i)
    packed = pack_deck_specs(pairs)

    for rung in s23.RUNGS:
        mode = rung_plan_mode(rung)
        enc = CardRulesEncoder.copy_from_board(pilot, syntax_dim=32)
        b_cfg = CircularMdlmConfig(
            width=32,
            heads=4,
            set_depth=2,
            syntax_dim=32,
            plan_mode=mode,
            jepa_enabled=(mode == "circular_latent_z"),
            jepa_target_dim=64,
            mdlm_steps=4,
            early_one_by_one_steps=2,
        )
        builder = CircularMdlmDeckBuilder(b_cfg, card_input_dim=enc.width)
        wb = WubrgCardBatch.prepare(packed.unique_def_ids, enc.catalog, torch.device("cpu"))
        u_vecs = enc.encode_wubrg(wb, perm_id=0)

        d_loss, d_stats = circular_mdlm_distillation_loss(
            builder, u_vecs, pairs, rng=rng, prefixes_per_deck=2
        )
        outcomes = torch.linspace(-0.8, 0.8, len(pairs))
        v_loss, v_stats = v_deck_loss(
            builder, u_vecs, packed, outcomes, np.asarray(gids, dtype=np.int64)
        )
        total = d_loss + v_loss
        if mode == "circular_latent_z":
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
        assert v_stats["v_deck/mse"] >= 0.0
        if mode == "circular_no_plan":
            assert d_stats["distill/plan_loss"] == 0.0
        if mode == "circular_latent_z":
            probe = evaluate_latent_z_diagnostics(builder, enc, pairs)
            assert "z_probe/r2_colors" in probe
            assert "z_probe/active_dims_std01" in probe

        reallocated = reallocate_basics_with_model(builder, enc, pairs[:2])
        assert all(sp.total_cards == 40 for sp in reallocated)
        for smode in ("denoiser", "v_deck"):
            specs_ref, decks_ref = refine_circular_mdlm_decks(
                builder,
                enc,
                infos[:2],
                [p[1] for p in pairs[:2]],
                rounds=1,
                neighbors_per_round=4,
                score_mode=smode,
            )
            assert len(decks_ref) == 2
            assert all(sp.total_cards == 40 for sp in specs_ref)

        with tempfile.TemporaryDirectory() as tmp:
            ckpt = Path(tmp) / f"{rung}.safetensors"
            save_circular_builder(ckpt, builder, card_encoder=enc, policy_config=p_cfg)
            b2, e2, meta = load_circular_builder(ckpt, device="cpu")
            assert meta["card_input_dim"] == str(enc.width)
            assert b2.config.plan_mode == mode
            assert torch.equal(b2.deck_cls, builder.deck_cls)
            assert torch.equal(e2.words.weight, enc.words.weight)


def test_rung2_latent_z_learns_color_structure_without_collapse() -> None:
    """Rung 2 CVAE with bottleneck reconstruction & free-bits discovers colors with zero color labels."""
    torch.manual_seed(99)
    rng = np.random.default_rng(99)
    pools = s23._synthetic_smoke_pools("SPM", count=32, seed=99)
    infos = [PoolBuildInfo.from_pool(p) for p in pools]
    pairs = [
        (info, sample_two_color_core_deck(info, rng, core_rank=i % 2, allow_splash=False))
        for i, info in enumerate(infos)
    ]
    packed = pack_deck_specs(pairs)
    f21 = catalog_card_features_21d()[np.asarray(packed.unique_def_ids)]
    proj = rng.normal(0.0, 0.5, size=(21, 32)).astype(np.float32)
    u_clean = torch.from_numpy(f21 @ proj)

    cfg = CircularMdlmConfig(
        width=64,
        heads=4,
        set_depth=2,
        syntax_dim=16,
        plan_mode="circular_latent_z",
        mdlm_steps=4,
        self_cond_prob=0.0,
    )
    builder = CircularMdlmDeckBuilder(cfg, card_input_dim=32)
    opt = torch.optim.AdamW(builder.parameters(), lr=3e-3)

    for step in range(80):
        opt.zero_grad(set_to_none=True)
        loss, _ = circular_mdlm_distillation_loss(
            builder,
            u_clean,
            pairs,
            rng=rng,
            prefixes_per_deck=2,
            kl_beta_override=cfg.latent_kl_beta * min(1.0, (step + 1) / 20.0),
        )
        loss.backward()
        opt.step()

    assert builder.latent_plan is not None
    with torch.no_grad():
        b_vecs = u_clean[:5].unsqueeze(0).expand(len(pairs), 5, -1)
        nb_vecs = u_clean[torch.from_numpy(packed.cand_unique_idx)]
        mu_q, _ = builder.latent_plan.encode_posterior(
            b_vecs,
            torch.from_numpy(packed.basic_counts),
            nb_vecs,
            torch.from_numpy(packed.nb_valid),
            torch.from_numpy(packed.in_deck_nb),
            torch.from_numpy(packed.pool_caps),
        )
        profs = np.stack([infer_deck_macro_profile(info, sp) for info, sp in pairs], axis=0)
    probe = linear_probe_latent_z(mu_q.numpy(), profs)
    assert probe["z_probe/active_dims_std01"] >= 8.0, f"z_deck collapsed: {probe}"
    assert probe["z_probe/effective_rank"] >= 2.5, f"z_deck rank collapsed: {probe}"
    assert probe["z_probe/r2_colors"] >= 0.50, f"z_deck failed to discover colors: {probe}"


def test_stage2_3_disjoint_sets_budget_cap_and_etude_declarations() -> None:
    """Strictly disjoint 5-set train vs 3-set eval, zero MSH, Colab cap <= $15.00, valid report."""
    assert set(s23.TRAIN_SETS) == {"FIN", "SPM", "SOS", "HOB", "TMT"}
    assert set(s23.EVAL_SETS) == {"TLA", "FDN", "DFT"}
    assert set(s23.TRAIN_SETS).isdisjoint(s23.EVAL_SETS)
    assert set(s23.TRAIN_SETS).isdisjoint(s23.UNSEEN_ROLE_SETS)
    assert "MSH" not in s23.TRAIN_SETS
    assert "MSH" not in s23.EVAL_SETS
    assert "MSH" not in s23.UNSEEN_ROLE_SETS

    jobs = s23.training_jobs()
    assert [j.name for j in jobs] == list(s23.RUNGS)
    total_usd = sum(j.max_usd * len(j.seeds) for j in jobs)
    assert total_usd <= Decimal("15.00"), f"declared cap {total_usd} exceeds $15.00"
    for job in jobs:
        assert job.max_hours == s23.COLAB_LEASE_HOURS
        assert len(job.seeds) == 2
        sprint_cfg = job.config.to_sprint_config()
        assert sprint_cfg.builder.wubrg_symmetry is False
        assert sprint_cfg.builder.basic_loss_weight >= 5.0
        assert sprint_cfg.builder.plan_mode == rung_plan_mode(job.config.rung)

    pool = s23._synthetic_smoke_pools("FIN", count=1, seed=5)[0]
    info = PoolBuildInfo.from_pool(pool)
    spec = deck_spec_from_human_build(info, pool.human_build)
    assert spec is not None
    assert spec.total_cards == 40
    assert allocate_basics_largest_remainder(
        np.array([0.53, 0.47, 0.0, 0.0, 0.0]), 17
    ).tolist() == [9, 8, 0, 0, 0]
    assert set(WUBRG_BASICS) == {"Plains", "Island", "Swamp", "Mountain", "Forest"}

    rep = s23.report()
    assert rep.tier == "experiment"
    assert rep.baseline == "mdlm-26way-plan"
    assert program_catalog() is not None
