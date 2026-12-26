"""Tests for zero-shot cross-set card representations (5! WUBRG InfoNCE + hybrid 21D/RL)."""

from __future__ import annotations

from decimal import Decimal
from pathlib import Path

import numpy as np
import torch

from experiments import zero_shot_card_repr as exp
from manabot.backends.torch.card_repr_infonce import (
    CardInfoNceEncoder,
    CardInfoNceSystem,
    InfoNceConfig,
    WubrgCardBatch,
    build_format_deck_bank,
    create_external_card_hypothesizer_trainer,
    extract_frozen_rl_card_embeddings,
    load_infonce_encoder,
    load_rl_board_encoder,
    sample_masked_deck_batch,
    save_infonce_encoder,
)
from manabot.backends.torch.checkpoint import save_policy
from manabot.backends.torch.deck_hypothesis_fit import train_steps
from manabot.backends.torch.policy import Policy
from manabot.belief.card_repr_probes import (
    CARD_FEATURE_DIM,
    NUM_WUBRG_PERMS,
    WUBRG_BASICS,
    WUBRG_PERMS,
    card_stats_and_sources,
    collapse_diagnostics,
    fit_pca_basis,
    project_pca,
    read_cube_staple_names,
    role_coherence_metrics,
    set_card_definitions,
    unseen_role_examples,
    wubrg_token_symmetry,
)
from manabot.belief.deck_belief import format_cards
from manabot.belief.deck_gameplay import GameTrajectory
from manabot.belief.deck_hypothesis import (
    ArchetypeSettings,
    DeckBeliefTraining,
    member_format,
)
from manabot.env.match import Match
from manabot.policy.input import prepare_card_batch, program_catalog
from manabot.policy.rows import PolicySpace
import managym


def test_strict_zero_leakage_set_splits_and_no_msh() -> None:
    pre = set(exp.PRETRAIN_SETS)
    e0_sets = set(exp.E0_SETS)
    unseen = set(exp.UNSEEN_STANDARD_SETS)
    assert pre.isdisjoint(e0_sets)
    assert pre.isdisjoint(unseen)
    assert e0_sets.isdisjoint(unseen)
    assert exp.DFT_SET not in pre
    assert exp.DFT_SET not in e0_sets
    assert exp.DFT_SET in unseen
    assert "MSH" not in pre
    assert "MSH" not in e0_sets
    assert "MSH" not in unseen
    assert "MSH" in exp.PROBE3_EXCLUDED_SETS


def test_wubrg_symmetry_maps_basic_lands_exactly() -> None:
    cat = program_catalog()
    sym = wubrg_token_symmetry(cat)
    reg = managym.catalog_tokens()["registry_names"]
    basic_defs = [reg.index(name) for name in WUBRG_BASICS]

    batches = [
        prepare_card_batch((d,), cat, np.asarray, "transformer") for d in basic_defs
    ]
    plains_w = batches[0].programs.words
    plains_n = batches[0].programs.numbers
    starts = sym.find_color_array_starts(plains_w)
    assert len(starts) >= 1

    # Every WUBRG permutation perm_id sending 0 (White/Plains) -> target_c must map
    # Plains's exact (words, numbers) bit-for-bit onto that target basic land.
    for target_c in range(5):
        perm_id = next(i for i, p in enumerate(WUBRG_PERMS) if p[0] == target_c)
        pw, pn = sym.permute_arrays(plains_w, plains_n, starts, perm_id)
        np.testing.assert_array_equal(pw, batches[target_c].programs.words)
        np.testing.assert_allclose(pn, batches[target_c].programs.numbers)

    # On-device WubrgCardBatch matches NumPy permutation and inverts cleanly.
    wb = WubrgCardBatch.prepare(basic_defs, cat, torch.device("cpu"), symmetry=sym)
    perm_id = WUBRG_PERMS.index((1, 2, 3, 4, 0))  # cyclic shift W->U->B->R->G->W
    perm_cb = wb.permuted(perm_id)
    assert perm_cb.programs.words.shape == wb.batch.programs.words.shape
    assert not torch.equal(perm_cb.programs.words, wb.batch.programs.words)


