"""Unit and integration tests for family pairing, archetype cells, LP allocation, and exploration reset."""

from __future__ import annotations

from pathlib import Path

from etude.train.tracking import track
import numpy as np
import pytest
import torch

from manabot.backends.torch.learner import Learner
from manabot.backends.torch.policy import Policy
from manabot.env.decision_settings import DecisionSettings
from manabot.env.failures import RecordedVectorEnv
from manabot.policy.config import PolicyConfig
from manabot.policy.rows import PolicySpace, step_buffers
from manabot.training.decks import UniformDecks
from manabot.training.guild_curriculum import build_archetype_cells
from manabot.training.learning import (
    DampedPolicyLearning,
    ExplorationReset,
    LearnerDecisionSchedule,
    WsdSchedule,
)
from manabot.training.loops.self_play import (
    CLOCKS,
    Counts,
    SelfPlay,
    apply_exploration_reset,
    self_play,
)
from manabot.training.lp_allocator import (
    LpAllocator,
    LpAllocatorConfig,
    cap_simplex,
    scores_to_weights,
)
from manabot.training.updates.cohort_telemetry import (
    CohortSums,
    add_cohort_rows,
    group_diagnostics,
)
import managym


def _simple_deck(land: str, creature: str, copies: int = 8) -> managym.Deck:
    return managym.Deck({land: copies, creature: copies})


def _tiny_policy_config() -> PolicyConfig:
    return PolicyConfig(
        width=32,
        heads=2,
        depth=1,
        encoder="transformer",
        card_frames=False,
        program_depth=1,
        mlp_mult=2,
        backbone="rmsnorm_swiglu",
    )


def test_recorded_vector_env_family_pairing_stays_within_family():
    decks = [
        _simple_deck("Mountain", "Gray Ogre", 8),
        _simple_deck("Mountain", "Gray Ogre", 9),
        _simple_deck("Forest", "Llanowar Elves", 8),
        _simple_deck("Forest", "Llanowar Elves", 9),
    ]
    players = [deck.player() for deck in decks]
    for i, player in enumerate(players):
        player.name = f"d{i}"
    env = RecordedVectorEnv(num_envs=8, seed=101, threads=1)
    try:
        env.set_training_decks(
            players,
            "digest-test",
            "uniform-independent-v1",
            (1, 1, 1, 1),
            group_weights=[0.35, 0.15, 0.25, 0.25],
            same_group_prob=0.0,
            group_families=[0, 0, 1, 1],
            same_family_prob=1.0,
        )
        assert env._deck_source is not None
        assert env._deck_source["group_families"] == [0, 0, 1, 1]
        assert env._deck_source["same_family_prob"] == 1.0
        setup = managym.GameSetup([players[0], players[1]], decklists="closed")
        env.set_step_outcomes(step_buffers(8), DecisionSettings())
        env.reset_all_into_buffers(setup)
        configs = env.current_player_configs()
        for game in configs:
            g0 = int(game.players[0].name.removeprefix("d"))
            g1 = int(game.players[1].name.removeprefix("d"))
            assert g0 // 2 == g1 // 2
        env.set_group_weights([0.25, 0.25, 0.25, 0.25])
        assert env._deck_source["group_families"] == [0, 0, 1, 1]
        assert env._deck_source["same_family_prob"] == 1.0
    finally:
        env.close()


