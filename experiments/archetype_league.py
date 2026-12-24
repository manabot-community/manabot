"""Archetype specialists and multi-policy league (1-seat pool and symmetric co-evolution).

Two-stage Colab study branched from the warm 9-set `W384L12_P6` Scene generalist
(`big_scene_9set_jace_r2/jace-geometric-fast@40902` u2500 EMA, 131.78M decisions,
77.17% vs native-v4), testing whether archetype specialization and multi-policy
league play push strategic strength past homogeneous self-play.

Stage 1 (`MANABOT_LEAGUE_STAGE=stage1`, default; 4 runs packed on one `colab-g4-s8`,
$10.00 declared cap, 800u / 13.11M transitions per run):
- `s1-generalist-control`: matched homogeneous 2-seat self-play continuation on
  natural uniform 9-set within-set pairings.
- `s1-specialist-aggro`: 1-seat specialist (80% Aggro / 20% anchor in learner seat
  vs 100% natural within-set opposing field piloted 50% by frozen u2500 anchor +
  50% by current self, with a 250u cosine-decayed 3x tau / 0.5x collection_kl pulse).
- `s1-specialist-midrange`: same for Midrange (creature-heavy mid-curve).
- `s1-specialist-control`: same for Control-Spells (spell-heavy / high-curve).

Stage 2 (`MANABOT_LEAGUE_STAGE=stage2`; 4 runs packed on one `colab-g4-s8`,
$15.00 declared cap, requires pinned Stage 1 specialist checkpoints):
- `s2-generalist-control`: homogeneous 2-seat continuation to 1,600u (matches
  Stage 2A at BOTH equal learner transitions u1200 and equal wall time u1500/u1600).
- `s2-generalist-self-pool`: 1-seat PFSP ablation (30% self + 70% PFSP over frozen
  u2500 + rolling lagged generalist snapshots, NO specialists) to 1,200u.
- `s2-generalist-league`: 1-seat PFSP generalist (30% self + 70% PFSP over the
  3 Stage 1 specialists piloting their target archetype + frozen u2500 + lagged
  generalists) to 1,200u.
- `s2-specialist-coev`: symmetric 1-seat-per-learner co-evolution among the 3 live
  specialists (`pi_A` vs `pi_B`, 100% on-policy, 2x simulation efficiency, PFSP
  matchup weighting) to 600u per specialist (29.5M total transitions).

All held-out evaluations run locally at $0 on M4 Max MLX (`bf16`,
`ETUDE_EVAL_WORKERS=1`, `MANABOT_EVAL_DEVICE=mlx`) across all 9 sets.

    uv run etude check experiments/archetype_league.py
    doppler run -p manabot -c prd -- uv run etude launch \
      experiments/archetype_league.py --revision COMMIT \
      --rent colab-g4-s8 --quote
    ETUDE_EVAL_WORKERS=1 MANABOT_EVAL_DEVICE=mlx doppler run -p loopflow -c prd -- \
      uv run etude eval experiments/archetype_league.py --source r2://manabot/jobs
    doppler run -p loopflow -c prd -- uv run etude report \
      experiments/archetype_league.py --source r2://manabot/jobs --open
"""

from __future__ import annotations

from collections import Counter
from collections.abc import Iterable, Sequence
from decimal import Decimal
from functools import cache
from itertools import combinations
import os
from pathlib import Path
from typing import Literal

from etude import Resources
from etude.checkpoints import CheckpointRecord
from etude.eval.records import (
    Aligned,
    Benchmark,
    CheckpointPlayer,
    CheckpointSlot,
    Code,
    Environment,
    Match,
    Seating,
    checkpoint_player,
)
from etude.eval.result import Emit
from etude.jobs import EvalJob, ExperimentState, TrainingJob
from etude.report import Curve, Matches, Report, Score, Series, markdown_file
from etude.spec import Input, Variable
from etude.train.tracking import track

from manabot.eval.batch_play import play_deals
from manabot.eval.card_metrics import CARD_ROLLUPS
from manabot.eval.pairing import PairingSpec
from manabot.eval.tla_trophy_deals import (
    Deal as TrophyDeal,
    filtered_pool_pairing,
    scoring_sources,
    trophy_heuristic,
)
from manabot.experiment.setup import machine_setup
from manabot.infra.config import validate_training_head_width
from manabot.infra.files import atomic_json
from manabot.infra.provenance import source_bundle_sha256
from manabot.policy.config import PolicyConfig
from manabot.recipes import limited_pools, tla_trophy
from manabot.recipes.builders import gray_ogre_self_play
from manabot.recipes.limited_pools import (
    Population,
    corpus_input,
    deck,
    playable_population_pools,
)
from manabot.sim.heuristic import HEURISTIC_VERSION
from manabot.training.archetype_cells import (
    ARCHETYPES,
    PROFILE_BY_ARCHETYPE,
    PROFILE_BY_GUILD,
    PROFILE_NATURAL,
    STAGE1B_GUILDS,
    ArchetypePartition,
    GuildCode,
    GuildPartition,
    MacroArchetype,
    build_archetype_roster,
    build_guild_roster,
    pool_profiles,
    standardized_deck_coords,
)
from manabot.training.deck_schedule import DeckSchedule, DeckStage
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
    coevolution_league,
    pool_league,
)
from manabot.training.loops.self_play import CLOCKS, SelfPlay, self_play
from manabot.training.panels import self_play_report
from manabot.training.state.game_errors import GameErrorPolicy
import managym

type Stage1Arm = Literal[
    "s1-generalist-control",
    "s1-specialist-aggro",
    "s1-specialist-midrange",
    "s1-specialist-control",
]
type Stage1RArm = Literal["s1-specialist-aggro-reset",]
type Stage1BArm = Literal[
    "s1-guild-rw",
    "s1-guild-bu",
    "s1-guild-bg",
    "s1-guild-gu",
]
type Stage2Arm = Literal[
    "s2-generalist-control",
    "s2-generalist-self-pool",
    "s2-generalist-league",
    "s2-specialist-coev",
]
type Arm = Stage1Arm | Stage1RArm | Stage1BArm | Stage2Arm

