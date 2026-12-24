"""Tests for Card-JEPA internal encoders, probes, and experiment declarations."""

from __future__ import annotations

from decimal import Decimal
from pathlib import Path

import numpy as np
import torch

from experiments import card_jepa as exp
from manabot.backends.torch.card_jepa import (
    CardJepaConfig,
    CardJepaSystem,
    CardProgramEncoder,
    build_deck_dataset,
    collect_sealed_heuristic_transitions,
    load_card_encoder,
    sample_deck_jepa_batch,
    sample_dynamics_jepa_batch,
    save_card_encoder,
)
from manabot.backends.torch.card_jepa_probes import (
    CardSetModel,
    ExternalEncoderDeckHypothesizer,
    swap_ranking_metrics,
)
from manabot.belief.card_features import (
    CARD_FEATURE_DIM,
    DECK_SUMMARY_DIM,
    card_stats_and_sources,
    collapse_diagnostics,
    legal_one_card_swaps,
    read_cube_staple_names,
    role_coherence_metrics,
    summarize_with_sources,
    unseen_role_examples,
    verify_limited_build,
)
from manabot.belief.deck_belief import format_cards
from manabot.belief.deck_hypothesis import ArchetypeSettings, member_format
import managym


def test_card_stats_and_colored_sources() -> None:
    fmt = managym.format.Limited.of_boosters(["tla"])
    cards = format_cards(fmt)
    table = card_stats_and_sources(cards)
    assert table.shape == (len(cards.names), CARD_FEATURE_DIM)

    mountain = cards.names.index("Mountain")
    # Mountain is a red basic land producing R (source_r index = 13 + 3 = 16).
    assert table[mountain, 5] == 1.0  # land
    assert table[mountain, 16] == 1.0  # source_r
    assert table[mountain, 19] == 1.0  # is_basic

    deck = np.zeros((1, len(cards.names)), dtype=np.int32)
    deck[0, mountain] = 17
    summary = summarize_with_sources(cards, deck)
    assert summary.shape == (1, DECK_SUMMARY_DIM)
    assert np.isclose(summary[0, 16], 1.0)  # 17 red sources / 17


def test_zero_card_id_encoder_and_checkpoint_roundtrip(tmp_path: Path) -> None:
    cfg = CardJepaConfig(
        width=32, heads=4, program_depth=1, mlp_mult=2, deck_depth=1, board_depth=1
    )
    enc = CardProgramEncoder(cfg)
    # Encode arbitrary unseen catalog definitions purely from CatalogTokens.
    defs = (0, 5, 17, 42, 100)
    out1 = enc.encode_all(defs)
    assert out1.shape == (len(defs), 32)
    assert np.isfinite(out1).all()

    ckpt = tmp_path / "enc.safetensors"
    save_card_encoder(enc, ckpt, extra={"mode": "deck-jepa"})
    loaded, extra = load_card_encoder(ckpt, device="cpu")
    assert extra["mode"] == "deck-jepa"
    out2 = loaded.encode_all(defs)
    np.testing.assert_allclose(out1, out2, atol=1e-5)


def test_strict_holdout_disjointness() -> None:
    pre = set(exp.JEPA_PRETRAIN_SETS)
    e0_sets = set(exp.E0_SETS)
    unseen = set(exp.UNSEEN_STANDARD_SETS)
    assert pre.isdisjoint(e0_sets)
    assert pre.isdisjoint(unseen)
    assert "MSH" not in pre
    assert "MSH" not in exp.SWAP_SETS
    assert "MSH" not in unseen

    cube_names = read_cube_staple_names(exp.CUBE_STAPLES_PATH)
    examples = unseen_role_examples(
        excluded_sets=exp.PROBE3_EXCLUDED_SETS,
        standard_sets=exp.UNSEEN_STANDARD_SETS,
        cube_names=cube_names,
    )
    assert len(examples) >= 100
    roles = {ex.role for ex in examples}
    assert roles == {"removal", "ramp", "sweeper", "cantrip", "trick"}
    excluded_cards = {
        row["registry_name"]
        for row in managym.set_cards([s.lower() for s in exp.PROBE3_EXCLUDED_SETS])
        if row["eligibility"] == "eligible"
    }
    assert all(ex.name not in excluded_cards for ex in examples)