def test_build_archetype_cells_splits_only_large_guilds_by_curve():
    # Set A: UW has 10 decks (split into 5 fast + 5 slow), BR has 4 decks (stays `all`).
    # Set B: GR has 8 decks (split into 4 fast + 4 slow).
    def make_profile(pips: tuple[float, ...], mv_idx: int) -> np.ndarray:
        row = np.zeros(13, dtype=np.float32)
        row[:5] = pips
        row[5] = 0.42
        row[6] = 0.35
        row[7] = 0.23
        row[8 + mv_idx] = 1.0
        return row

    set_a = np.stack(
        [
            *(make_profile((0.5, 0.5, 0, 0, 0), mv) for mv in [0, 1, 1, 2, 2, 3, 3, 4, 4, 4]),
            *(make_profile((0, 0, 0.5, 0.5, 0), mv) for mv in [1, 2, 2, 3]),
        ]
    )
    set_b = np.stack(
        [make_profile((0, 0, 0, 0.5, 0.5), mv) for mv in [0, 1, 1, 2, 3, 3, 4, 4]]
    )
    cells = build_archetype_cells({"A": set_a, "B": set_b}, split_threshold=6)
    names = cells.group_names
    assert names == ("A-BR-all", "A-UW-fast", "A-UW-slow", "B-GR-fast", "B-GR-slow")
    assert cells.group_families == (0, 0, 0, 1, 1)
    by_name = {cell.name: cell for cell in cells.cells}
    assert len(by_name["A-BR-all"].members) == 4
    assert len(by_name["A-UW-fast"].members) == 5
    assert len(by_name["A-UW-slow"].members) == 5
    assert by_name["A-UW-fast"].mean_mv < by_name["A-UW-slow"].mean_mv
    assert by_name["B-GR-fast"].mean_mv < by_name["B-GR-slow"].mean_mv
    # Both weight vectors allocate exact 1/2 per set.
    prop_a = sum(w for c, w in zip(cells.cells, cells.proportional_weights, strict=True) if c.family == 0)
    prop_b = sum(w for c, w in zip(cells.cells, cells.proportional_weights, strict=True) if c.family == 1)
    assert prop_a == pytest.approx(0.5)
    assert prop_b == pytest.approx(0.5)
    bal_a = sum(w for c, w in zip(cells.cells, cells.balanced_weights, strict=True) if c.family == 0)
    bal_b = sum(w for c, w in zip(cells.cells, cells.balanced_weights, strict=True) if c.family == 1)
    assert bal_a == pytest.approx(0.5)
    assert bal_b == pytest.approx(0.5)


def test_generalized_cohort_sums_handles_over_128_int16_groups():
    num_groups = 180
    codes = np.array([0, 150, 179, 150, -1], dtype=np.int16)
    sums = CohortSums(cohorts=codes, normalized=None, num_cohorts=num_groups)
    rows = np.arange(len(codes))
    add_cohort_rows(
        sums,
        rows,
        actor_mask=torch.tensor([1.0, 1.0, 0.0, 1.0, 1.0]),
        policy=torch.tensor([0.2, 0.4, 9.0, 0.8, 5.0]),
        value=torch.tensor([0.1, 0.3, 0.5, 0.7, 9.0]),
        entropy=torch.tensor([1.0, 1.2, 1.4, 1.6, 9.0]),
        collection_kl=torch.tensor([0.01, 0.02, 0.03, 0.04, 9.0]),
    )
    diag = group_diagnostics(sums)
    assert set(diag) == {0, 150, 179}
    assert diag[150]["rows"] == 2
    assert diag[150]["actor_rows"] == 2
    assert diag[150]["value_loss"] == pytest.approx(0.5)
    assert diag[150]["policy_loss"] == pytest.approx(0.6)
    assert diag[179]["rows"] == 1
    assert "policy_loss" not in diag[179]


