"""Tests for macro-archetype partitioning and internal multi-policy league loops."""

from __future__ import annotations

from pathlib import Path

import numpy as np
import pytest

from manabot.belief.deck_stats import COLOR_DIM
from manabot.policy.config import PolicyConfig
from manabot.recipes.builders import gray_ogre_self_play
from manabot.training.archetype_cells import (
    ARCHETYPES,
    PROFILE_BY_ARCHETYPE,
    PROFILE_BY_GUILD,
    PROFILE_NATURAL,
    STAGE1B_GUILDS,
    build_archetype_partition,
    build_guild_partition,
    standardized_deck_coords,
)
from manabot.training.decks import UniformDecks
from manabot.training.learning import (
    DampedPolicyLearning,
    LearnerDecisionSchedule,
    WsdSchedule,
)
from manabot.training.loops.league import (
    CoevolutionAgent,
    CoevolutionLeague,
    DeckProfileRouting,
    EntropyPulse,
    PoolLeague,
    PoolOpponent,
    allocate_paired_streams,
    coevolution_league,
    pfsp_weights,
    pool_league,
)
from manabot.training.loops.self_play import (
    CLOCKS,
    Counts,
    SelfPlay,
    create,
    write_policy,
)
from manabot.training.state.game_errors import GameErrorPolicy
import managym
from tests.fixtures.training_records import recording


def _synthetic_profiles(n: int, seed: int) -> np.ndarray:
    rng = np.random.default_rng(seed)
    rows = np.zeros((n, COLOR_DIM + 8), dtype=np.float32)
    rows[:, :COLOR_DIM] = rng.dirichlet(np.ones(COLOR_DIM), size=n)
    rows[:, COLOR_DIM] = 17.0 / 40.0
    creatures = rng.uniform(0.20, 0.45, size=n)
    spells = np.clip(0.575 - creatures, 0.05, 0.35)
    rows[:, COLOR_DIM + 1] = creatures
    rows[:, COLOR_DIM + 2] = spells
    mv_dist = rng.dirichlet([1.0, 2.5, 2.5, 2.0, 1.5], size=n)
    rows[:, COLOR_DIM + 3 :] = mv_dist
    return rows


def test_archetype_partition_balances_sets_and_profiles() -> None:
    train_profiles = {
        "FDN": _synthetic_profiles(90, 1),
        "TLA": _synthetic_profiles(60, 2),
    }
    partition = build_archetype_partition(train_profiles)
    assert partition.populations == ("FDN", "TLA")
    assert len(partition.groups) == 6
    assert partition.group_families == (0, 0, 0, 1, 1, 1)

    natural = partition.natural_weights()
    assert pytest.approx(sum(natural), abs=1e-6) == 1.0
    assert pytest.approx(sum(natural[:3]), abs=1e-6) == 0.5
    assert pytest.approx(sum(natural[3:]), abs=1e-6) == 0.5

    aggro_w = partition.specialist_weights("aggro", focus=0.80)
    assert pytest.approx(sum(aggro_w), abs=1e-6) == 1.0
    # Each set gets 0.5 total, with 80% of that set on aggro -> 0.40 per set.
    assert pytest.approx(aggro_w[0], abs=1e-6) == 0.40
    assert pytest.approx(aggro_w[3], abs=1e-6) == 0.40

    profiles = partition.weight_profiles(focus=0.80)
    assert len(profiles) == 4
    assert profiles[PROFILE_NATURAL] == natural
    assert profiles[PROFILE_BY_ARCHETYPE["aggro"]] == aggro_w

    held = _synthetic_profiles(30, 99)
    labels = partition.classify("FDN", held)
    assert len(labels) == 30
    assert set(labels) <= set(ARCHETYPES)


def test_pfsp_weights_and_paired_stream_allocation() -> None:
    weights = pfsp_weights([0.8, 0.5, 0.2], power=2.0, uniform_floor=0.20)
    assert pytest.approx(sum(weights), abs=1e-6) == 1.0
    # Harder opponent (0.2 learner winrate) gets highest share.
    assert weights[2] > weights[1] > weights[0] > 0.0

    owners = allocate_paired_streams(12, [0.5, 0.35, 0.15])
    assert len(owners) == 12
    # Every even/odd pair shares the same opponent for exact 50/50 play/draw.
    for i in range(0, 12, 2):
        assert owners[i] == owners[i + 1]
    assert set(owners) == {0, 1, 2}