def test_deck_and_dynamics_jepa_steps() -> None:
    cfg = CardJepaConfig(
        width=32, heads=4, program_depth=1, mlp_mult=2, deck_depth=1, board_depth=1
    )
    decks_by_set = {"TMT": exp._smoke_decks_for_set("TMT", 16, seed=1)}
    dataset = build_deck_dataset(decks_by_set)
    rng = np.random.default_rng(0)

    system = CardJepaSystem(cfg, use_dynamics=True)
    deck_batch = sample_deck_jepa_batch(dataset, rng, batch_size=4)
    d_pred, d_var, d_cov, d_cos = system.deck_loss(deck_batch)
    assert torch.isfinite(d_pred) and torch.isfinite(d_var) and torch.isfinite(d_cov)
    assert -1.01 <= float(d_cos.detach()) <= 1.01

    store = collect_sealed_heuristic_transitions(("TMT",), games_per_set=2, seed=42)
    assert len(store) > 0
    dyn_batch = sample_dynamics_jepa_batch(store, rng, batch_size=min(8, len(store)))
    p_pred, p_var, p_cov, p_cos = system.dynamics_loss(dyn_batch)
    assert torch.isfinite(p_pred) and torch.isfinite(p_var) and torch.isfinite(p_cov)

    total = d_pred + 0.25 * d_var + 0.04 * d_cov + 0.5 * p_pred
    total.backward()
    assert system.online_encoder.words.weight.grad is not None
    assert system.target_encoder.words.weight.grad is None
    system.step_ema(0.99)


def test_external_encoder_hypothesizer_dot_and_cross_attn() -> None:
    tla_fmt = managym.format.Limited.of_boosters(["tla"])
    fdn_fmt = managym.format.Limited.of_boosters(["fdn"])
    union_fmt = managym.format.Limited.of_boosters(["tla", "fdn"])
    cards = format_cards(union_fmt)
    members = (member_format("tla", tla_fmt), member_format("fdn", fdn_fmt))
    ext = card_stats_and_sources(cards)

    for mode in ("dot", "cross_attn"):
        model = ExternalEncoderDeckHypothesizer(
            union_fmt,
            ext,
            readout_mode=mode,  # type: ignore[arg-type]
            members=members,
            archetypes=ArchetypeSettings(color=True, bridge="color"),
            sem_dim=16,
            card_dim=32,
            hidden_dim=64,
            context_dim=16,
            cross_attn_heads=4,
        )
        # Scratch GRU must stay frozen.
        assert not any(p.requires_grad for p in model.card_encoder.parameters())
        known = torch.zeros((2, model.num_cards))
        known[0, 0] = 2.0
        sampled = torch.zeros_like(known)
        remaining = torch.tensor([38.0, 40.0])
        caps = torch.ones_like(known) * 4.0
        logits, readout = model.forward_prediction(
            known, sampled, remaining, caps, member=0
        )
        assert logits.shape == (2, model.num_cards)
        assert readout is not None
        legal_vals = logits[0, model.member_mask[0]]
        assert torch.isfinite(legal_vals).all()
        legal_vals.sum().backward()
        assert model.ext_proj[1].weight.grad is not None