def test_lp_allocator_simplex_cap_and_online_progress_allocation():
    capped = cap_simplex(np.array([0.8, 0.1, 0.05, 0.05]), max_weight=0.4)
    assert capped.sum() == pytest.approx(1.0)
    assert capped.max() <= 0.4 + 1e-12
    assert capped[0] == pytest.approx(0.4)

    weights = scores_to_weights(
        np.array([0.0, 0.0, 0.5, 0.0]),
        np.full(4, 0.25),
        temperature=0.5,
        uniform_floor=0.2,
        max_cell_multiplier=2.0,
    )
    assert weights.sum() == pytest.approx(1.0)
    assert weights.max() <= 0.5 + 1e-12
    assert weights[2] > weights[0]
    assert weights.min() >= 0.05 - 1e-9

    config = LpAllocatorConfig(
        mode="online-loss",
        ema_fast=0.5,
        ema_slow=0.1,
        min_rows_per_update=10,
        warmup_updates=2,
        temperature=1.0,
        uniform_floor=0.20,
        max_cell_multiplier=2.5,
    )
    alloc = LpAllocator(
        config,
        ("FDN-UW-fast", "FDN-UW-slow", "TLA-BR-fast", "TLA-BR-slow"),
        initial_weights=(0.25, 0.25, 0.25, 0.25),
        group_families=(0, 0, 1, 1),
    )
    # Cell 2's value loss drops sharply while others stay flat.
    for u in range(1, 8):
        metrics = {
            0: {"rows": 40, "value_loss": 0.20},
            1: {"rows": 40, "value_loss": 0.20},
            2: {"rows": 40, "value_loss": 0.40 - 0.04 * u},
            3: {"rows": 40, "value_loss": 0.20},
        }
        scalars = alloc.update_from_groups(metrics, update=u)
    w = alloc.weights()
    assert w[2] > w[0] and w[2] > w[1] and w[2] > w[3]
    assert "lp/set_weight/FDN" in scalars
    assert "lp/archetype_weight/fast" in scalars
    # Round-trip state restoration preserves weights identically.
    restored = LpAllocator(
        config,
        ("FDN-UW-fast", "FDN-UW-slow", "TLA-BR-fast", "TLA-BR-slow"),
        initial_weights=(0.25, 0.25, 0.25, 0.25),
        group_families=(0, 0, 1, 1),
        state=alloc.state(),
    )
    assert restored.weights() == pytest.approx(w)


def test_exploration_reset_schedules_and_head_only_perturbation():
    reset = ExplorationReset(
        policy_head_shrink=0.5,
        policy_head_perturb=0.5,
        value_head_shrink=0.7,
        value_head_perturb=0.3,
        reset_ema=True,
        window_transitions=100,
        tau_boost=3.0,
        collection_kl_scale=0.5,
        decay_kind="cosine",
    )
    assert reset.tau_multiplier(learner_transitions=0) == pytest.approx(3.0)
    assert reset.tau_multiplier(learner_transitions=50) == pytest.approx(2.0)
    assert reset.tau_multiplier(learner_transitions=100) == pytest.approx(1.0)
    assert reset.collection_kl_multiplier(learner_transitions=0) == pytest.approx(0.5)
    assert reset.collection_kl_multiplier(learner_transitions=50) == pytest.approx(0.75)
    assert reset.collection_kl_multiplier(learner_transitions=100) == pytest.approx(1.0)

    space = PolicySpace(DecisionSettings(max_actions=64), card_frames=False)
    agent = Policy.from_config(_tiny_policy_config(), space=space)
    learner = Learner(agent, "cpu", minibatch_rows=4)
    ema = Policy.from_config(_tiny_policy_config(), space=space)
    # Put distinct weights in ema and dummy Adam state on all params.
    with torch.no_grad():
        for p in ema.parameters():
            p.zero_()
        for name, p in learner.agent.named_parameters():
            if name.startswith(("score.", "value_node.", "value.")) and name.endswith(
                ".bias"
            ):
                p.fill_(1.0)
    for p in learner.agent.parameters():
        learner.optimizer.state[p] = {"step": torch.tensor(5.0)}
    trunk_before = {
        name: p.detach().clone()
        for name, p in learner.agent.named_parameters()
        if not name.startswith(("score.", "value_node.", "value."))
    }
    head_before = {
        name: p.detach().clone()
        for name, p in learner.agent.named_parameters()
        if name.startswith(("score.", "value_node.", "value."))
    }
    counts = Counts(ema_update_offset=500)
    apply_exploration_reset(learner, ema, counts, reset, seed=42)
    assert counts.ema_update_offset is None
    for name, p in learner.agent.named_parameters():
        if name in trunk_before:
            assert torch.equal(p, trunk_before[name])
            assert p in learner.optimizer.state
        else:
            assert not torch.equal(p, head_before[name])
            assert p not in learner.optimizer.state
    for (n1, p1), (n2, p2) in zip(
        learner.agent.named_parameters(), ema.named_parameters(), strict=True
    ):
        assert n1 == n2
        assert torch.equal(p1, p2)


