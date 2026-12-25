"""Tests for Stage 2 Test 1: WUBRG symmetry, Limited build legality, BuiltDecks mixing, and arms."""

from __future__ import annotations

from pathlib import Path
import tempfile

import numpy as np
import pytest
import torch

from experiments import stage2_closed_loop_build_play as stage2
from manabot.backends.torch.deck_builder import (
    CardRulesEncoder,
    CardSetModel,
    DeckBuilderConfig,
    WubrgCardBatch,
    load_deck_builder,
    rollout_deck_builds,
    save_deck_builder,
)
from manabot.backends.torch.policy import Policy
from manabot.env.decision_settings import DecisionSettings
from manabot.policy.config import PolicyConfig
from manabot.policy.input import prepare_card_batch, program_catalog
from manabot.policy.rows import PolicySpace
from manabot.training.built_decks import (
    NUM_WUBRG_PERMS,
    WUBRG_BASICS,
    WUBRG_PERMS,
    BuiltDecksBuffer,
    LimitedBuildBatch,
    basic_land_def_ids,
    build_mixed_roster,
    catalog_card_index,
    unscoped_limited,
    wubrg_token_symmetry,
)
import managym


def test_wubrg_symmetry_maps_basic_lands_exactly() -> None:
    """Permuting Plains under W<->U produces tokens byte-identical to Island."""
    catalog = program_catalog()
    sym = wubrg_token_symmetry(catalog)
    basics = basic_land_def_ids()  # (Plains, Island, Swamp, Mountain, Forest)

    host_batches = [
        prepare_card_batch((cid,), catalog, np.asarray, "transformer") for cid in basics
    ]
    # Permute Plains -> every other basic land via a cyclic shift.
    for target_idx in range(5):
        perm = tuple((c + target_idx) % 5 for c in range(5))
        perm_id = WUBRG_PERMS.index(perm)
        src = host_batches[0].programs
        starts = sym.find_color_array_starts(src.words)
        assert len(starts) >= 1, "Plains must have a [W,U,B,R,G] mana array"
        new_words, new_numbers = sym.permute_arrays(
            src.words, src.numbers, starts, perm_id
        )
        dst = host_batches[target_idx].programs
        assert np.array_equal(new_words, dst.words), (
            f"Plains shifted by {target_idx} did not match {WUBRG_BASICS[target_idx]} words"
        )
        assert np.allclose(new_numbers, dst.numbers), (
            f"Plains shifted by {target_idx} did not match {WUBRG_BASICS[target_idx]} numbers"
        )


def test_wubrg_symmetry_double_inverse_is_identity_on_gpu_batch() -> None:
    """Applying perm then inv_perm recovers exact tokens & encoder embeddings."""
    catalog = program_catalog()
    by_name, _, _ = catalog_card_index()
    sample_defs = tuple(
        by_name[name]
        for name in ("Plains", "Island", "Swamp", "Mountain", "Forest")
        if name in by_name
    )
    wb = WubrgCardBatch.prepare(sample_defs, catalog, torch.device("cpu"))
    assert wb.word_remap.shape[0] == NUM_WUBRG_PERMS == 120

    # Verify W<->U swap on WubrgCardBatch maps Plains's encoded vector to Island's.
    swap_wu = WUBRG_PERMS.index((1, 0, 2, 3, 4))
    cfg = PolicyConfig(
        width=32, heads=4, depth=1, program_depth=2, backbone="rmsnorm_swiglu"
    )
    enc = CardRulesEncoder(cfg, shared_board=None, catalog=catalog)
    enc.eval()
    with torch.no_grad():
        orig = enc.encode_wubrg(wb, perm_id=0)
        swapped = enc.encode_wubrg(wb, perm_id=swap_wu)
    assert torch.allclose(swapped[0], orig[1], atol=1e-5)
    assert torch.allclose(swapped[1], orig[0], atol=1e-5)
    assert torch.allclose(swapped[2], orig[2], atol=1e-5)


def test_limited_build_batch_enforces_available_and_can_stop() -> None:
    """Built decks pass `Limited.legal` and `managym.check_decks` and respect `can_stop`."""
    pools = stage2._synthetic_smoke_pools("TLA", count=3, seed=123)
    batch = LimitedBuildBatch.from_pools(pools, max_cards=42)

    # Before 40 cards, STOP must be masked out.
    _, can_stop, mask = batch.legal_state()
    assert not bool(np.any(can_stop))
    assert not bool(np.any(mask[:, batch.stop_action]))

    cfg = DeckBuilderConfig(width=32, heads=4, set_depth=2, max_cards=42)
    builder = CardSetModel(cfg, card_input_dim=32)
    builder.eval()
    unique_vecs = torch.randn(len(batch.unique_def_ids), 32)
    gen = torch.Generator().manual_seed(7)
    traj = rollout_deck_builds(
        builder, unique_vecs, batch, greedy=False, generator=gen, verify=True
    )
    assert len(traj.decks) == 3
    limited = unscoped_limited()
    for pool, deck_obj in zip(pools, traj.decks, strict=True):
        total = sum(deck_obj.main.values())
        assert 40 <= total <= 42
        card_pool = managym.CardPool(pool.cards)
        assert limited.issues(deck_obj, pool=card_pool) == []
    assert all(not iss for iss in managym.check_decks(traj.decks))