STAGE1_ARMS: tuple[Stage1Arm, ...] = (
    "s1-generalist-control",
    "s1-specialist-aggro",
    "s1-specialist-midrange",
    "s1-specialist-control",
)
STAGE1R_ARMS: tuple[Stage1RArm, ...] = ("s1-specialist-aggro-reset",)
STAGE1B_ARMS: tuple[Stage1BArm, ...] = (
    "s1-guild-rw",
    "s1-guild-bu",
    "s1-guild-bg",
    "s1-guild-gu",
)
STAGE2_GENERALIST_ARMS: tuple[Stage2Arm, ...] = (
    "s2-generalist-control",
    "s2-generalist-self-pool",
    "s2-generalist-league",
)
STAGE2_ARMS: tuple[Stage2Arm, ...] = (
    *STAGE2_GENERALIST_ARMS,
    "s2-specialist-coev",
)
ALL_ARMS: tuple[Arm, ...] = (*STAGE1_ARMS, *STAGE1R_ARMS, *STAGE1B_ARMS, *STAGE2_ARMS)
SPECIALIST_ARCHETYPE: dict[str, MacroArchetype] = {
    "s1-specialist-aggro": "aggro",
    "s1-specialist-aggro-reset": "aggro",
    "s1-specialist-midrange": "midrange",
    "s1-specialist-control": "control",
}
GUILD_SPECIALIST_CODE: dict[str, GuildCode] = {
    "s1-guild-rw": "RW",
    "s1-guild-bu": "BU",
    "s1-guild-bg": "BG",
    "s1-guild-gu": "GU",
}

POPULATIONS: tuple[Population, ...] = (
    "FDN",
    "VOW",
    "FRA",
    "TLA",
    "FIN",
    "TMT",
    "MSH",
    "HOB",
    "SPM",
)

MODEL = tla_trophy.W384L12_P6
validate_training_head_width(MODEL.width, MODEL.heads)

# Warm 9-set u2500 anchor: geometric-expansion-fast@40902 u2500 EMA (77.17% vs native-v4).
ANCHOR_EXPERIMENT = "big_scene_9set_jace_r2"
ANCHOR_JOB = "jace-geometric-fast"
ANCHOR_SEED = 40902
ANCHOR_UPDATE = 2500
ANCHOR_TRANSITIONS = 131_781_371
ANCHOR_NAME = "out/policies/00002500-ema.safetensors"
ANCHOR_SHA256 = "d108602d94f5f6b9b2a5a1763571e0a9b9e3a51d80c555762d178e8cdcfda9ca"
ANCHOR_SIZE_BYTES = 168_156_896
ANCHOR_URI = (
    f"r2://manabot/jobs/{ANCHOR_EXPERIMENT}/{ANCHOR_JOB}@{ANCHOR_SEED}/{ANCHOR_NAME}"
)

# Pinned Stage 1A macro-strategic specialist endpoints (winning Stage 1 family, u800 EMA).
STAGE1_SPECIALIST_INPUTS: dict[MacroArchetype, Input] = {
    "aggro": Input(
        name="s1-specialist-aggro.safetensors",
        key="sha256/84d3383a8709c0e30ae2dbeb6d7a1cad6d1d491f4b3de331537893f63ff93057",
        sha256="84d3383a8709c0e30ae2dbeb6d7a1cad6d1d491f4b3de331537893f63ff93057",
        size_bytes=169_999_688,
        uri="r2://manabot/jobs/archetype_league/s1-specialist-aggro@40902/out/policies/00000800-ema.safetensors",
    ),
    "midrange": Input(
        name="s1-specialist-midrange.safetensors",
        key="sha256/62df9dd8f48c4efa1cb37b517859fc96d0203413b310a168248624338da7c6a7",
        sha256="62df9dd8f48c4efa1cb37b517859fc96d0203413b310a168248624338da7c6a7",
        size_bytes=169_999_696,
        uri="r2://manabot/jobs/archetype_league/s1-specialist-midrange@40902/out/policies/00000800-ema.safetensors",
    ),
    "control": Input(
        name="s1-specialist-control.safetensors",
        key="sha256/f7dd7a41f82f989adee55ea4dc689e3801a3ae1f0a0ba46fb64dcb72bf70f0f2",
        sha256="f7dd7a41f82f989adee55ea4dc689e3801a3ae1f0a0ba46fb64dcb72bf70f0f2",
        size_bytes=169_999_688,
        uri="r2://manabot/jobs/archetype_league/s1-specialist-control@40902/out/policies/00000800-ema.safetensors",
    ),
}

SEEDS: tuple[int, ...] = (40902,)
DECISIONS_PER_UPDATE = 256 * 64
PEAK_LR = 5e-5
PEAK_LR_RESET = 1e-4
FINAL_LR = 1e-5
WARMUP_TRANSITIONS = 25 * DECISIONS_PER_UPDATE
SPECIALIST_FOCUS = 0.80

# Stage 1 horizon & entropy pulse (800u = 13.11M learner transitions; 250u pulse).
STAGE1_UPDATES = 800
STAGE1_CHECKPOINT_EVERY = 200
STAGE1_LADDER_UPDATES = (200, 400, 600, STAGE1_UPDATES)
STAGE1_DECAY_START = 550 * DECISIONS_PER_UPDATE
STAGE1_DECAY_LEN = 250 * DECISIONS_PER_UPDATE
STAGE1_PULSE_WINDOW = 250 * DECISIONS_PER_UPDATE

# Stage 2 horizons (600u 1-seat league/self-pool vs 1,200u 2-seat control for equal-dec u600
# + equal-wall-time u1200 within the remaining $6.64 budget; 600u/specialist co-evolution).
STAGE2_LEAGUE_UPDATES = 600
STAGE2_CONTROL_UPDATES = 1200
STAGE2_COEV_UPDATES = 600
STAGE2_CHECKPOINT_EVERY = 300
STAGE2_COEV_CHECKPOINT_EVERY = 200

# Shared Colab G4/L4 packing (4 runs <= 80 GiB usable VRAM on G4; <= 20 GiB on L4; $25 total cap).
COLAB_LEASE_HOURS = 11.9
TRAIN_RESOURCES = Resources(vram_gb=18, ram_gb=12, vcpus=2)
COEV_RESOURCES = Resources(vram_gb=20, ram_gb=14, vcpus=2)
STAGE1_MAX_USD = Decimal("3.00")
STAGE2_MAX_USD = Decimal("2.10")
STAGE2_CONTROL_MAX_USD = Decimal("2.00")
TRAIN_MAX_ATTEMPTS = 12

# Held-out 9-set deals (local M4 Max MLX bf16, $0 rental).
LADDER_DEALS = range(16)
ENDPOINT_EXTRA_DEALS = range(16, 64)
ENDPOINT_DEALS = range(64)
DEAL_SEEDS: dict[Population, int] = {
    "FDN": 91000,
    "VOW": 92000,
    "FRA": 93000,
    "TLA": 94000,
    "FIN": 95000,
    "TMT": 96000,
    "MSH": 97000,
    "HOB": 98000,
    "SPM": 99000,
}


