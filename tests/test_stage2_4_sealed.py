"""Stage 2.4 Sealed dealing, search and multi-mode distillation."""

from collections import Counter
from collections.abc import Sequence
from decimal import Decimal
from math import log, pi
from pathlib import Path
from unittest.mock import Mock

from etude.eval.result import Result
from etude.jobs import Checkpoints, TrainingRunSummary
import numpy as np
import pytest
import torch

from experiments import stage2_4_sealed as study
from manabot.backends.torch.circular_mdlm_deck_builder import (
    CandidateBuilds,
    CardRulesEncoder,
    CircularMdlmConfig,
    CircularMdlmDeckBuilder,
    LatentDeckPlanModule,
    load_circular_builder,
    rollout_candidate_builds,
    rollout_circular_mdlm_builds,
    save_circular_builder,
)
from manabot.policy.config import PolicyConfig
from manabot.training.deck_build_env import (
    BASIC_SET,
    DeckSpec,
    PoolBuildInfo,
    TwoStageLimitedBuildBatch,
    deck_spec_to_deck,
    mode_diversity_metrics,
    nonbasic_jaccard_distance,
    pool_to_counts,
    sample_two_color_core_deck,
)
from manabot.training.loops import circular_deckbuilder_loop as loop
from manabot.training.sealed_pools import (
    EVAL_SETS,
    EXTENDED_EVAL_SETS,
    TRAIN_SETS,
    SealedOracleConfig,
    deal_sealed_pool,
    deal_sealed_pools,
    run_sealed_stage_c_oracle,
)
import managym
from managym.format import BoosterCollation, Limited


@pytest.mark.parametrize("code", (*TRAIN_SETS, *EXTENDED_EVAL_SETS))
def test_six_paper_boosters_and_no_human_data(code: str) -> None:
    first, second = deal_sealed_pools(code, count=2, seed=71)
    packs = BoosterCollation.of_set(code.lower(), arena=False).open_packs(71, 6)
    cards = Counter()
    for pack in packs:
        cards.update(pack.cards)
    assert sum(cards.values()) == 84
    raw = managym.CardPool(dict(cards))
    Limited.of_boosters([code.lower()]).build(raw)
    assert (
        first.cards
        == pool_to_counts(raw)
        == {name: n for name, n in cards.items() if name not in BASIC_SET}
    )
    assert not first.human_build
    assert first.split == ("train" if code in TRAIN_SETS else "held_out")
    assert second == deal_sealed_pool(code.lower(), 72)
    assert first.id != second.id and first.cards != second.cards


def test_only_disjoint_sealed_sets_are_admitted() -> None:
    assert set(TRAIN_SETS) == {"FIN", "SPM", "SOS", "HOB", "TMT"}
    assert set(EVAL_SETS) == {"TLA", "FDN", "DFT"}
    assert set(EXTENDED_EVAL_SETS) == {*EVAL_SETS, "EOE", "TDM"}
    for code in ("msh", "zzz"):
        with pytest.raises(ValueError, match="unsupported Sealed set"):
            deal_sealed_pool(code, 1)