def test_entropy_pulse_decays_to_base_learning() -> None:
    base = DampedPolicyLearning(
        gradient="damped_policy",
        tau_scale=0.01,
        collection_kl=0.10,
        decision_schedule=LearnerDecisionSchedule(transitions=1000),
    )
    pulse = EntropyPulse(window_transitions=100, tau_boost=3.0, collection_kl_scale=0.5)
    at_start = pulse.apply(base, learner_transitions=0)
    assert pytest.approx(at_start.tau_scale, rel=1e-6) == 0.03
    assert pytest.approx(at_start.collection_kl, rel=1e-6) == 0.05
    at_mid = pulse.apply(base, learner_transitions=50)
    assert pytest.approx(at_mid.tau_scale, rel=1e-6) == 0.02
    assert pytest.approx(at_mid.collection_kl, rel=1e-6) == 0.075
    at_end = pulse.apply(base, learner_transitions=100)
    assert at_end.tau_scale == base.tau_scale
    assert at_end.collection_kl == base.collection_kl


def _fixture_self_play(streams: int = 6) -> tuple[SelfPlay, DeckProfileRouting]:
    decks = UniformDecks(
        decks=(
            managym.Deck({"Mountain": 8, "Gray Ogre": 8}),
            managym.Deck({"Mountain": 9, "Gray Ogre": 7}),
            managym.Deck({"Forest": 8, "Llanowar Elves": 8}),
            managym.Deck({"Forest": 9, "Llanowar Elves": 7}),
            managym.Deck({"Mountain": 7, "Gray Ogre": 9}),
            managym.Deck({"Forest": 7, "Llanowar Elves": 9}),
        ),
        entry_ids=(
            "FDN-aggro:0",
            "FDN-midrange:1",
            "FDN-control:2",
            "TLA-aggro:3",
            "TLA-midrange:4",
            "TLA-control:5",
        ),
        group_sizes=(1, 1, 1, 1, 1, 1),
        sampling="uniform-independent-v1",
        decklists="closed",
    )
    routing = DeckProfileRouting(
        group_families=(0, 0, 0, 1, 1, 1),
        weight_profiles=(
            (1 / 6, 1 / 6, 1 / 6, 1 / 6, 1 / 6, 1 / 6),  # natural
            (0.40, 0.05, 0.05, 0.40, 0.05, 0.05),  # aggro
            (0.05, 0.40, 0.05, 0.05, 0.40, 0.05),  # midrange
            (0.05, 0.05, 0.40, 0.05, 0.05, 0.40),  # control
        ),
        same_family_prob=1.0,
        same_group_prob=0.0,
        swap_odd_slots=True,
    )
    base = gray_ogre_self_play(horizon=2)
    settings = base.model_copy(
        update={
            "match": None,
            "deck_source": decks,
            "policy": PolicyConfig(
                width=32,
                heads=2,
                depth=1,
                encoder="transformer",
                card_frames=False,
                program_depth=1,
                mlp_mult=2,
                backbone="rmsnorm_swiglu",
            ),
            "learning": DampedPolicyLearning(
                gradient="damped_policy",
                decision_schedule=LearnerDecisionSchedule(transitions=1024),
                wsd_schedule=WsdSchedule(peak_lr=5e-5, final_lr=1e-5),
                minibatch_rows=4,
                warmup_transitions=0,
                tau_scale=0.007,
                tau_power=0.0,
                ema=0.99,
                ema_warmup=True,
            ),
            "batch_closure": "exact-quota",
            "transitions": 2,
            "streams": streams,
            "workers": 1,
            "threads": 1,
            "checkpoint_every": 1,
            "checkpoint_weights": "ema",
            "checkpoint_learner": False,
            "game_errors": GameErrorPolicy(recover_capacity=True),
        }
    )
    return settings, routing


def _write_fixture_checkpoint(settings: SelfPlay, path: Path) -> Path:
    learner, ema = create(settings, seed=101)
    assert ema is not None
    return write_policy(ema, settings, Counts(), path, "ema", seed=101)