def anchor_input() -> Input:
    return Input(
        name="anchor.safetensors",
        key=f"sha256/{ANCHOR_SHA256}",
        sha256=ANCHOR_SHA256,
        size_bytes=ANCHOR_SIZE_BYTES,
        uri=ANCHOR_URI,
    )


def _stage1_specialist_input_name(arch: MacroArchetype) -> str:
    return f"s1-specialist-{arch}.safetensors"


def _arm_updates_and_stride(arm: Arm) -> tuple[int, int]:
    if arm in STAGE1_ARMS or arm in STAGE1R_ARMS or arm in STAGE1B_ARMS:
        return STAGE1_UPDATES, STAGE1_CHECKPOINT_EVERY
    if arm == "s2-generalist-control":
        return STAGE2_CONTROL_UPDATES, STAGE2_CHECKPOINT_EVERY
    if arm == "s2-specialist-coev":
        return STAGE2_COEV_UPDATES, STAGE2_COEV_CHECKPOINT_EVERY
    return STAGE2_LEAGUE_UPDATES, STAGE2_CHECKPOINT_EVERY


class Config(tla_trophy.Config):
    arm: Arm
    fixture: bool = False
    updates: int = STAGE1_UPDATES
    checkpoint_every: int = STAGE1_CHECKPOINT_EVERY


def _fixture_setup(config: Config) -> tuple[SelfPlay, DeckProfileRouting]:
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
            (1 / 6, 1 / 6, 1 / 6, 1 / 6, 1 / 6, 1 / 6),
            (0.40, 0.05, 0.05, 0.40, 0.05, 0.05),
            (0.05, 0.40, 0.05, 0.05, 0.40, 0.05),
            (0.05, 0.05, 0.40, 0.05, 0.05, 0.40),
            (0.25, 0.20, 0.05, 0.25, 0.20, 0.05),
        ),
        same_family_prob=1.0,
        same_group_prob=0.0,
        swap_odd_slots=True,
    )
    is_control = config.arm in ("s1-generalist-control", "s2-generalist-control")
    control_decks = UniformDecks(
        decks=decks.decks,
        entry_ids=decks.entry_ids,
        group_sizes=(3, 3),
        sampling="uniform-independent-v1",
        decklists="closed",
    )
    control_schedule = DeckSchedule(
        groups=("FDN", "TLA"),
        stages=(DeckStage(name="fixture-9set", weights=(0.5, 0.5)),),
        same_group_prob=1.0,
    )
    base = gray_ogre_self_play(horizon=2)
    streams = (
        max(12, config.streams)
        if config.arm == "s2-specialist-coev"
        else max(4, config.streams)
    )
    settings = base.model_copy(
        update={
            "match": None,
            "deck_source": control_decks if is_control else decks,
            "deck_schedule": control_schedule if is_control else None,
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
                wsd_schedule=WsdSchedule(peak_lr=PEAK_LR, final_lr=FINAL_LR),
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
            "workers": config.workers,
            "threads": config.threads,
            "checkpoint_every": config.checkpoint_every,
            "checkpoint_weights": "ema",
            "checkpoint_learner": False,
            "game_errors": GameErrorPolicy(recover_capacity=True),
            "run_settings": config.run_settings,
        }
    )
    return settings, routing


def _build_9set_settings(
    config: Config,
) -> tuple[
    SelfPlay, DeckProfileRouting | None, ArchetypePartition | GuildPartition | None
]:
    if config.fixture:
        settings, routing = _fixture_setup(config)
        return settings, routing, None

    train_by_set = {pop: playable_population_pools(pop, "train") for pop in POPULATIONS}
    is_control = config.arm in ("s1-generalist-control", "s2-generalist-control")

    if is_control:
        # Equal 1/9 per set with same_group_prob=1.0 matches uniform within-set pairing exactly.
        decks: list[managym.Deck] = []
        entry_ids: list[str] = []
        group_sizes: list[int] = []
        for pop in POPULATIONS:
            pools = train_by_set[pop]
            for pool in pools:
                decks.append(deck(pool))
                entry_ids.append(f"{pop}:{pool.id}")
            group_sizes.append(len(pools))
        source = UniformDecks(
            decks=tuple(decks),
            entry_ids=tuple(entry_ids),
            group_sizes=tuple(group_sizes),
            decklists="closed",
            sampling="uniform-independent-v1",
        )
        schedule: DeckSchedule | None = DeckSchedule(
            groups=POPULATIONS,
            stages=(
                DeckStage(
                    name="9set-uniform",
                    weights=tuple(1.0 / len(POPULATIONS) for _ in POPULATIONS),
                ),
            ),
            same_group_prob=1.0,
        )
        routing: DeckProfileRouting | None = None
        partition: ArchetypePartition | GuildPartition | None = None
    elif config.arm in GUILD_SPECIALIST_CODE:
        source, partition = build_guild_roster(
            train_by_set, target_guilds=STAGE1B_GUILDS
        )
        schedule = None
        routing = DeckProfileRouting(
            group_families=partition.group_families,
            weight_profiles=partition.weight_profiles(
                target_guilds=STAGE1B_GUILDS, focus=SPECIALIST_FOCUS
            ),
            same_family_prob=1.0,
            same_group_prob=0.0,
            swap_odd_slots=True,
        )
    else:
        source, partition = build_archetype_roster(train_by_set)
        schedule = None
        routing = DeckProfileRouting(
            group_families=partition.group_families,
            weight_profiles=partition.weight_profiles(focus=SPECIALIST_FOCUS),
            same_family_prob=1.0,
            same_group_prob=0.0,
            swap_odd_slots=True,
        )

    base = tla_trophy.settings(
        config,
        policy=MODEL,
        schedule_transitions=tla_trophy.DEFAULT_SCHEDULE_TRANSITIONS,
        deck_source=source,
        deck_schedule=schedule,
    )
    assert isinstance(base.learning, DampedPolicyLearning)
    _, parent_tau = base.learning.rates(
        ANCHOR_UPDATE + 1, learner_transitions=ANCHOR_TRANSITIONS
    )

    if config.arm in STAGE1_ARMS or config.arm in STAGE1R_ARMS or config.arm in STAGE1B_ARMS:
        decay_start = STAGE1_DECAY_START
        decay_len = STAGE1_DECAY_LEN
    elif config.arm == "s2-specialist-coev":
        decay_start = 400 * DECISIONS_PER_UPDATE
        decay_len = 200 * DECISIONS_PER_UPDATE
    elif config.arm == "s2-generalist-control":
        decay_start = 800 * DECISIONS_PER_UPDATE
        decay_len = 400 * DECISIONS_PER_UPDATE
    else:
        decay_start = 400 * DECISIONS_PER_UPDATE
        decay_len = 200 * DECISIONS_PER_UPDATE

    if config.arm in STAGE1R_ARMS:
        # Full schedule reset: parent peak_lr=1e-4 + fresh tau power-law decay over the 800u horizon.
        learning = base.learning.model_copy(
            update={
                "warmup_transitions": WARMUP_TRANSITIONS,
                "decision_schedule": LearnerDecisionSchedule(
                    transitions=STAGE1_UPDATES * DECISIONS_PER_UPDATE
                ),
                "wsd_schedule": WsdSchedule(
                    peak_lr=PEAK_LR_RESET,
                    final_lr=FINAL_LR,
                    decay_start_transitions=decay_start,
                    decay_transitions=decay_len,
                    decay_kind="cosine",
                ),
                "tau_scale": 0.1,
                "tau_power": 0.3,
                "ema": 0.99,
                "ema_warmup": True,
            }
        )
    else:
        learning = base.learning.model_copy(
            update={
                "warmup_transitions": WARMUP_TRANSITIONS,
                "wsd_schedule": WsdSchedule(
                    peak_lr=PEAK_LR,
                    final_lr=FINAL_LR,
                    decay_start_transitions=decay_start,
                    decay_transitions=decay_len,
                    decay_kind="cosine",
                ),
                "tau_scale": parent_tau,
                "tau_power": 0.0,
                "ema": 0.99,
                "ema_warmup": True,
            }
        )
    resolved = base.model_copy(
        update={
            "learning": learning,
            "checkpoint_learner": False,
        }
    )
    return resolved, routing, partition