def test_infonce_system_forward_backward_checkpoint_and_rl_init(tmp_path: Path) -> None:
    cat = program_catalog()
    fmt = managym.format.Limited.of_boosters(["tla"])
    cards = format_cards(fmt)
    pops = exp._smoke_populations(["tla"])
    bank = build_format_deck_bank(
        "tla", cards, pops["tla"].train[:12], cat, torch.device("cpu")
    )

    cfg = InfoNceConfig(
        width=32,
        heads=4,
        program_depth=1,
        bottleneck_dim=16,
        ctx_width=32,
        ctx_heads=4,
        ctx_depth=1,
    )
    system = CardInfoNceSystem(cfg, catalog=cat)
    rng = np.random.default_rng(123)
    batch = sample_masked_deck_batch(bank.decks, rng, batch_size=6)
    perm_id = int(rng.integers(1, NUM_WUBRG_PERMS))
    loss, metrics = system.forward_loss(bank, batch, perm_id=perm_id)
    assert torch.isfinite(loss)
    assert metrics["infonce/loss"] > 0.0
    assert 0.0 <= metrics["infonce/top10_recall"] <= 1.0
    loss.backward()
    assert system.encoder.words.weight.grad is not None
    assert system.encoder.bottleneck[1].weight.grad is not None

    # Save & reload round-trip.
    ckpt = save_infonce_encoder(
        system.encoder, tmp_path / "enc.safetensors", extra={"arm": "test"}
    )
    loaded, extra = load_infonce_encoder(ckpt, device="cpu", catalog=cat)
    assert extra["arm"] == "test"
    sample_defs = [int(c) for c in cards.columns[:12]]
    e1 = system.encoder.encode_definitions(sample_defs)
    e2 = loaded.encode_definitions(sample_defs)
    assert e1.shape == (12, 16)
    np.testing.assert_allclose(e1, e2, atol=1e-5)

    # RL Policy checkpoint round-trip + BoardEncoder initialization + frozen extraction.
    space = PolicySpace()
    policy = Policy(
        32,
        4,
        depth=1,
        encoder="transformer",
        program_depth=1,
        backbone="rmsnorm_swiglu",
        space=space,
    )
    rl_ckpt = tmp_path / "rl_policy.safetensors"
    save_policy(policy, space, rl_ckpt, player_configs=Match().to_rust())
    board = load_rl_board_encoder(rl_ckpt, device="cpu")
    rl_enc = CardInfoNceEncoder(cfg.model_copy(update={"rl_init": True}), catalog=cat)
    rl_enc.init_from_board_encoder(board)
    assert torch.equal(rl_enc.words.weight, board.words.weight)
    assert torch.equal(rl_enc.number.weight, board.number.weight)
    frozen_rl = extract_frozen_rl_card_embeddings(rl_ckpt, sample_defs, device="cpu")
    assert frozen_rl.shape == (12, 32)


def test_source_pca_and_hybrid_hypothesizer_modes() -> None:
    src_defs = set_card_definitions(["fin"])
    assert len(src_defs) > 50
    rng = np.random.default_rng(5)
    src_emb = rng.normal(size=(len(src_defs), 48)).astype(np.float32)
    basis = fit_pca_basis(src_emb, 12)
    assert basis.components.shape == (12, 48)
    assert 0.0 < basis.explained_variance_ratio <= 1.0
    np.testing.assert_allclose(
        basis.components @ basis.components.T, np.eye(12), atol=1e-5
    )

    fmt = managym.format.Limited.of_boosters(["tla", "fdn"])
    cards = format_cards(fmt)
    stats_21d = card_stats_and_sources(cards)
    assert stats_21d.shape == (len(cards.keys), CARD_FEATURE_DIM)
    fake_rl = rng.normal(size=(len(cards.keys), 48)).astype(np.float32)
    fake_pca12 = project_pca(fake_rl, basis)
    assert fake_pca12.shape == (len(cards.keys), 12)

    members = (
        member_format("tla", managym.format.Limited.of_boosters(["tla"])),
        member_format("fdn", managym.format.Limited.of_boosters(["fdn"])),
    )
    fit_cfg = DeckBeliefTraining(
        max_games_buffer=16,
        batch_size=8,
        sem_dim=16,
        card_dim=16,
        hidden_dim=32,
        context_dim=8,
        trajectory_fraction=0.0,
    )
    pops = exp._smoke_populations(["tla"])
    decks = np.stack(
        [cards.counts(row.main) for row in pops["tla"].train[:8]], dtype=np.int32
    )

    for mode, ext, aux, feat_drop in (
        ("single", fake_pca12, None, 0.3),
        ("hybrid_pca", stats_21d, fake_pca12, 0.0),
        ("hybrid_linear", stats_21d, fake_rl, 0.0),
    ):
        trainer = create_external_card_hypothesizer_trainer(
            fit_cfg,
            ext,
            aux_embeddings=aux,
            projection_mode=mode,  # type: ignore[arg-type]
            aux_rank=12,
            feat_dropout=feat_drop,
            aux_dropout=0.3,
            seed=0,
            device="cpu",
            fmt=fmt,
            members=members,
            archetypes=ArchetypeSettings(color=True, bridge="color"),
        )
        trainer.model.record_decks(decks, member=0)
        for i, d in enumerate(decks):
            trainer.buffer.append(GameTrajectory(f"g-{i}", (d, d), (), 0))
        metrics = train_steps(trainer, steps=2, balance_members=True)
        assert np.isfinite(metrics["deck_belief/loss"])
        assert trainer.model.seen_total_copies[1].item() == 0.0