def test_legal_one_card_swaps_and_card_set_permutation_invariance() -> None:
    pools = exp._smoke_pools_for_swaps("TLA", count=10, seed=123)
    swaps = legal_one_card_swaps(pools, "TLA", count=4, seed=7, verify_with_build=True)
    assert len(swaps) == 4
    fmt = managym.format.Limited.of_boosters(["tla"])
    by_id = {p.id: p for p in pools}
    for swap in swaps:
        pool = by_id[swap.pool_id]
        assert verify_limited_build(fmt, pool.cards, swap.base_main)
        assert verify_limited_build(fmt, pool.cards, swap.alt_main)
        assert sum(swap.base_main.values()) == sum(swap.alt_main.values())
        assert swap.cut_card != swap.add_card

    # Permutation invariance of CardSetModel.
    model = CardSetModel(ext_dim=16, width=32, heads=4, depth=1).eval()
    vecs = torch.randn(1, 5, 16)
    copies = torch.tensor([[1, 2, 1, 3, 1]])
    valid = torch.ones(1, 5, dtype=torch.bool)
    perm = torch.tensor([3, 0, 4, 1, 2])
    with torch.inference_mode():
        s1 = model(vecs, copies, valid)
        s2 = model(vecs[:, perm], copies[:, perm], valid[:, perm])
    torch.testing.assert_close(s1, s2, atol=1e-5, rtol=1e-5)

    # Swap ranking & collapse/role metrics sanity.
    rm = swap_ranking_metrics(
        np.array([0.5, -0.3, 0.2, -0.8]), np.array([0.1, -0.1, -0.02, -0.2])
    )
    assert rm["swap_sign_acc"] == 0.75
    assert rm["clear_swap_sign_acc"] == 1.0

    rng = np.random.default_rng(0)
    centers = np.eye(8)[:3] * 4.0
    clustered = np.vstack([rng.normal(loc=c, scale=0.2, size=(10, 8)) for c in centers])
    diag = collapse_diagnostics(clustered)
    assert diag["eff_rank"] > 1.0 and diag["dead_dim_fraction"] == 0.0
    coh = role_coherence_metrics(clustered, ["a"] * 10 + ["b"] * 10 + ["c"] * 10)
    assert coh["knn5_acc"] == 1.0


def test_card_jepa_experiment_declarations_and_budget() -> None:
    jobs = exp.training_jobs(None)
    assert [j.name for j in jobs[:2]] == ["jepa-deck", "jepa-deck-dyn"]
    assert all(j.max_hours == exp.COLAB_LEASE_HOURS for j in jobs)
    stage1_usd = sum(j.max_usd * len(j.seeds) for j in jobs[:2])
    assert stage1_usd == Decimal("5.00")

    evals = exp.eval_jobs(None)
    assert [j.tournament.name for j in evals] == [
        "swap-games-tla",
        "swap-games-fdn",
        "swap-games-dft",
    ]
    eval_usd = sum(j.max_usd for j in evals)
    # Full declared ceiling across Stage 1 ($5) + Stage 2a ($8) + Stage 2b ($1.50) + Stage 3 ($0.45) <= $15.00.
    assert stage1_usd + Decimal("8.00") + Decimal("1.50") + eval_usd <= Decimal("15.00")

    rep = exp.report()
    assert rep.tier == "experiment"
    assert rep.body is not None

    # Verify Stage 2a E0 input staging names match `e0.corpus_populations` (`tla_pools.json`).
    from types import SimpleNamespace

    from etude.checkpoints import CheckpointRecord
    from etude.records import ArtifactRef

    fake_runs = []
    for launch in ("jepa-deck", "jepa-deck-dyn"):
        for seed in exp.PRETRAIN_SEEDS:
            ckpt = CheckpointRecord(
                experiment="card_jepa",
                run=f"{launch}@{seed}",
                ordinal=1,
                file="out/card_encoder_ema.safetensors",
                at={"fit_steps": 10_000.0},
                role="encoder",
                artifact=ArtifactRef(
                    uri=f"r2://manabot/jobs/card_jepa/{launch}@{seed}/out/card_encoder_ema.safetensors",
                    sha256="0" * 64,
                    size_bytes=1234,
                ),
            )
            fake_runs.append(
                SimpleNamespace(launch=launch, seed=seed, final=ckpt)
            )
    full_jobs = exp.training_jobs(SimpleNamespace(runs=tuple(fake_runs)))  # type: ignore[arg-type]
    e0_tla = next(j for j in full_jobs if j.name == "e0-tla-s0")
    assert "tla_pools.json" in {inp.name for inp in e0_tla.inputs}
    total_train_usd = sum(j.max_usd * len(j.seeds) for j in full_jobs)
    assert total_train_usd + eval_usd <= Decimal("15.00")