def train(config: Config) -> None:
    from manabot.backends.torch.runtime import admit_execution

    admit_execution(config.device)
    with track(clocks=CLOCKS, config=config, strict=True) as run:
        settings, routing, partition = _build_9set_settings(config)
        anchor_path = None if config.fixture else run.input("anchor.safetensors")
        if anchor_path is not None:
            settings = settings.model_copy(update={"pretrained": anchor_path})
        if partition is not None:
            atomic_json(run.out / "archetype-partition-audit.json", partition.audit())

        # Homogeneous 2-seat self-play controls use the untouched standing loop.
        if config.arm in ("s1-generalist-control", "s2-generalist-control"):
            self_play(settings, run, updates=config.updates)
            return

        assert routing is not None
        # For CPU fixture smokes without external R2 inputs, synthesize a local anchor.
        if config.fixture:
            from manabot.training.loops.self_play import Counts, create, write_policy

            seed_learner, seed_ema = create(settings, seed=run.seed)
            assert seed_ema is not None
            anchor_path = write_policy(
                seed_ema,
                settings,
                Counts(),
                run.out / "fixture-anchor.safetensors",
                "ema",
                seed=run.seed,
            )

        assert anchor_path is not None
        if config.arm in SPECIALIST_ARCHETYPE or config.arm in GUILD_SPECIALIST_CODE:
            learner_profile = (
                PROFILE_BY_ARCHETYPE[SPECIALIST_ARCHETYPE[config.arm]]
                if config.arm in SPECIALIST_ARCHETYPE
                else PROFILE_BY_GUILD[GUILD_SPECIALIST_CODE[config.arm]]
            )
            is_reset = config.arm in STAGE1R_ARMS
            pulse_window = 8 if config.fixture else STAGE1_PULSE_WINDOW
            league = PoolLeague(
                self_play=settings,
                routing=routing,
                learner_deck_profile=learner_profile,
                opponents=(
                    PoolOpponent(
                        name="self",
                        deck_profile=PROFILE_NATURAL,
                        checkpoint=None,
                        fixed_share=0.80 if is_reset else 0.50,
                    ),
                    PoolOpponent(
                        name="anchor-u2500",
                        deck_profile=PROFILE_NATURAL,
                        checkpoint=anchor_path,
                        fixed_share=0.20 if is_reset else 0.50,
                    ),
                ),
                entropy_pulse=None
                if is_reset
                else EntropyPulse(
                    window_transitions=pulse_window,
                    tau_boost=3.0,
                    collection_kl_scale=0.5,
                    decay_kind="cosine",
                ),
            )
            pool_league(league, run, updates=config.updates)
            return

        if config.arm == "s2-generalist-self-pool":
            league = PoolLeague(
                self_play=settings,
                routing=routing,
                learner_deck_profile=PROFILE_NATURAL,
                opponents=(
                    PoolOpponent(
                        name="self",
                        deck_profile=PROFILE_NATURAL,
                        checkpoint=None,
                        fixed_share=0.30,
                    ),
                    PoolOpponent(
                        name="anchor-u2500",
                        deck_profile=PROFILE_NATURAL,
                        checkpoint=anchor_path,
                        fixed_share=None,
                    ),
                ),
                pfsp_power=2.0,
                uniform_floor=0.20,
                lag_every=1 if config.fixture else 150,
                max_lagged=2 if config.fixture else 3,
                lag_deck_profile=PROFILE_NATURAL,
            )
            pool_league(league, run, updates=config.updates)
            return

        spec_paths: dict[MacroArchetype, Path] = {
            arch: (
                anchor_path
                if config.fixture
                else run.input(_stage1_specialist_input_name(arch))
            )
            for arch in ARCHETYPES
        }

        if config.arm == "s2-generalist-league":
            league = PoolLeague(
                self_play=settings,
                routing=routing,
                learner_deck_profile=PROFILE_NATURAL,
                opponents=(
                    PoolOpponent(
                        name="self",
                        deck_profile=PROFILE_NATURAL,
                        checkpoint=None,
                        fixed_share=0.30,
                    ),
                    PoolOpponent(
                        name="anchor-u2500",
                        deck_profile=PROFILE_NATURAL,
                        checkpoint=anchor_path,
                        fixed_share=None,
                    ),
                    *(
                        PoolOpponent(
                            name=f"s1-{arch}",
                            deck_profile=PROFILE_BY_ARCHETYPE[arch],
                            checkpoint=spec_paths[arch],
                            fixed_share=None,
                        )
                        for arch in ARCHETYPES
                    ),
                ),
                pfsp_power=2.0,
                uniform_floor=0.20,
                lag_every=1 if config.fixture else 150,
                max_lagged=2 if config.fixture else 3,
                lag_deck_profile=PROFILE_NATURAL,
            )
            pool_league(league, run, updates=config.updates)
            return

        if config.arm == "s2-specialist-coev":
            coev = CoevolutionLeague(
                self_play=settings,
                routing=routing,
                agents=tuple(
                    CoevolutionAgent(
                        name=arch,
                        pretrained=spec_paths[arch],
                        deck_profile=PROFILE_BY_ARCHETYPE[arch],
                    )
                    for arch in ARCHETYPES
                ),
                self_mirror_prob=0.20,
                pfsp_power=1.5,
                uniform_floor=0.25,
            )
            coevolution_league(coev, run, updates=config.updates)
            return

        raise ValueError(f"unknown arm {config.arm!r}")