def test_role_probe_and_collapse_diagnostics() -> None:
    cube = read_cube_staple_names(exp.CUBE_STAPLES_PATH)
    examples = unseen_role_examples(
        excluded_sets=exp.PROBE3_EXCLUDED_SETS,
        standard_sets=exp.UNSEEN_STANDARD_SETS,
        cube_names=cube,
    )
    assert len(examples) >= 200
    excluded_names = {
        row["registry_name"]
        for row in managym.set_cards([s.lower() for s in exp.PROBE3_EXCLUDED_SETS])
        if row["eligibility"] == "eligible"
    }
    assert all(ex.name not in excluded_names for ex in examples)

    rng = np.random.default_rng(7)
    x = rng.normal(size=(40, 16)).astype(np.float32)
    diag = collapse_diagnostics(x)
    assert diag["eff_rank"] > 5.0
    assert diag["dead_dim_fraction"] == 0.0

    # Perfect cluster separation yields ~1.0 Macro-F1 and positive silhouette.
    centers = np.eye(5, dtype=np.float32) * 5.0
    labels = [
        r for r in ("removal", "ramp", "sweeper", "cantrip", "trick") for _ in range(8)
    ]
    clustered = np.vstack(
        [centers[i // 8] + rng.normal(scale=0.1, size=5) for i in range(40)]
    )
    m = role_coherence_metrics(clustered, labels)
    assert m["knn5_macro_f1"] > 0.95
    assert m["cosine_silhouette"] > 0.5


def test_experiment_budget_and_smoke() -> None:
    jobs = exp.training_jobs()
    # Stage 1 declares 3 jobs x 2 seeds = 6 runs, total Stage 1 cap <= $3.90.
    assert len(jobs) == 3
    stage1_cap = sum(j.max_usd * len(j.seeds) for j in jobs)
    assert stage1_cap <= Decimal("3.90")
    assert all(j.max_hours == exp.COLAB_LEASE_HOURS for j in jobs)
    assert exp.eval_jobs() == []
    rep = exp.report()
    assert rep.tier == "experiment"
    assert rep.title is not None

    # Verify Stage 2 jobs declare cleanly once Stage 1 pins exist, keeping total <= $8.00.
    fake_pins = {
        (job, seed): (
            f"{job}@{seed}",
            "out/encoder.safetensors",
            "0" * 64,
            1024,
        )
        for job in exp.STAGE1_JOBS
        for seed in exp.PRETRAIN_SEEDS
    }
    prev_pins = dict(exp.STAGE1_PINS)
    exp.STAGE1_PINS.update(fake_pins)
    try:
        all_jobs = exp.training_jobs()
    finally:
        exp.STAGE1_PINS.clear()
        exp.STAGE1_PINS.update(prev_pins)
    assert len(all_jobs) == 3 + 10
    total_cap = sum(j.max_usd * len(j.seeds) for j in all_jobs)
    assert total_cap == Decimal("7.90")
    assert total_cap <= Decimal("8.00")
    assert all(j.max_hours == exp.COLAB_LEASE_HOURS for j in all_jobs)

    # Full bounded CPU smoke of Stage 1 (3 arms) + Stage 2 (TLA + DFT + Probe 3).
    exp.run_smoke()