@pytest.mark.parametrize("mode", ["online-loss", "lagged-probe"])
def test_self_play_lp_allocator_end_to_end_and_resume(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, mode: str
):
    decks = UniformDecks(
        decks=(
            _simple_deck("Mountain", "Gray Ogre", 8),
            _simple_deck("Mountain", "Gray Ogre", 9),
            _simple_deck("Forest", "Llanowar Elves", 8),
            _simple_deck("Forest", "Llanowar Elves", 9),
        ),
        entry_ids=("A-0", "A-1", "B-0", "B-1"),
        group_sizes=(1, 1, 1, 1),
        sampling="uniform-independent-v1",
        decklists="closed",
    )
    from manabot.training.deck_schedule import DeckSchedule, DeckStage

    schedule = DeckSchedule(
        groups=("FDN-UW-fast", "FDN-UW-slow", "TLA-BR-fast", "TLA-BR-slow"),
        stages=(DeckStage(name="all", weights=(0.25, 0.25, 0.25, 0.25)),),
        same_group_prob=0.0,
        group_families=(0, 0, 1, 1),
        same_family_prob=1.0,
    )
    lp_config = LpAllocatorConfig(
        mode=mode,
        ema_fast=0.4,
        ema_slow=0.1,
        warmup_updates=1,
        probe_every=1,
        lag_updates=1,
        deals_per_group=1,
        table_every=1,
    )
    reset = (
        ExplorationReset(
            policy_head_shrink=0.5,
            policy_head_perturb=0.5,
            value_head_shrink=0.7,
            value_head_perturb=0.3,
            reset_ema=True,
            window_transitions=8,
            tau_boost=2.0,
            collection_kl_scale=0.5,
        )
        if mode == "online-loss"
        else None
    )
    settings = SelfPlay(
        deck_source=decks,
        deck_schedule=schedule,
        lp_allocator=lp_config,
        policy=_tiny_policy_config(),
        decisions=DecisionSettings(max_actions=64, action_overflow="first-legal"),
        learning=DampedPolicyLearning(
            gradient="damped_policy",
            decision_schedule=LearnerDecisionSchedule(transitions=128),
            wsd_schedule=WsdSchedule(peak_lr=1e-4, final_lr=1e-4),
            minibatch_rows=4,
            epochs=1,
            ema=0.99,
            ema_warmup=True,
            exploration_reset=reset,
        ),
        streams=2,
        transitions=2,
        batch_closure="exact-quota",
        device="cpu",
        precision="float32",
        workers=1,
        threads=1,
        checkpoint_every=1,
        checkpoint_weights="ema",
    )
    run_dir = tmp_path / mode
    monkeypatch.setenv("ETUDE_TRACK_DIR", str(run_dir))
    monkeypatch.setenv("ETUDE_HOME", str(tmp_path / "etude"))
    monkeypatch.setenv("ETUDE_EXPERIMENT", "test_lp")
    monkeypatch.setenv("ETUDE_RUN", f"lp-{mode}")
    monkeypatch.setenv("ETUDE_SEED", "7")
    # Run 1 update, then resume for a 2nd update.
    with track(clocks=CLOCKS, strict=True) as run:
        self_play(settings, run, updates=1)
    monkeypatch.setenv("ETUDE_RESUME", "1")
    with track(clocks=CLOCKS, strict=True) as run:
        final_ckpt = self_play(settings, run, updates=2)
    assert final_ckpt.exists()
    assert final_ckpt.name == "00000002-ema.safetensors"