def _env_vars(threads: int, *, fixture: bool) -> tuple[Variable, ...]:
    root = str(tla_trophy.ROOT)
    base = tuple(
        Variable(name=name, value=str(threads))
        for name in ("OMP_NUM_THREADS", "MKL_NUM_THREADS")
    )
    if fixture:
        return (
            Variable(name="UV_WORKING_DIR", value=root),
            Variable(name="UV_NO_SYNC", value="1"),
            *base,
        )
    return (
        Variable(name="TORCHINDUCTOR_COMPILE_THREADS", value="2"),
        Variable(name="PYTORCH_CUDA_ALLOC_CONF", value="expandable_segments:True"),
        *base,
    )


def _selected_stage() -> Literal["stage1", "stage1r", "stage1b", "stage2a", "stage2", "all"]:
    raw = os.environ.get("MANABOT_LEAGUE_STAGE", "stage1").strip().lower()
    if raw not in ("stage1", "stage1r", "stage1b", "stage2a", "stage2", "all"):
        raise ValueError(
            "MANABOT_LEAGUE_STAGE must be 'stage1', 'stage1r', 'stage1b', 'stage2a', 'stage2', or 'all', "
            f"got {raw!r}"
        )
    return raw  # type: ignore[return-value]


def training_jobs(
    revision: str | None = None,
    hours: float = COLAB_LEASE_HOURS,
    fixture: bool = False,
    usd_per_run: float | None = None,
    max_attempts: int = TRAIN_MAX_ATTEMPTS,
) -> list[TrainingJob[Config]]:
    """Declare training jobs for the selected stage (`MANABOT_LEAGUE_STAGE`)."""
    stage = _selected_stage()
    arms: tuple[Arm, ...]
    if stage == "stage1":
        arms = STAGE1_ARMS
    elif stage == "stage1r":
        arms = STAGE1R_ARMS
    elif stage == "stage1b":
        arms = STAGE1B_ARMS
    elif stage == "stage2a":
        arms = STAGE2_GENERALIST_ARMS
    elif stage == "stage2":
        arms = STAGE2_ARMS
    else:
        arms = ALL_ARMS

    root = str(tla_trophy.ROOT)
    base_inputs = (*(corpus_input(pop) for pop in POPULATIONS), anchor_input())
    jobs: list[TrainingJob[Config]] = []
    for arm in arms:
        updates, stride = _arm_updates_and_stride(arm)
        needs_s1 = arm in ("s2-generalist-league", "s2-specialist-coev")
        if needs_s1 and not fixture:
            missing = [a for a in ARCHETYPES if a not in STAGE1_SPECIALIST_INPUTS]
            if missing:
                raise ValueError(
                    f"{arm} requires pinned STAGE1_SPECIALIST_INPUTS for {missing}; "
                    "finish and evaluate Stage 1 before launching Stage 2"
                )
            job_inputs = (
                *base_inputs,
                *(STAGE1_SPECIALIST_INPUTS[a] for a in ARCHETYPES),
            )
        else:
            job_inputs = base_inputs
        smoke_streams = 12 if arm == "s2-specialist-coev" else 4
        smoke = tla_trophy.smoke_config(
            Config,
            arm=arm,
            fixture=True,
            updates=2,
            checkpoint_every=1,
            streams=smoke_streams,
        )
        full = Config(arm=arm, updates=updates, checkpoint_every=stride)
        job_max_usd = (
            Decimal(str(usd_per_run))
            if usd_per_run is not None
            else (
                STAGE1_MAX_USD
                if (arm in STAGE1_ARMS or arm in STAGE1R_ARMS or arm in STAGE1B_ARMS)
                else (
                    STAGE2_CONTROL_MAX_USD
                    if arm == "s2-generalist-control"
                    else STAGE2_MAX_USD
                )
            )
        )
        resources = COEV_RESOURCES if arm == "s2-specialist-coev" else TRAIN_RESOURCES
        jobs.append(
            TrainingJob(
                name=arm,
                train=train,
                config=smoke if fixture else full,
                smoke=smoke,
                seeds=SEEDS,
                repo=None if fixture else root,
                revision=revision,
                setup=None if fixture else machine_setup(" --extra artifacts"),
                inputs=() if fixture else job_inputs,
                extras=() if fixture else ("artifacts",),
                environment=_env_vars(1 if fixture else full.threads, fixture=fixture),
                resources=None if fixture else resources,
                max_hours=hours,
                max_usd=job_max_usd,
                max_attempts=max_attempts,
            )
        )
    return jobs


# ---------------------------------------------------------------------------
# Held-out 9-set evaluation (local M4 Max MLX bf16, $0 rental)


class Deal(TrophyDeal):
    population: Population


@cache
def _held_out_pool_count(population: Population) -> int:
    return len(playable_population_pools(population, "held_out"))


def _held_out_deal(population: Population, index: int, *, smoke: bool = False) -> Deal:
    count = _held_out_pool_count(population)
    half = count // 2
    if index < half:
        first = 2 * index
        second = 2 * index + 1
    else:
        offset = index - half
        first = (2 * offset) % count
        second = (2 * offset + 3) % count
    return Deal(
        population=population,
        first=first,
        second=second,
        seed=DEAL_SEEDS[population] + index,
        precision="float32" if smoke else "bf16",
    )


def pairing_spec(match: Match[Deal]) -> PairingSpec:
    deal = Deal.model_validate(match.config)
    pools = playable_population_pools(deal.population, "held_out")
    return filtered_pool_pairing(
        deal,
        pools,
        corpus_input(deal.population).sha256,
        arena=f"archetype-league-{deal.population.lower()}",
    )


def play_batch(matches: Sequence[Match[Deal]], emit: Emit[Deal]) -> None:
    play_deals(matches, emit, pairing_spec)


def held_out_archetype_map(
    populations: Sequence[Population] = POPULATIONS,
) -> dict[Population, dict[str, MacroArchetype]]:
    """Map every held-out pool ID to its train-fitted macro-archetype (zero leakage)."""
    train_by_set = {pop: playable_population_pools(pop, "train") for pop in populations}
    _, partition = build_archetype_roster(train_by_set)
    result: dict[Population, dict[str, MacroArchetype]] = {}
    for pop in populations:
        held = playable_population_pools(pop, "held_out")
        labels = partition.classify(pop, pool_profiles(pop, held))
        result[pop] = {pool.id: label for pool, label in zip(held, labels, strict=True)}
    return result