def test_pool_league_trains_checkpoints_and_resumes(tmp_path: Path) -> None:
    settings, routing = _fixture_self_play(streams=4)
    frozen_path = _write_fixture_checkpoint(settings, tmp_path / "anchor.safetensors")
    league = PoolLeague(
        self_play=settings,
        routing=routing,
        learner_deck_profile=1,
        opponents=(
            PoolOpponent(name="self", deck_profile=0, checkpoint=None, fixed_share=0.5),
            PoolOpponent(
                name="anchor", deck_profile=0, checkpoint=frozen_path, fixed_share=None
            ),
        ),
        lag_every=1,
        max_lagged=2,
        entropy_pulse=EntropyPulse(
            window_transitions=16, tau_boost=3.0, collection_kl_scale=0.5
        ),
    )

    with recording(
        clocks=CLOCKS,
        experiment="test_league",
        run="pool@1",
        directory=tmp_path / "runs",
        seed=40902,
    ) as run:
        ckpt1 = pool_league(league, run, updates=1)
        assert ckpt1.exists()
        run_out = run.out
    assert (run_out / "state").exists()

    # Resume to update 2 from saved state.
    with recording(
        clocks=CLOCKS,
        experiment="test_league",
        run="pool@1",
        directory=tmp_path / "runs",
        seed=40902,
        resume=True,
    ) as run:
        ckpt2 = pool_league(league, run, updates=2)
        assert ckpt2.exists()
        assert "00000002-ema.safetensors" in ckpt2.name


def test_coevolution_league_trains_three_specialists_and_resumes(
    tmp_path: Path,
) -> None:
    settings, routing = _fixture_self_play(streams=12)
    anchor_path = _write_fixture_checkpoint(settings, tmp_path / "anchor.safetensors")
    league = CoevolutionLeague(
        self_play=settings,
        routing=routing,
        agents=(
            CoevolutionAgent(name="aggro", pretrained=anchor_path, deck_profile=1),
            CoevolutionAgent(name="midrange", pretrained=anchor_path, deck_profile=2),
            CoevolutionAgent(name="control", pretrained=anchor_path, deck_profile=3),
        ),
        self_mirror_prob=0.20,
    )

    with recording(
        clocks=CLOCKS,
        experiment="test_league",
        run="coev@1",
        directory=tmp_path / "runs",
        seed=40902,
    ) as run:
        ckpts1 = coevolution_league(league, run, updates=1)
        assert set(ckpts1) == {"aggro", "midrange", "control"}
        assert all(path.exists() for path in ckpts1.values())

    with recording(
        clocks=CLOCKS,
        experiment="test_league",
        run="coev@1",
        directory=tmp_path / "runs",
        seed=40902,
        resume=True,
    ) as run:
        ckpts2 = coevolution_league(league, run, updates=2)
        assert all(
            "00000002-" in path.name and path.exists() for path in ckpts2.values()
        )


def test_guild_partition_and_standardized_deck_coords() -> None:
    train_profiles = {
        "FDN": _synthetic_profiles(200, 11),
        "TLA": _synthetic_profiles(200, 22),
    }
    partition = build_guild_partition(train_profiles, target_guilds=STAGE1B_GUILDS)
    assert partition.populations == ("FDN", "TLA")
    natural = partition.natural_weights()
    assert pytest.approx(sum(natural), abs=1e-6) == 1.0
    fdn_total = sum(
        w for g, w in zip(partition.groups, natural, strict=True) if g.family == 0
    )
    assert pytest.approx(fdn_total, abs=1e-6) == 0.5

    profiles = partition.weight_profiles(target_guilds=STAGE1B_GUILDS, focus=0.80)
    assert len(profiles) == 1 + len(STAGE1B_GUILDS)
    for guild in STAGE1B_GUILDS:
        w = profiles[PROFILE_BY_GUILD[guild]]
        assert pytest.approx(sum(w), abs=1e-6) == 1.0
        target_mass = sum(
            weight
            for g, weight in zip(partition.groups, w, strict=True)
            if g.guild == guild
        )
        assert pytest.approx(target_mass, abs=1e-6) == 0.80

    color, macro = standardized_deck_coords(train_profiles["FDN"])
    assert color.shape == (200, COLOR_DIM)
    assert macro.shape == (200, 7)