@pytest.mark.parametrize(
    "config", [SealedOracleConfig(), SealedOracleConfig(deals_per_edge=2)]
)
def test_oracle_crosses_seats_halves_and_refines_legal_builds(
    config: SealedOracleConfig,
) -> None:
    assert SealedOracleConfig().deals_per_edge >= 4
    pool = deal_sealed_pool("FDN", 7)
    info = PoolBuildInfo.from_pool(pool)
    sizes = []
    finalists = []
    limited = Limited.of_boosters(["fdn"])
    raw = managym.CardPool(pool.cards)

    def play(games: Sequence[tuple[managym.Deck, managym.Deck, int]]) -> list[int]:
        sizes.append(len(games))
        finalists.append(games[0][1])
        # Every deal crosses seats on the same edges, including the refinement cuts.
        repeats = config.playoff_seeds if len(sizes) == 6 else config.deals_per_edge
        assert len({seed for _, _, seed in games}) == repeats
        edges = Counter((id(a), id(b)) for a, b, _ in games[::2])
        assert set(edges.values()) == {repeats}
        for (a, b, seed), (x, y, other) in zip(games[::2], games[1::2], strict=True):
            assert seed == other and a is y and b is x
            assert sum(a.main.values()) == sum(b.main.values()) == 40
            assert not limited.issues(a, pool=raw)
            assert not limited.issues(b, pool=raw)
        # Force the second finalist to win regardless of seat.
        return [-1, 1] * (len(games) // 2)

    winner = run_sealed_stage_c_oracle(info, play, seed=11, config=config)
    assert sizes[:3] == [2 * n * config.deals_per_edge for n in (12, 6, 3)]
    assert len(sizes) == 6 and sizes[-1] == 2 * config.playoff_seeds
    assert winner.total_cards == 40
    assert deck_spec_to_deck(info, winner).main == finalists[-1].main
    sizes.clear()
    assert winner == run_sealed_stage_c_oracle(info, play, seed=11, config=config)
    assert not limited.issues(deck_spec_to_deck(info, winner), pool=raw)
    with pytest.raises(ValueError, match="finite score"):
        run_sealed_stage_c_oracle(info, lambda games: [np.nan] * len(games), seed=11)


def test_diversity_counts_copies_and_ignores_basic_swaps_in_jaccard() -> None:
    a = DeckSpec((2, 1), (18, 19, 0, 0, 0))
    b = DeckSpec((1, 2), (19, 18, 0, 0, 0))
    assert nonbasic_jaccard_distance(a, b) == 0.5
    info = PoolBuildInfo.from_pool(deal_sealed_pool("FIN", 90))
    rng = np.random.default_rng(10)
    first, second = [
        sample_two_color_core_deck(
            info, rng, core_rank=i, total_lands=n, allow_splash=False
        )
        for i, n in ((0, 16), (1, 18))
    ]
    metrics = mode_diversity_metrics(info, [first, first, second])
    assert metrics["unique_deck_ratio"] == pytest.approx(2 / 3)
    assert metrics["land_spread"] == 2
    assert metrics["distinct_primary_pairs"] == 2
    assert metrics["wubrg_tv"] > 0
    assert metrics["pairwise_jaccard_dist"] == pytest.approx(
        2 * nonbasic_jaccard_distance(first, second) / 3
    )


def test_wider_core_sampler_reaches_all_six_pairs() -> None:
    info = PoolBuildInfo.from_pool(deal_sealed_pool("SPM", 99))
    rng = np.random.default_rng(15)
    pairs = {
        tuple(i for i, n in enumerate(spec.basic_counts) if n)
        for spec in (
            sample_two_color_core_deck(info, rng, max_core_rank=6, allow_splash=False)
            for _ in range(64)
        )
    }
    assert len(pairs) == 6


def test_stage23_checkpoint_loads_without_sealed_regularizers(tmp_path: Path) -> None:
    policy = PolicyConfig(width=32, heads=4, depth=1, program_depth=1)
    sprint = loop.CircularSprintConfig(rung="mdlm-circular-latent-z", policy=policy)
    assert not sprint.gen0_prior_modes and not sprint.distill_distinct_runnerup
    assert sprint.exploratory_core_ranks == 3 and sprint.kl_warmup_cycles == 0
    cfg = CircularMdlmConfig(
        width=32, set_depth=1, syntax_dim=32, plan_mode="circular_latent_z"
    )
    encoder = CardRulesEncoder(policy, syntax_dim=cfg.syntax_dim)
    builder = CircularMdlmDeckBuilder(cfg, card_input_dim=encoder.width)
    old_config = cfg.model_dump_json(
        exclude={
            "prior_balance_weight",
            "prior_repulsion_weight",
            "prior_repulsion_margin",
        }
    )
    path = tmp_path / "draft.safetensors"
    save_circular_builder(
        path,
        builder,
        card_encoder=encoder,
        policy_config=policy,
        extra_meta={"builder_config": old_config},
    )
    restored, _, meta = load_circular_builder(path)
    assert meta["builder_config"] == old_config
    assert restored.config == cfg
    torch.testing.assert_close(restored.state_dict(), builder.state_dict())


def test_stage23_prior_keeps_original_loss_and_rng() -> None:
    # Unit variance and means +/-1 yield equal densities at zero. The old
    # likelihood and KL can therefore be checked without duplicating the loss.
    cfg = CircularMdlmConfig(width=32, latent_dim=1, prior_modes=2)
    plan = LatentDeckPlanModule(cfg, card_input_dim=32)
    zeros = torch.zeros(2, 1)
    means = torch.tensor([[[-1.0], [1.0]]]).expand(2, -1, -1)
    torch.manual_seed(12)
    expected_z = torch.randn_like(zeros) - 1
    torch.manual_seed(12)
    kl, nll, z, stats = plan.compute_cvae_losses(
        zeros,
        zeros,
        zeros,
        torch.zeros(2, 2),
        means,
        torch.zeros_like(means),
        torch.ones(2),
        free_bits=0.25,
    )
    assert torch.equal(z, expected_z)
    assert kl.item() == 0.5
    # Keep the same float32 reduction order as the original two-component mixture.
    joint = torch.full((2,), -log(2)) - 0.5 * (torch.tensor(log(2 * pi)) + 1)
    expected = -joint.logsumexp(0) - 0.02 * torch.tensor(log(2))
    assert torch.equal(nll, expected)
    assert stats == {
        "distill/z_kl": 0.5,
        "distill/z_prior_nll": expected.item(),
        "distill/z_active_dims": 0.0,
        "distill/z_mode_entropy": torch.tensor(log(2)).item(),
    }


def test_responsibility_balance_pulls_back_each_underflowed_mode() -> None:
    cfg = CircularMdlmConfig(width=32, latent_dim=1, prior_balance_weight=0.5)
    plan = LatentDeckPlanModule(cfg, card_input_dim=32)
    q = torch.zeros(2, 1)
    means = torch.tensor([0.0, 16.0, -20.0, 24.0], requires_grad=True)
    assert (-0.5 * means.square()).softmax(0).tolist() == [1, 0, 0, 0]
    mu = means[None, :, None].expand(2, -1, -1)
    # Disable the likelihood so the balance term alone must reach each mean.
    _, penalty, _, stats = plan.compute_cvae_losses(
        q,
        q,
        q,
        torch.zeros(2, 4),
        mu,
        torch.zeros_like(mu),
        torch.ones(2),
        free_bits=0.25,
        prior_nll_weight=0.0,
    )
    assert penalty.item() == pytest.approx(0.5 * stats["distill/z_balance"])
    penalty.backward()
    # For identical targets and unit variances the dead-mode derivative is
    # weight * (mu - target) / K, even when exp(log responsibility) is zero.
    torch.testing.assert_close(means.grad, 0.5 * means.detach() / 4)


@pytest.mark.parametrize(
    "mode", ["circular_latent_z", "circular_profile", "circular_no_plan"]
)
def test_candidate_rollout_matches_individual_decodes_and_train_eval(mode: str) -> None:
    torch.set_num_threads(2)
    torch.manual_seed(33)
    cfg = CircularMdlmConfig(
        width=32, heads=4, set_depth=1, plan_mode=mode, mdlm_steps=4
    )
    model = CircularMdlmDeckBuilder(cfg, card_input_dim=32)
    batch = TwoStageLimitedBuildBatch.from_pools(
        deal_sealed_pools("TLA", seed=8, count=2)
    )
    vecs = torch.randn(len(batch.unique_def_ids), 32)
    draws = rollout_candidate_builds(
        model.train(), vecs, batch, k=4, generator=torch.Generator().manual_seed(9)
    )
    model.eval()
    gen = torch.Generator().manual_seed(9)
    means = None
    if model.latent_plan is not None:
        logits, mu, _ = model.latent_plan.encode_prior(
            vecs[batch.cand_unique_idx],
            torch.from_numpy(batch.cand_valid),
            torch.from_numpy(batch.cand_caps).long(),
        )
        assert [list(row.mode_ids) for row in draws] == logits.argsort(
            descending=True, stable=True
        ).tolist()
        means = mu[
            torch.arange(len(draws))[:, None],
            logits.argsort(descending=True, stable=True),
        ]
        with pytest.raises(ValueError, match="prior modes"):
            rollout_candidate_builds(model, vecs, batch, k=5)
    for i in range(4):
        greedy = i == 0 or means is not None
        specs, _ = rollout_circular_mdlm_builds(
            model,
            vecs,
            batch,
            greedy=greedy,
            temperature=1.0 if greedy else 0.85,
            override_z=None if i == 0 or means is None else means[:, i],
            generator=gen,
        )
        assert [row.specs[i] for row in draws] == specs
        assert all(s.total_cards == 40 for s in specs)


def test_flat_prior_can_hide_collapsed_target_assignments() -> None:
    cfg = CircularMdlmConfig(
        width=32,
        prior_balance_weight=0.5,
        prior_repulsion_weight=0.5,
        prior_repulsion_margin=1.0,
    )
    plan = LatentDeckPlanModule(cfg, card_input_dim=32)
    mu = torch.arange(4.0)[None, :, None].expand(12, 4, 16)
    q = mu[:, 1]
    # Even draws near all four components must not count as usage when every
    # target has the same posterior mean.
    noisy = mu[torch.arange(12), torch.arange(12) % 4]
    _, _, _, stats = plan.compute_cvae_losses(
        q,
        torch.zeros_like(q),
        noisy,
        torch.zeros(12, 4),
        mu,
        torch.zeros_like(mu),
        torch.ones(12),
        free_bits=0.25,
    )
    assert stats["distill/z_mode_marginal_entropy"] == pytest.approx(log(4))
    assert stats["distill/z_balance"] == pytest.approx(0.0, abs=1e-6)
    assert stats["distill/z_mode_min_dist"] == 1.0
    assert [stats[f"distill/z_mode_usage_{i}"] for i in range(4)] == [0, 1, 0, 0]


@pytest.mark.slow
@pytest.mark.parametrize("seed", [99, 100])
def test_sealed_latent_modes_separate_disjoint_core_targets(seed: int) -> None:
    torch.set_num_threads(2)
    torch.manual_seed(seed)
    rng = np.random.default_rng(seed)
    pairs = study.paired_targets(rng)
    cfg = CircularMdlmConfig(
        width=64,
        heads=4,
        set_depth=2,
        syntax_dim=32,
        plan_mode="circular_latent_z",
        mdlm_steps=4,
        prior_balance_weight=0.5,
        prior_repulsion_weight=0.5,
        prior_repulsion_margin=1.0,
    )
    encoder = CardRulesEncoder(
        PolicyConfig(width=32, heads=4, depth=1, program_depth=1),
        syntax_dim=cfg.syntax_dim,
    )
    model = CircularMdlmDeckBuilder(cfg, card_input_dim=encoder.width)
    stats = study.fit_sanity(model, encoder, pairs, rng, steps=160)
    assert stats["distill/z_same_pool_median_dist"] > cfg.prior_repulsion_margin
    assert study._gate(stats), stats


def test_runnerup_skips_similar_builds_and_uses_its_own_margin() -> None:
    info = PoolBuildInfo.from_pool(deal_sealed_pool("FIN", 7))
    rng = np.random.default_rng(7)
    winner = sample_two_color_core_deck(info, rng, core_rank=0)
    similar = DeckSpec(winner.nonbasic_counts, (0, 0, 0, 0, winner.num_basics))
    other = sample_two_color_core_deck(info, rng, core_rank=5)
    assert nonbasic_jaccard_distance(winner, other) > 0.35
    ranked = [(winner, 0.5), (similar, 0.35), (other, 0.35)]
    single = loop._distillation_targets(info, ranked, distinct_runnerup=False)
    assert len(single) == 1 and single[0][1] == winner
    both = loop._distillation_targets(info, ranked, distinct_runnerup=True)
    assert [spec for _, spec, _ in both] == [winner, other]
    assert [weight for _, _, weight in both] == pytest.approx([1.1, 0.95])
    ranked[-1] = (other, 0.349)
    assert len(loop._distillation_targets(info, ranked, distinct_runnerup=True)) == 1


def test_separation_weights_observed_pairs_and_omits_missing_evidence() -> None:
    assert "distill/z_same_pool_separation" not in loop._distillation_metrics([{}])
    summary = loop._distillation_metrics(
        [
            {"distill/z_same_pool_pairs": 1, "distill/z_same_pool_separation": 1},
            {},
            {"distill/z_same_pool_pairs": 3, "distill/z_same_pool_separation": 0},
        ]
    )
    assert summary["distill/z_same_pool_pairs"] == 4
    assert summary["distill/z_same_pool_separation"] == 0.25


def test_gen0_scores_follow_components_and_ties_do_not_beat_greedy() -> None:
    info = PoolBuildInfo.from_pool(deal_sealed_pool("SPM", 12))
    rng = np.random.default_rng(3)
    a, b = [sample_two_color_core_deck(info, rng, core_rank=i) for i in (0, 4)]
    row = CandidateBuilds((a, b, a, a), (2, 3, 0, 1))
    metrics = loop._gen0_metrics(
        [info, info], [row, row], [[(b, 1.0), (a, -0.5)], [(a, 0.0), (b, 0.0)]]
    )
    assert metrics["exit/nonargmax_mode_win_share"] == 0.5
    assert [metrics[f"exit/mode_score_{i}"] for i in range(4)] == [
        0.375,
        0.375,
        0.375,
        0.75,
    ]
    assert metrics["exit/pairwise_jaccard_dist"] == pytest.approx(
        nonbasic_jaccard_distance(a, b) / 2
    )


@pytest.mark.parametrize(
    "rung", ["mdlm-circular-profile", "mdlm-circular-latent-z", "mdlm-circular-no-plan"]
)
def test_sealed_sprint_matches_games_and_replays_targets(
    rung: loop.LadderRung, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    torch.set_num_threads(2)
    latent = rung == "mdlm-circular-latent-z"
    config = loop.CircularSprintConfig(
        rung=rung,
        policy=PolicyConfig(width=32, heads=4, depth=1, program_depth=1),
        builder=CircularMdlmConfig(
            width=32,
            heads=4,
            set_depth=1,
            syntax_dim=32,
            mdlm_steps=4,
            jepa_enabled=True,
            prior_balance_weight=0.5 if latent else 0,
            prior_repulsion_weight=0.5 if latent else 0,
            prior_repulsion_margin=1.0 if latent else 0,
        ),
        device="cpu",
        zero_human=True,
        max_cycles=1,
        pools_per_cycle=1,
        prescreen_mutations=2,
        distill_batch_size=4,
        distill_prefixes=1,
        distill_steps_per_cycle=1,
        v_deck_steps_per_cycle=1,
        v_deck_batch_size=4,
        jepa_steps_per_cycle=1,
        jepa_batch_size=4,
        gen0_prior_modes=latent,
        exploratory_core_ranks=6,
        distill_distinct_runnerup=True,
        kl_warmup_cycles=2,
    )
    games = []

    def draw_games(pilot, matchups, *, capture_jepa, **kwargs):
        # All candidates tie, so any distinct alternative is competitive.
        games.append(len(matchups))
        assert capture_jepa
        _, _, _, viewer, opponent = matchups[0]
        capture = ([viewer], [opponent], [0], [torch.ones(2 * pilot.config.width)])
        return np.zeros(len(matchups)), {"arena/games": len(matchups)}, capture

    monkeypatch.setattr(loop, "play_crn_games", draw_games)
    run = Mock(seed=13, out=tmp_path, should_stop=False)
    pools = {"SPM": deal_sealed_pools("SPM", seed=99, count=1)}
    row = loop.run_circular_deckbuilder_sprint(config, run, pools)
    # One crossed pair per two candidates plus a crossed elite match per candidate.
    assert games == [3 * 8, 3 * 6, 3 * 4]
    assert row["arena/games"] == 54
    assert row["distill/runnerups"] == 1
    assert row["jepa/loss"] > 0
    assert np.isfinite(row["distill/total"])
    assert np.isfinite(row["v_deck/mse"])
    assert 0 <= row["exit/pairwise_jaccard_dist"] <= 1
    saved = torch.load(tmp_path / "resume_state.pt", weights_only=False)
    first, second = saved["winner_replay"]
    assert nonbasic_jaccard_distance(first[1], second[1]) > 0.35
    assert first[2] == second[2] == 1.0
    builder, _, meta = load_circular_builder(run.checkpoint.call_args.args[0])
    assert meta["cycle"] == "1"
    assert builder.config.plan_mode == loop.rung_plan_mode(rung)
    if not latent:
        assert "exit/mode_score_0" not in row
        return
    assert [row[f"exit/mode_score_{i}"] for i in range(4)] == [0.5] * 4
    assert sum(row[f"distill/z_mode_usage_{i}"] for i in range(4)) == 1
    assert row["distill/z_same_pool_pairs"] == 1
    assert row["distill/z_same_pool_separation"] in (0, 1)
    assert row["distill/z_same_pool_median_dist"] > 0
    assert row["distill/z_mode_marginal_entropy"] > 0
    assert row["distill/z_kl_beta"] == config.builder.latent_kl_beta / 2
    resumed = loop.run_circular_deckbuilder_sprint(
        config.model_copy(update={"max_cycles": 2}), run, pools
    )
    assert resumed["distill/z_kl_beta"] == config.builder.latent_kl_beta
    assert resumed["coordinates/games"] == 108


def test_sealed_jobs_are_zero_human_and_fit_both_cuda_generations(monkeypatch) -> None:
    monkeypatch.delenv("MANABOT_SEALED_SMOKE", raising=False)
    jobs = study.training_jobs()
    assert len(jobs) == 3
    assert sum(job.max_usd * len(job.seeds) for job in jobs) == Decimal("15.00")
    assert study.report().baseline == study.PROFILE
    for job in jobs:
        assert job.seeds == (96001, 96002)
        assert job.max_hours == 6.0
        assert job.resources == study.Resources(vram_gb=10, ram_gb=12, vcpus=4)
        assert [item.sha256 for item in job.inputs] == [study.draft.GEO_FAST_SHA256]
        cfg = job.config.to_sprint_config()
        assert cfg.zero_human and not cfg.bc_steps and cfg.jepa_active
        assert cfg.exploratory_core_ranks == 6 and cfg.distill_distinct_runnerup
        assert cfg.gen0_prior_modes == (job.name == study.LATENT)
        assert cfg.active_seconds == 14400
        assert (cfg.distill_batch_size, cfg.v_deck_batch_size, cfg.jepa_batch_size) == (
            12,
            32,
            64,
        )
        if cfg.gen0_prior_modes:
            assert cfg.kl_warmup_cycles == 20
            assert (
                cfg.builder.prior_balance_weight
                == cfg.builder.prior_repulsion_weight
                == 0.5
            )
            assert cfg.builder.prior_repulsion_margin == 1.0
            assert cfg.builder.latent_dim == 16
        assert cfg.resolved_precision == "bf16"
        monkeypatch.setattr(torch.cuda, "is_available", lambda: True)
        monkeypatch.setattr(torch.cuda, "get_device_capability", lambda: (7, 5))
        assert loop._resolve_amp_dtype(cfg.device, True) == torch.float16
        monkeypatch.setattr(torch.cuda, "get_device_capability", lambda: (8, 9))
        assert loop._resolve_amp_dtype(cfg.device, True) == torch.bfloat16


def test_etude_schedules_two_crossed_deals_per_pool_for_each_trained_endpoint() -> None:
    runs = []
    for arm in study.ARMS:
        for seed in study.SEEDS:
            checkpoints = Checkpoints(
                study.CheckpointRecord(
                    role="builder",
                    ordinal=step + 1,
                    artifact=study.draft.GEO_FAST_U2500.artifact,
                    at={"updates": step, "training_seconds": step * 100},
                )
                for step in (0, 1, 2)
            )
            runs.append(
                TrainingRunSummary(
                    name=f"{arm}@{seed}",
                    experiment=study.NAME,
                    job=arm,
                    launch=arm,
                    seed=seed,
                    line=arm,
                    state="finished",
                    checkpoints=checkpoints,
                )
            )
    jobs = study.eval_jobs(
        study.ExperimentState(experiment=study.NAME, runs=tuple(runs))
    )
    assert len(jobs) == 6
    for job in jobs:
        assert job.workers == 1 and job.max_usd is None and not job.inputs
        assert job.plain().require_hours() >= 2
        assert job.tournament.name.endswith("-u2")
        deals = [seat.config for seat in job.tournament.seatings]
        assert Counter((d.population, d.pool, d.repeat) for d in deals) == Counter(
            (pop, i, r) for pop in EVAL_SETS for i in range(32) for r in (0, 1)
        )


def test_crossed_leg_order_and_incomplete_results(monkeypatch) -> None:
    player = study.CheckpointPlayer(
        name=study.GEO, checkpoint=study.draft.GEO_FAST_U2500
    )
    info = study._infos("FDN", 1)[0]
    deck = deck_spec_to_deck(info, study._rank_zero(info, 0))
    rows = [
        {"seat": 0, "game": 3, "valid": True, "score": 0.0},
        {"seat": 1, "game": 0, "valid": True, "score": 0.0},
        {"seat": 0, "game": 0, "valid": True, "score": 1.0},
    ]

    def play(matches, emit, spec_for, **kwargs):
        (m,) = matches
        assert spec_for(m).leg_indices == (0, 3)
        emit(m, Result(tables={"plays": rows}))

    monkeypatch.setattr(study, "play_deals", play)
    referee = study._referee(player, "cpu", "float32")
    assert referee([(deck, deck, 42)]).tolist() == [[1.0, 0.0]]
    rows[0]["valid"] = False
    with pytest.raises(ValueError, match="incomplete crossed"):
        referee([(deck, deck, 42)])


def test_oracle_resumes_per_pool_and_refuses_stale_deals(tmp_path: Path) -> None:
    kwargs = dict(pilot_sha="pilot", device="cpu", precision="float32")
    infos = study._infos("TLA", 2)

    def play(requests):
        return np.ones((len(requests), 2))

    def interrupt(requests):
        if (tmp_path / "TLA.json").exists():
            raise RuntimeError("interrupted")
        return play(requests)

    with pytest.raises(RuntimeError, match="interrupted"):
        study._oracle(tmp_path, "TLA", infos, play=interrupt, **kwargs)
    with pytest.raises(ValueError, match="incomplete"):
        study._oracle(tmp_path, "TLA", infos, **kwargs)
    filled = study._oracle(tmp_path, "TLA", infos, play=play, **kwargs)
    assert len(filled.decks) == 2
    assert filled.games > 2 * 168
    assert study._oracle(tmp_path, "TLA", infos, **kwargs) == filled
    with pytest.raises(ValueError, match="identity mismatch"):
        study._oracle(tmp_path, "TLA", infos[::-1], **kwargs)


def test_three_readouts_reuse_candidates_and_hold_out_scoring_games() -> None:
    info = study._infos("DFT", 1)[0]
    rng = np.random.default_rng(42)
    specs = tuple(
        sample_two_color_core_deck(info, rng, core_rank=i, allow_splash=False)
        for i in range(5)
    )
    decks = [deck_spec_to_deck(info, s).main for s in specs]
    slates = {
        arm: [
            study.Slate(
                CandidateBuilds(specs[:4], (2, 1, 0, 3) if arm == study.LATENT else ()),
                (0.0, 1.0, 0.0, 0.0),
                {},
            )
        ]
        for arm in study.ARMS
    }

    # Candidate 2 wins selection, loses scoring. Candidate 1 is the critic pick.
    def play(games):
        rates = []
        for a, b, seed in games:
            index = decks.index(a.main)
            if seed in (1000000, 1000001):
                assert b.main == decks[4]
                rates.append(float(index == 2))
            else:
                assert seed in (2000000, 2000001)
                rates.append([0.5, 1.0, 0.0, 0.0, 0.5][index])
        return np.repeat(np.array(rates)[:, None], 2, axis=1)

    rows, diagnostics, games = study._play_panel(play, [info], [specs[4]], slates)
    # Deduplicate the same three matchups across arms and their H2Hs.
    assert games == 4 * (4 + 1 + 3 + 3)
    for arm in study.ARMS:
        assert diagnostics[arm][0]["picks"] == {
            "greedy": 0,
            "best-of-4": 1,
            "oracle-of-4": 2,
        }
        assert rows[f"greedy/{arm}/vs-stage-c"] == [0.5]
        assert rows[f"best-of-4/{arm}/vs-stage-c"] == [1.0]
        assert rows[f"oracle-of-4/{arm}/vs-stage-c"] == [0.0]
        assert rows[f"delta/{arm}/oracle-of-4-minus-best-of-4"] == [-1.0]
    assert diagnostics[study.LATENT][0]["mode_ids"] == (2, 1, 0, 3)
    for name in study.READOUTS:
        assert (
            len([k for k in rows if k.startswith(name + "/") and "vs-sealed-" in k])
            == 3
        )
    assert study._intervals(rows)["stage_c"] == "search baseline"


def test_sanity_gate_rejects_collapsed_and_unseparated_modes() -> None:
    stats = {f"distill/z_mode_usage_{k}": 0.25 for k in range(4)}
    stats.update(
        {"distill/z_same_pool_pairs": 6, "distill/z_same_pool_separation": 0.60}
    )
    assert study._gate(stats)
    assert not study._gate({**stats, "distill/z_mode_usage_1": 0.09})
    assert not study._gate({**stats, "distill/z_same_pool_separation": 0.59})


def test_held_out_probe_scores_color_curve_creature_and_land_coordinates() -> None:
    from manabot.training.deck_build_env import linear_probe_latent_z

    profiles = np.random.default_rng(96001).normal(size=(96, 14))
    result = linear_probe_latent_z(profiles, profiles)
    for key in ("colors", "curve", "creatures", "lands"):
        assert result[f"z_probe/r2_{key}"] > 0.99


def test_primary_summary_pairs_96_pools_per_seed_without_mixing_referees_or_extended_sets(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    endpoints = {
        (arm, seed): study.CheckpointRecord(
            ordinal=1,
            role="builder",
            at={"updates": 1, "training_seconds": 14400},
            artifact=study.draft.GEO_FAST_U2500.artifact.model_copy(
                update={"uri": arm}
            ),
        )
        for arm in study.ARMS
        for seed in study.SEEDS
    }
    monkeypatch.setattr(study, "_endpoints", lambda state: endpoints)
    monkeypatch.setattr(study, "_verified", lambda artifact, directory: artifact.uri)
    monkeypatch.setattr(
        study,
        "load_circular_builder",
        lambda arm, device: (arm, None, {"rung": study.ARMS[arm]}),
    )

    def cache(directory, pop, infos, **kwargs):
        return study.OracleCache(
            identity=pop,
            decks=tuple(study._rank_zero(info, i) for i, info in enumerate(infos)),
            games=0,
            seconds=0,
        )

    monkeypatch.setattr(study, "_oracle", cache)
    decoded = []

    def decode(arm, encoder, infos, seed):
        decoded.append((arm, infos[0].pool_id, seed))
        return [
            study.Slate(
                CandidateBuilds((study._rank_zero(info, i),) * 4),
                (0.0,) * 4,
                {"unique_deck_ratio": 0.25},
            )
            for i, info in enumerate(infos)
        ]

    monkeypatch.setattr(study, "_decode", decode)
    monkeypatch.setattr(
        study,
        "evaluate_latent_z_diagnostics",
        lambda arm, enc, pairs, batch_size: {"n": len(pairs)},
    )
    monkeypatch.setattr(
        study,
        "_referee",
        lambda player, device, precision: (
            lambda games: np.full((len(games), 2), float(player.name == study.GEO))
        ),
    )
    referees = {
        name: study.CheckpointPlayer(name=name, checkpoint=ref)
        for name, ref in (
            (study.GEO, study.draft.GEO_FAST_U2500),
            (study.TLA, study.draft.TLA_PURE_RL_S91002),
        )
    }
    summary = study._evaluate(
        source=tmp_path,
        oracle_dir=tmp_path,
        out=tmp_path,
        sets=EXTENDED_EVAL_SETS,
        count=32,
        referees=referees,
        device="cpu",
        precision="float32",
    )
    assert not summary["preliminary"]
    assert len(decoded) == len(set(decoded)) == 2 * 3 * 5
    for seed in study.SEEDS:
        result = summary["seeds"][str(seed)]
        assert result["builders"][study.LATENT]["probe"]["n"] == 96
        for name, tables in result["scores"].items():
            assert tables["pooled"]["pools"] == 96
            for pop in EXTENDED_EVAL_SETS:
                assert tables[pop]["pools"] == 32
            bounds = tables["pooled"]["intervals"][f"greedy/{study.LATENT}/vs-stage-c"]
            assert bounds["lower"] == bounds["upper"] == float(name == study.GEO)
            assert (
                tables["pooled"]["intervals"][
                    f"delta/{study.LATENT}/oracle-of-4-minus-greedy"
                ]["mean"]
                == 0
            )


def test_host_reserve_is_mandatory_even_with_busy_override(monkeypatch) -> None:
    memory = Mock(total=128 * 2**30, available=27 * 2**30)
    monkeypatch.setattr(study.draft.psutil, "virtual_memory", lambda: memory)
    monkeypatch.setenv("ETUDE_EVAL_WORKERS", "8")
    with pytest.raises(RuntimeError, match="RAM safety"):
        study.check_mlx_host_safety(allow_busy=True)
    assert study.os.environ["ETUDE_EVAL_WORKERS"] == "1"
    memory.available = 28 * 2**30
    process = Mock(
        pid=999999, info={"name": "Python", "cmdline": ["python", "-m", "mlx_eval"]}
    )
    monkeypatch.setattr(study.draft.psutil, "process_iter", lambda attrs: [process])
    with pytest.raises(RuntimeError, match="PID 999999"):
        study.check_mlx_host_safety()
    study.check_mlx_host_safety(allow_busy=True)