def held_out_deck_coordinates(
    populations: Sequence[Population] = POPULATIONS,
) -> dict[Population, dict[str, dict[str, object]]]:
    """Map every held-out pool ID to its shared Track 6 `Color (Guild) x Macro` coords."""
    from manabot.training.guild_curriculum import guild_labels

    train_by_set = {pop: playable_population_pools(pop, "train") for pop in populations}
    _, macro_partition = build_archetype_roster(train_by_set)
    result: dict[Population, dict[str, dict[str, object]]] = {}
    for pop in populations:
        held = playable_population_pools(pop, "held_out")
        profiles = pool_profiles(pop, held)
        macros = macro_partition.classify(pop, profiles)
        guilds = guild_labels(profiles)
        color_coords, macro_coords = standardized_deck_coords(profiles)
        result[pop] = {
            pool.id: {
                "macro": macro,
                "guild": guild,
                "color_coords": color_coords[i].tolist(),
                "macro_coords": macro_coords[i].tolist(),
            }
            for i, (pool, macro, guild) in enumerate(
                zip(held, macros, guilds, strict=True)
            )
        }
    return result


def _eval_job(
    name: str,
    population: Population,
    environment: Environment,
    checkpoint: CheckpointRecord,
    deals: Iterable[int],
    opponent: Code | Aligned | CheckpointPlayer,
    games: int,
    *,
    smoke: bool = False,
    tags: tuple[str, ...] = (),
) -> EvalJob:
    return EvalJob(
        play_batch=play_batch,
        checkpoints=(checkpoint,),
        tournament=Benchmark(
            name=name,
            environment=environment,
            seatings=tuple(
                Seating(
                    name=f"{name} deal {i + 1}",
                    players=(CheckpointSlot(), opponent),
                    config=_held_out_deal(population, i, smoke=smoke),
                    games=games,
                    tags=tags,
                )
                for i in deals
            ),
            rollups=CARD_ROLLUPS,
        ),
        inputs=(corpus_input(population),),
        setup=machine_setup(" --extra artifacts --extra evaluation"),
        extras=("artifacts", "evaluation"),
        workers=1,
        max_hours=2.0,
        max_usd=Decimal("0.10"),
        max_attempts=1,
    )


def _is_smoke_state(state: ExperimentState) -> bool:
    if not state.runs:
        return False
    return all(
        max(
            (int(c.at.get("updates", 0)) for c in run.checkpoints),
            default=0,
        )
        <= 10
        for run in state.runs
    )