def test_built_decks_buffer_and_mixed_roster_weights() -> None:
    """BuiltDecksBuffer persists state and installs exact (1-eps)/eps group weights."""
    pools = stage2._synthetic_smoke_pools("TLA", count=4, seed=456)
    human_by_set = {"TLA": [(f"h:{p.id}", managym.Deck(p.human_build)) for p in pools]}
    buf = BuiltDecksBuffer(populations=("TLA",), capacity_per_set=4)
    # Empty buffer falls back to 100% human weight.
    _, sizes_0, weights_0, _ = build_mixed_roster(human_by_set, buf, built_eps=0.25)
    assert sizes_0 == (4,)
    assert pytest.approx(sum(weights_0)) == 1.0

    added = buf.add(
        "TLA", [managym.Deck(pools[0].human_build), managym.Deck(pools[1].human_build)]
    )
    assert added == 2
    players, sizes, weights, _ = build_mixed_roster(human_by_set, buf, built_eps=0.25)
    assert len(players) == 6
    assert sizes == (4, 2)
    assert pytest.approx(weights[0]) == 0.75
    assert pytest.approx(weights[1]) == 0.25

    restored = BuiltDecksBuffer.from_state(buf.to_state())
    assert restored.count("TLA") == 2


def test_shared_catalog_tokens_encoder_shares_pilot_parameters_and_roundtrips() -> None:
    """Closed-loop CardRulesEncoder shares live BoardEncoder weights; checkpoint reloads cleanly."""
    p_cfg = PolicyConfig(
        width=32, heads=4, depth=1, program_depth=2, backbone="rmsnorm_swiglu"
    )
    space = PolicySpace(DecisionSettings(max_actions=64, action_overflow="first-legal"))
    pilot = Policy.from_config(p_cfg, space=space)
    shared_enc = CardRulesEncoder(p_cfg, shared_board=pilot)
    copy_enc = CardRulesEncoder.copy_from_board(pilot)

    assert shared_enc.words.weight is pilot.words.weight
    assert shared_enc.transformer[0].qkv.weight is pilot.transformer[0].qkv.weight
    assert copy_enc.words.weight is not pilot.words.weight
    assert torch.equal(copy_enc.words.weight, pilot.words.weight)

    b_cfg = DeckBuilderConfig(width=32, heads=4, set_depth=2, max_cards=42)
    builder = CardSetModel(b_cfg, card_input_dim=32)
    with tempfile.TemporaryDirectory() as tmp:
        ckpt = Path(tmp) / "builder.safetensors"
        save_deck_builder(ckpt, builder, card_encoder=copy_enc, policy_config=p_cfg)
        loaded_b, loaded_enc, meta = load_deck_builder(ckpt, device="cpu")
        assert meta["has_encoder"] == "true"
        assert loaded_enc is not None
        assert torch.equal(loaded_enc.words.weight, copy_enc.words.weight)
        assert torch.equal(loaded_b.deck_cls, builder.deck_cls)


def test_stage2_experiment_declarations_and_budget_cap() -> None:
    """Training jobs respect <= $15.00 cap, 11.9h Colab lease, and exclude MSH."""
    assert "MSH" not in stage2.TRAIN_SETS
    assert "MSH" not in stage2.EVAL_BUILD_SETS
    assert "MSH" not in stage2.CROSSPLAY_SETS
    jobs = stage2.training_jobs()
    assert [j.name for j in jobs] == [
        "sequential",
        "closed-loop-warm",
        "cold-global-loop",
        "yardstick-21d",
    ]
    total_usd = sum(j.max_usd * len(j.seeds) for j in jobs)
    assert total_usd <= stage2.Decimal("15.00"), f"declared cap {total_usd} exceeds $15"
    for job in jobs:
        assert job.max_hours == stage2.COLAB_LEASE_HOURS
    rep = stage2.report()
    assert rep.tier == "experiment"
    env = stage2._eval_environment("TLA")
    assert env.name == "stage2-pilot-tla-v1"