def eval_jobs(state: ExperimentState) -> list[EvalJob]:
    smoke_mode = _is_smoke_state(state)
    # Keyed by (arm, role, seed, update) -> (job_name, checkpoint).
    checkpoints: dict[tuple[str, str, int, int], tuple[str, CheckpointRecord]] = {}
    for run in state.runs:
        if run.launch not in ALL_ARMS or run.seed not in SEEDS:
            continue
        wanted_roles = (
            tuple(f"policy-{a}" for a in ARCHETYPES)
            if run.launch == "s2-specialist-coev"
            else ("policy",)
        )
        for checkpoint in run.checkpoints:
            if checkpoint.role not in wanted_roles:
                continue
            update = int(checkpoint.at.get("updates", 0))
            checkpoints[run.launch, checkpoint.role, run.seed, update] = (
                run.job,
                checkpoint,
            )
    if not checkpoints:
        return []

    completed = {
        er.name.rsplit("-", 1)[0] for er in state.eval_runs if er.state == "finished"
    }
    line_count = Counter((line.job, line.role) for line in state.lines)
    files = source_bundle_sha256(
        [
            *scoring_sources(),
            Path(limited_pools.__file__).resolve(),
            Path(__file__).resolve(),
        ]
    )
    heuristic = trophy_heuristic(HEURISTIC_VERSION)
    card_digest = managym.world_identity()["card_digest"]
    if smoke_mode:
        eval_pops: tuple[Population, ...] = ("TLA",)
    elif raw_pops := os.environ.get("MANABOT_EVAL_POPS", "").strip():
        requested = tuple(p.strip().upper() for p in raw_pops.split(",") if p.strip())
        unknown = [p for p in requested if p not in POPULATIONS]
        if unknown:
            raise ValueError(f"unknown MANABOT_EVAL_POPS entries: {unknown}")
        eval_pops = requested  # type: ignore[assignment]
    else:
        eval_pops = POPULATIONS
    jobs: list[EvalJob] = []

    for population in eval_pops:
        prefix = population.lower()
        environment = Environment(
            name=f"archetype-league-{prefix}",
            files=files,
            config={
                "population": population,
                "pools": corpus_input(population).sha256,
                "heuristic_version": HEURISTIC_VERSION,
                "card_digest": card_digest,
            },
        )
        # 1. Held-out ladder + endpoint extension vs native-v4.
        for (arm, role, seed, update), (job, checkpoint) in sorted(checkpoints.items()):
            endpoint_u, _ = _arm_updates_and_stride(arm)  # type: ignore[arg-type]
            if smoke_mode and update != 2:
                continue
            if not smoke_mode and update == 0 and arm != "s1-generalist-control":
                continue
            role_suffix = "" if role == "policy" else f"-{role.removeprefix('policy-')}"
            base_deals = range(1) if smoke_mode else LADDER_DEALS
            base_name = (
                f"{prefix}-native-v4-{'smoke' if smoke_mode else '16'}"
                f"-{arm}{role_suffix}-{seed}-u{update}"
            )
            if base_name not in completed:
                jobs.append(
                    _eval_job(
                        base_name,
                        population,
                        environment,
                        checkpoint,
                        base_deals,
                        heuristic,
                        line_count[job, role],
                        smoke=smoke_mode,
                        tags=(f"{prefix}-native-v4",),
                    )
                )
            if not smoke_mode and update == endpoint_u:
                extra_name = (
                    f"{prefix}-native-v4-extra-48-{arm}{role_suffix}-{seed}-u{update}"
                )
                if extra_name not in completed:
                    jobs.append(
                        _eval_job(
                            extra_name,
                            population,
                            environment,
                            checkpoint,
                            ENDPOINT_EXTRA_DEALS,
                            heuristic,
                            line_count[job, role],
                            tags=(f"{prefix}-native-v4-endpoint",),
                        )
                    )

        if smoke_mode:
            continue

        # 2. Stage 1 u800 H2H: all 6 pairs + each arm vs u0 warm anchor (64 deals/set).
        for seed in SEEDS:
            for left, right in combinations(STAGE1_ARMS, 2):
                a_entry = checkpoints.get((left, "policy", seed, STAGE1_UPDATES))
                b_entry = checkpoints.get((right, "policy", seed, STAGE1_UPDATES))
                if a_entry is None or b_entry is None:
                    continue
                name = f"{prefix}-s1-h2h-64-{left}-vs-{right}-{seed}-u{STAGE1_UPDATES}"
                if name not in completed:
                    job_a, ckpt_a = a_entry
                    job_b, _ = b_entry
                    jobs.append(
                        _eval_job(
                            name,
                            population,
                            environment,
                            ckpt_a,
                            ENDPOINT_DEALS,
                            Aligned(
                                clock="updates", job=job_b, seed=seed, role="policy"
                            ),
                            line_count[job_a, "policy"],
                            tags=(f"{prefix}-s1-h2h",),
                        )
                    )
            u0_anchor = checkpoints.get(("s1-generalist-control", "policy", seed, 0))
            if u0_anchor is not None:
                _, u0_ckpt = u0_anchor
                for arm in (*STAGE1_ARMS, *STAGE1R_ARMS, *STAGE1B_ARMS):
                    end = checkpoints.get((arm, "policy", seed, STAGE1_UPDATES))
                    if end is None:
                        continue
                    name = f"{prefix}-s1-vs-u0-64-{arm}-{seed}-u{STAGE1_UPDATES}"
                    if name not in completed:
                        job_a, ckpt_a = end
                        jobs.append(
                            _eval_job(
                                name,
                                population,
                                environment,
                                ckpt_a,
                                ENDPOINT_DEALS,
                                checkpoint_player(u0_ckpt.ref),
                                line_count[job_a, "policy"],
                                tags=(f"{prefix}-s1-vs-u0",),
                            )
                        )

            # 2a-reset. Schedule-reset probe H2H vs s1-generalist-control & s1-specialist-aggro.
            reset_entry = checkpoints.get(
                ("s1-specialist-aggro-reset", "policy", seed, STAGE1_UPDATES)
            )
            if reset_entry is not None:
                job_r, ckpt_r = reset_entry
                for opp_arm in ("s1-generalist-control", "s1-specialist-aggro"):
                    opp_entry = checkpoints.get((opp_arm, "policy", seed, STAGE1_UPDATES))
                    if opp_entry is None:
                        continue
                    name = f"{prefix}-s1r-h2h-64-s1-specialist-aggro-reset-vs-{opp_arm}-{seed}-u{STAGE1_UPDATES}"
                    if name not in completed:
                        job_o, _ = opp_entry
                        jobs.append(
                            _eval_job(
                                name,
                                population,
                                environment,
                                ckpt_r,
                                ENDPOINT_DEALS,
                                Aligned(
                                    clock="updates",
                                    job=job_o,
                                    seed=seed,
                                    role="policy",
                                ),
                                line_count[job_r, "policy"],
                                tags=(f"{prefix}-s1r-h2h",),
                            )
                        )

            # 2b. Stage 1B u800 H2H: each guild specialist vs s1-generalist-control + pairwise.
            s1_ctrl_end = checkpoints.get(
                ("s1-generalist-control", "policy", seed, STAGE1_UPDATES)
            )
            if s1_ctrl_end is not None:
                job_ctrl, _ = s1_ctrl_end
                for guild_arm in STAGE1B_ARMS:
                    g_entry = checkpoints.get(
                        (guild_arm, "policy", seed, STAGE1_UPDATES)
                    )
                    if g_entry is None:
                        continue
                    name = f"{prefix}-s1b-h2h-64-{guild_arm}-vs-s1-generalist-control-{seed}-u{STAGE1_UPDATES}"
                    if name not in completed:
                        job_g, ckpt_g = g_entry
                        jobs.append(
                            _eval_job(
                                name,
                                population,
                                environment,
                                ckpt_g,
                                ENDPOINT_DEALS,
                                Aligned(
                                    clock="updates",
                                    job=job_ctrl,
                                    seed=seed,
                                    role="policy",
                                ),
                                line_count[job_g, "policy"],
                                tags=(f"{prefix}-s1b-h2h",),
                            )
                        )
            for left, right in combinations(STAGE1B_ARMS, 2):
                a_entry = checkpoints.get((left, "policy", seed, STAGE1_UPDATES))
                b_entry = checkpoints.get((right, "policy", seed, STAGE1_UPDATES))
                if a_entry is None or b_entry is None:
                    continue
                name = (
                    f"{prefix}-s1b-h2h-64-{left}-vs-{right}-{seed}-u{STAGE1_UPDATES}"
                )
                if name not in completed:
                    job_a, ckpt_a = a_entry
                    job_b, _ = b_entry
                    jobs.append(
                        _eval_job(
                            name,
                            population,
                            environment,
                            ckpt_a,
                            ENDPOINT_DEALS,
                            Aligned(
                                clock="updates", job=job_b, seed=seed, role="policy"
                            ),
                            line_count[job_a, "policy"],
                            tags=(f"{prefix}-s1b-h2h",),
                        )
                    )

            # 3. Stage 2 equal-decision (u1200) and equal-time (u1600) generalist H2H.
            s2_generalists = (
                "s2-generalist-control",
                "s2-generalist-self-pool",
                "s2-generalist-league",
            )
            for left, right in combinations(s2_generalists, 2):
                a_entry = checkpoints.get((left, "policy", seed, STAGE2_LEAGUE_UPDATES))
                b_entry = checkpoints.get(
                    (right, "policy", seed, STAGE2_LEAGUE_UPDATES)
                )
                if a_entry is None or b_entry is None:
                    continue
                name = f"{prefix}-s2-h2h-64-{left}-vs-{right}-{seed}-u{STAGE2_LEAGUE_UPDATES}"
                if name not in completed:
                    job_a, ckpt_a = a_entry
                    job_b, _ = b_entry
                    jobs.append(
                        _eval_job(
                            name,
                            population,
                            environment,
                            ckpt_a,
                            ENDPOINT_DEALS,
                            Aligned(
                                clock="updates", job=job_b, seed=seed, role="policy"
                            ),
                            line_count[job_a, "policy"],
                            tags=(f"{prefix}-s2-h2h-eq-dec",),
                        )
                    )
            # Equal-wall-time H2H: s2-generalist-league & self-pool @u600 vs s2-generalist-control @u1200.
            ctrl_wall = checkpoints.get(
                ("s2-generalist-control", "policy", seed, STAGE2_CONTROL_UPDATES)
            )
            if ctrl_wall is not None:
                _, ckpt_b = ctrl_wall
                for s2_arm, short_label in (
                    ("s2-generalist-league", "league"),
                    ("s2-generalist-self-pool", "self-pool"),
                ):
                    arm_end = checkpoints.get((s2_arm, "policy", seed, STAGE2_LEAGUE_UPDATES))
                    if arm_end is None:
                        continue
                    name = (
                        f"{prefix}-s2-h2h-eqtime-64-{short_label}-u{STAGE2_LEAGUE_UPDATES}"
                        f"-vs-control-u{STAGE2_CONTROL_UPDATES}-{seed}"
                    )
                    if name not in completed:
                        job_a, ckpt_a = arm_end
                        jobs.append(
                            _eval_job(
                                name,
                                population,
                                environment,
                                ckpt_a,
                                ENDPOINT_DEALS,
                                checkpoint_player(ckpt_b.ref),
                                line_count[job_a, "policy"],
                                tags=(f"{prefix}-s2-h2h-eq-time",),
                            )
                        )
            # Also evaluate every Stage 2 endpoint vs u0 warm anchor (64 deals/set).
            if u0_anchor is not None:
                _, u0_ckpt = u0_anchor
                for s2_arm in STAGE2_GENERALIST_ARMS:
                    end_u, _ = _arm_updates_and_stride(s2_arm)
                    end = checkpoints.get((s2_arm, "policy", seed, end_u))
                    if end is None:
                        continue
                    name = f"{prefix}-s2-vs-u0-64-{s2_arm}-{seed}-u{end_u}"
                    if name not in completed:
                        job_a, ckpt_a = end
                        jobs.append(
                            _eval_job(
                                name,
                                population,
                                environment,
                                ckpt_a,
                                ENDPOINT_DEALS,
                                checkpoint_player(u0_ckpt.ref),
                                line_count[job_a, "policy"],
                                tags=(f"{prefix}-s2-vs-u0",),
                            )
                        )
            # Co-evolution specialists @u600 vs Stage 1 specialists @u800 & s2-control@u1200.
            s2_ctrl_1200 = checkpoints.get(
                ("s2-generalist-control", "policy", seed, STAGE2_LEAGUE_UPDATES)
            )
            for arch in ARCHETYPES:
                role = f"policy-{arch}"
                coev_entry = checkpoints.get(
                    ("s2-specialist-coev", role, seed, STAGE2_COEV_UPDATES)
                )
                if coev_entry is None:
                    continue
                job_c, ckpt_c = coev_entry
                s1_counterpart = checkpoints.get(
                    (f"s1-specialist-{arch}", "policy", seed, STAGE1_UPDATES)
                )
                if s1_counterpart is not None:
                    name = f"{prefix}-s2-coev-{arch}-vs-s1-{arch}-64-{seed}"
                    if name not in completed:
                        jobs.append(
                            _eval_job(
                                name,
                                population,
                                environment,
                                ckpt_c,
                                ENDPOINT_DEALS,
                                checkpoint_player(s1_counterpart[1].ref),
                                line_count[job_c, role],
                                tags=(f"{prefix}-s2-coev-h2h",),
                            )
                        )
                if s2_ctrl_1200 is not None:
                    name = f"{prefix}-s2-coev-{arch}-vs-s2-control-64-{seed}"
                    if name not in completed:
                        jobs.append(
                            _eval_job(
                                name,
                                population,
                                environment,
                                ckpt_c,
                                ENDPOINT_DEALS,
                                checkpoint_player(s2_ctrl_1200[1].ref),
                                line_count[job_c, role],
                                tags=(f"{prefix}-s2-coev-h2h",),
                            )
                        )
    return jobs


def report() -> Report:
    title = "Archetype specialists and multi-policy league on 9-set Big Scene"
    per_set_curves = tuple(
        Curve(
            title=f"{population} held-out score against native-v4",
            matches=Matches(tag=f"{population.lower()}-native-v4"),
        )
        for population in POPULATIONS
    )
    lead = Curve(
        title="Held-out score against native-v4, 8 sets pooled",
        matches=tuple(
            Matches(tag=f"{population.lower()}-native-v4")
            for population in POPULATIONS
            if population != "MSH"
        ),
        caption=(
            "Every arm branched from the same warm 9-set generalist (77.17% vs native-v4). "
            "Plain two-seat self-play kept climbing to 78.52% at u800; each one-seat "
            "specialist, macro or guild, finished 1.2 to 2.6 points behind it overall."
        ),
    )
    league_panels = (
        Series(
            title="PFSP opponent pool win-rate EMA",
            keys=(
                "league/opp/self/winrate_ema",
                "league/opp/anchor-u2500/winrate_ema",
                "league/opp/s1-aggro/winrate_ema",
                "league/opp/s1-midrange/winrate_ema",
                "league/opp/s1-control/winrate_ema",
            ),
        ),
        Series(
            title="PFSP opponent pool sampling share",
            keys=(
                "league/opp/self/share",
                "league/opp/anchor-u2500/share",
                "league/opp/s1-aggro/share",
                "league/opp/s1-midrange/share",
                "league/opp/s1-control/share",
            ),
        ),
        Series(
            title="Co-evolution pairwise win-rate EMA",
            keys=(
                "coev/pair/aggro_vs_midrange/winrate_a_ema",
                "coev/pair/aggro_vs_control/winrate_a_ema",
                "coev/pair/midrange_vs_control/winrate_a_ema",
            ),
        ),
    )
    return self_play_report(other_metrics=True).model_copy(
        update={
            "title": title,
            "summary": (
                "Exploratory single-seed screen on warm 9-set W384L12_P6 (~$22.50 of $25): one-seat "
                "archetype specialists do specialize, and macro partitions (aggro/midrange/control) "
                "specialize more cleanly than guild partitions (RW/BU/BG), but every specialist trails "
                "plain two-seat self-play by 1.2-2.6 pp overall. Resetting LR and entropy on warm weights "
                "hurt (-5.25 pp on its own slice). The generalist-vs-specialist league run was not "
                "completed, so the league question stays open."
            ),
            "tier": "experiment",
            "verdict": "inconclusive",
            "tags": (
                "training",
                "league",
                "specialists",
                "pfsp",
                "coevolution",
                "warm-start",
                "scene",
                "multi-set",
            ),
            "revisit": (
                "Resume s2-generalist-league@40902 (u16->u600) within the remaining $2.50 once the source upload clears",
                "Test symmetric 1-seat-per-learner specialist co-evolution (s2-specialist-coev) to eliminate 1-seat frozen-anchor drag",
                "Re-enable MSH in 9-set automated sweeps after defect Task 4aa838 is fixed",
            ),
            "baseline": "s1-generalist-control",
            "clock": "updates",
            "score": Score(table="plays", value="score", reference=0.5, range=(0, 1)),
            "evals": per_set_curves,
            "lead": lead,
            "body": markdown_file(
                "reports/archetype_league.md",
                section=title,
                include_heading=False,
                slots={"league_dynamics": league_panels},
            ),
        }
    )
