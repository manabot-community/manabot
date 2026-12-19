"""Declarative Manabot research ontology and idempotent sync to Etude Server.

Maintains Manabot's Inquiry DAG, living research documents, experiment links,
scoped Findings, and external literature Papers on Etude Server.

Usage:
    # Preview the ontology offline:
    uv run --no-sync python scripts/sync_etude_ontology.py --dry-run

    # Apply inquiries, experiment links, findings, and papers to Etude Server:
    doppler run -p manabot -c prd -- uv run --no-sync python scripts/sync_etude_ontology.py
"""

from __future__ import annotations

import argparse
from dataclasses import dataclass
from pathlib import Path
from typing import Literal

ROOT = Path(__file__).resolve().parents[1]
type InquiryStatus = Literal["active", "answered", "parked"]
type FindingStanding = Literal[
    "hypothesis",
    "reported",
    "supported",
    "qualified",
    "inconclusive",
    "refuted",
    "superseded",
]
type FindingResult = Literal["positive", "negative", "inconclusive", "mixed"]
type EvidenceStance = Literal["supports", "qualifies", "refutes"]
type PaperIdentityKind = Literal["arxiv", "doi", "url"]


@dataclass(frozen=True)
class InquirySpec:
    slug: str
    title: str
    statement: str
    refines: tuple[str, ...] = ()
    scope: str = ""
    useful_evidence: str = ""
    status: InquiryStatus = "active"
    owner: str | None = None
    body_file: str | None = None
    experiments: tuple[str, ...] = ()


@dataclass(frozen=True)
class EvidenceSpec:
    experiment: str
    stance: EvidenceStance = "supports"
    note: str = ""


@dataclass(frozen=True)
class FindingSpec:
    id: str
    statement: str
    standing: FindingStanding
    result: FindingResult
    inquiries: tuple[str, ...]
    evidence: tuple[EvidenceSpec, ...]
    scope: str = ""
    limitations: str = ""
    uncertainty: str = ""
    revisit_when: tuple[str, ...] = ()


@dataclass(frozen=True)
class PaperPlacementSpec:
    inquiry: str
    reports: str
    transfer_limit: str


@dataclass(frozen=True)
class PaperSpec:
    id: str
    identity_kind: PaperIdentityKind
    identity_value: str
    title: str
    authors: tuple[str, ...]
    year: int | None
    venue: str
    url: str = ""
    placements: tuple[PaperPlacementSpec, ...] = ()


INQUIRIES: tuple[InquirySpec, ...] = (
    InquirySpec(
        slug="self-play-recipe",
        title="Standing self-play recipe & optimization",
        statement=(
            "Find the strongest pure self-play training recipe, learning-rate schedule, "
            "batch closure, and regularization per training hour and dollar."
        ),
        scope="Two-seat self-play RL on Limited trophy decks (TLA, FDN, 9-set) without reward shaping.",
        useful_evidence="Matched active GPU-hour 4-leg crossed paired deals across >=2 seeds plus native-v4 anchor.",
        owner="wave:self-play",
        body_file="experiments/reports/digest_tla_training_recipe.md",
        experiments=(
            "milestone_elemental_to_tla",
            "digest_tla_training_recipe",
            "elemental",
            "batched_baseline",
            "tla_trophies",
            "tla_trophies_colab",
            "tla_trophies_floor",
            "tla_trophies_kickstart",
            "tla_aligned_bf16",
            "tla_learning_utilization",
            "tla_teacher_actor_rows",
            "tla_frontier",
            "tla_frontier_snapshots",
            "mana_taps",
        ),
    ),
    InquirySpec(
        slug="systems-and-throughput",
        title="Training & evaluation throughput and GPU packing",
        statement=(
            "Maximize replay-verified games per hour and per dollar through stream packing, "
            "compilation, hardware selection, and Etude execution."
        ),
        scope="CUDA (L4, L40S, RTX PRO 6000) and Apple Silicon MLX training and evaluation loops.",
        useful_evidence="Interleaved same-host timing with BF16 gradient/critic parity and zero replay drift.",
        owner="wave:infra",
        body_file="experiments/reports/digest_throughput_and_infra.md",
        experiments=(
            "digest_throughput_and_infra",
            "gpu_packing_bench",
            "collection_overlap",
            "etude_execution",
            "mini_baseline_backends",
            "tla_compile",
            "tla_scene_throughput",
            "tla_scene_program_compile",
        ),
    ),
    InquirySpec(
        slug="batch-and-horizon",
        title="Batch closure, decision horizon, and epochs",
        statement=(
            "Understand how complete-game vs exact-quota collection, decisions per stream, "
            "and learner epochs trade throughput against playing strength."
        ),
        refines=("self-play-recipe", "systems-and-throughput"),
        scope="VectorEnv two-seat collection closure and learner epoch count on Scene and v11.",
        useful_evidence="Matched active-time and matched-decision H2H win rate plus VRAM and decisions/s.",
        owner="wave:self-play",
        experiments=(
            "tla_batch_closure_scene",
            "tla_quota_decision_horizon",
            "tla_learning_utilization",
        ),
    ),
    InquirySpec(
        slug="damping-and-schedules",
        title="KL damping, EMA, and learning-rate schedules",
        statement=(
            "Tune dual reverse-KL damping, logit z-loss, EMA export, and WSD learning-rate "
            "schedules for stable long-horizon self-play."
        ),
        refines=("self-play-recipe",),
        scope="Policy logit drift, magnet KL schedule, EMA decay, and warmup-stable-decay LR.",
        useful_evidence="Long-horizon u1000+ stability, combat-saturation diagnostics, and H2H at equal time.",
        owner="wave:self-play",
        experiments=(
            "tla_trophies_floor",
            "tla_scene_ema_check",
            "wsd_schedule",
        ),
    ),
    InquirySpec(
        slug="scene-architecture",
        title="Scene representation & policy architecture",
        statement=(
            "Represent variable-sized Magic boards and card rules programs cleanly without "
            "opaque card-ID tables so policies scale with width and depth."
        ),
        scope="Scene graph/program encoders, packed attention, action heads, and width/depth scaling.",
        useful_evidence="Equal-time and equal-update paired strength on held-out TLA/FDN plus VRAM and step latency.",
        owner="wave:ml-research",
        body_file="experiments/reports/digest_scene_architecture.md",
        experiments=(
            "milestone_scene_and_search",
            "digest_scene_architecture",
            "tla_scene_parity",
            "tla_scene_scale",
            "tla_scene_stabilized",
            "tla_scene_encoder_2x2",
            "tla_scene_object_stats",
            "tla_scene_allocation",
            "tla_scene_big_screen",
            "tla_scene_champion_u2000",
            "tla_scene_champion_u2000_b",
            "tla_scene_champion_u2000_c",
            "tla_scene_compiled_relu",
            "tla_scene_compiled_relu_v2",
            "tla_scene_compiled_swiglu",
            "tla_scene_compiled_swiglu_v2",
            "tla_scene_next_wave",
            "tla_scene_next_wave_r2",
            "tla_scene_p6_curve",
            "tla_scene_u500_eval",
            "tla_scene_u1400_eval",
            "tla_scene_u1500_peek",
            "tla_scene_u1600_check",
            "tla_scene_u2000_eval",
            "tla_scene_w384_mid_eval",
            "tla_scene_wave2_eval",
            "scene_mode_binding",
            "scene_memory_probe",
        ),
    ),
    InquirySpec(
        slug="credit-assignment",
        title="Credit assignment, patience, and calibrated V(s)",
        statement=(
            "Improve long-horizon credit flow across turns, row selection under advantage "
            "filtering, state forking, and critic calibration V(s) under hidden information."
        ),
        scope="GAE credit clocks, advantage filtering, snapshot replay, and contested-board V(s) calibration.",
        useful_evidence="Paired H2H strength, Value Lens GapMSE on contested states, and Main 2/pass-priority behavior.",
        owner="wave:ml-research",
        body_file="experiments/reports/digest_snapshot_replay_and_forking.md",
        experiments=(
            "digest_snapshot_replay_and_forking",
            "tla_turn_lambda",
            "g4_champion_credit",
            "credit_assignment_forks",
            "state_reinjection",
        ),
    ),
    InquirySpec(
        slug="belief-modeling",
        title="Belief modeling & public history across decklists",
        statement=(
            "Infer opponent hidden hands and unseen decklists from revealed cards and public "
            "play history across open, closed Limited, and cross-set regimes."
        ),
        scope="OpponentHandPredictor, deck-belief models, public-history latents, and zero-shot card transfer.",
        useful_evidence="Held-out nats/card vs physical deals AND vs shuffled same-turn observation controls.",
        owner="wave:ml-research",
        body_file="experiments/reports/digest_belief_modeling.md",
        experiments=(
            "digest_belief_modeling",
            "belief",
            "deck_belief",
            "hand_belief",
            "cross_set_deck_belief",
            "opponent_memory",
        ),
    ),
    InquirySpec(
        slug="search-and-exit",
        title="Imperfect-information search & expert iteration",
        statement=(
            "Turn test-time search (magnetic-mirror and determinized rollouts) into stronger "
            "play at matched latency and close search back into self-play via hybrid ExIt."
        ),
        scope="Flat/tree magnetic-mirror search, auto-mana rollouts, and pure/hybrid ExIt distillation.",
        useful_evidence="Matched wall-clock latency 4-leg paired deals vs raw policy and incumbent search, plus equal-time ExIt vs pure RL.",
        owner="wave:ml-research",
        body_file="experiments/reports/digest_search.md",
        experiments=(
            "milestone_scene_and_search",
            "digest_search",
            "search_beta_and_heuristic",
            "search_auto_mana",
            "search_filtering",
            "search_ladder",
            "search_sweep",
            "search_tree_architecture",
            "search_u1868_meta",
            "search_world_sampling",
            "jace_vs_manabot_search",
            "search_exit",
            "small_exit",
            "small_exit_v2",
            "post_plateau_exit",
        ),
    ),
    InquirySpec(
        slug="belief-guided-search",
        title="Belief-guided world sampling in search",
        statement=(
            "Close the gap between uniform-world mirror search and oracle-hand search using "
            "learned behavioral beliefs without hurting latency."
        ),
        refines=("search-and-exit", "belief-modeling"),
        scope="Closed- and open-decklist mirror search using learned hand/deck predictors or action likelihoods.",
        useful_evidence="Matched-latency paired win rate vs uniform worlds and oracle-hand upper bound.",
        owner="wave:ml-research",
        experiments=(
            "search_world_sampling",
            "hand_belief",
        ),
    ),
    InquirySpec(
        slug="cross-set-generalization",
        title="Cross-set generalization, continual retention, and curricula",
        statement=(
            "Train one policy that transfers zero-shot to unseen cards and retains strength "
            "across multiple Limited sets without catastrophic forgetting."
        ),
        scope="Multi-set training (TLA, FDN, FRA, VOW, 9-set), geometric/set-by-set curricula, and kickstarting.",
        useful_evidence="Per-set held-out win rate vs native-v4, cross-set H2H, and zero-shot transfer on unseen sets.",
        owner="wave:self-play",
        experiments=(
            "fdn_vs_fdn_tla",
            "tla_fdn_epoch_bracket",
            "fra_vow_curriculum",
            "four_set_curriculum",
            "curriculum_2x2",
            "curriculum_2x2_fill",
            "tla_nested_curriculum",
            "tla_nested_curriculum_v2",
            "tla_nested_curriculum_v3",
            "tla_nested_curriculum_v4",
            "big_scene_9set_jace",
            "big_scene_9set_jace_r2",
        ),
    ),
    InquirySpec(
        slug="drafting-and-deckbuilding",
        title="Drafting and 40-card deckbuilding RL",
        statement=(
            "Learn calibrated single-call pool/synergy valuation and RL agents for 8-seat "
            "booster drafting and 40-card Limited deck construction."
        ),
        scope="Single-call deck/pool V(s) estimation, 40-card build selection, and 8-seat pod drafting.",
        useful_evidence="Held-out trophy-deck correlation and paired match win rate of built decks under a fixed playing policy.",
        owner="wave:ml-research",
        experiments=(),
    ),
    InquirySpec(
        slug="evaluation-and-benchmarking",
        title="Evaluation, arena ratings, and human-pace benchmarking",
        statement=(
            "Measure playing strength reliably under Magic's compressed Elo spread with "
            "paired deals, seat-aware Bradley-Terry ratings, replay integrity, and external "
            "bot/LLM/human benchmarks."
        ),
        scope="4-leg crossed paired deals, BLAKE3 replay digests, tactics suites, and external Forge/LLM/human arenas.",
        useful_evidence="Deal-paired CI width, seat symmetry checks, and external-engine parity controls.",
        owner="wave:self-play",
        experiments=(
            "native_heuristic_v4",
            "seat_comparison",
            "llm_claude",
            "eval_precision_profile",
            "eval_throughput",
        ),
    ),
)

FINDINGS: tuple[FindingSpec, ...] = (
    FindingSpec(
        id="exact-quota-beats-complete-games",
        statement=(
            "Closing two-seat self-play collection at an exact quota (transitions=64) beats "
            "complete-games closure by 56.7% [54.6, 58.9] H2H and +5.3 pp [+2.6, +7.9] vs native-v4 "
            "at matched 5.0 active hours, at 1.27x decisions/s and ~2 GiB lower peak VRAM."
        ),
        standing="supported",
        result="positive",
        scope="Scene W256L12_P6 with EMA on TLA trophy pools, 2 seeds, shared Colab G4.",
        limitations="v11 tla-v3 screen on L4 was inconclusive; raising quota to transitions=160 tied 64 H2H (50.8%).",
        uncertainty="95% deal-paired bootstrap CI [54.6, 58.9] H2H; both seeds positive.",
        revisit_when=("Scene runs on much longer multi-turn control decks where mid-game truncation biases late turns",),
        inquiries=("batch-and-horizon", "self-play-recipe"),
        evidence=(
            EvidenceSpec(
                experiment="tla_batch_closure_scene",
                stance="supports",
                note="56.7% H2H at equal active hours and +4.1 pp at equal decisions; default for tla-v4.",
            ),
        ),
    ),
    FindingSpec(
        id="keep-all-advantages-hurts",
        statement=(
            "Removing the top-quartile advantage filter (keeping 100% of rows) lost 41.7% +/- 3.4 "
            "head-to-head against the q=0.75 filter at matched active time, with no critic explained-variance gain."
        ),
        standing="supported",
        result="negative",
        scope="w160l8 float32 L4 self-play to u400 on TLA trophy decks.",
        limitations="Tested on v11 w160l8 without history; keeping top 50% tied (49.9% +/- 2.7).",
        uncertainty="+/- 3.4 pp at u400 matched active time.",
        revisit_when=("Actor-critic updates move to recurrent public history or calibrated off-policy value targets",),
        inquiries=("self-play-recipe", "credit-assignment"),
        evidence=(
            EvidenceSpec(
                experiment="tla_learning_utilization",
                stance="supports",
                note="41.7% +/- 3.4 vs q=0.75 control; top-50% scored 49.9% +/- 2.7.",
            ),
        ),
    ),
    FindingSpec(
        id="aligned-bf16-flash-attention",
        statement=(
            "Aligning attention head widths to multiples of 8 unlocks FlashAttention BF16 with zero "
            "rejected steps, beating unaligned float32 w160l8 (54.69% +/- 3.23 at u400 in 1.38 fewer active hours); "
            "unaligned 20-wide bf16 heads fall back to math kernels and crash backward."
        ),
        standing="supported",
        result="positive",
        scope="CUDA L4/L40S/Blackwell training and evaluation.",
        limitations="Frozen w160l8 checkpoints with 20-wide heads must stay float32 on CUDA eval.",
        uncertainty="+/- 3.23 pp at u400 matched budget.",
        inquiries=("self-play-recipe", "systems-and-throughput"),
        evidence=(
            EvidenceSpec(
                experiment="tla_aligned_bf16",
                stance="supports",
                note="Fused Adam cut optimizer time 6.35 -> 0.59 s/upd and 256-row minibatches cut learner 65.4 -> 18.3 s/upd.",
            ),
            EvidenceSpec(
                experiment="eval_precision_profile",
                stance="supports",
                note="w384l8 bf16 eval fell 44.63 -> 18.12 ms; unaligned w160l8 rose 39.13 -> 66.32 ms.",
            ),
        ),
    ),
    FindingSpec(
        id="scene-transformer-program-encoder",
        statement=(
            "Packed rotary Transformer blocks replace the packed GRU as the Scene card-program encoder: "
            "they cut VRAM from 13.48 GiB to 1.24-2.2 GiB while matching or edging GRU on TLA (51.76% at u300) "
            "and FDN (52.54% at u300)."
        ),
        standing="supported",
        result="positive",
        scope="w160l8 Scene Blackwell BF16 runs to u300 across 2 seeds per encoder (frames off).",
        limitations="Equal-time direct duel was near parity (49.61% [46.48, 52.54]), so selection rests on VRAM headroom and ceiling.",
        uncertainty="u300 direct H2H 95% CIs: TLA [48.44, 54.88], FDN [49.02, 56.05].",
        inquiries=("scene-architecture",),
        evidence=(
            EvidenceSpec(
                experiment="tla_scene_scale",
                stance="supports",
                note="52.25% [50.00, 54.49] vs packed GRU on 64 TLA deals at 2.1-2.2 vs 13.48 GiB VRAM.",
            ),
            EvidenceSpec(
                experiment="tla_scene_encoder_2x2",
                stance="supports",
                note="Frames-off Transformer led native-v4 by +3.52 pp on TLA and +2.34 pp on FDN.",
            ),
        ),
    ),
    FindingSpec(
        id="scene-card-frames-negative",
        statement=(
            "Exposing explicit card frames to Scene policies hurt equal-time strength for both GRU (46.68%) "
            "and Transformer (47.46%) encoders and interacted negatively with the Transformer program encoder."
        ),
        standing="reported",
        result="negative",
        scope="w160l8 Blackwell Scene 2x2 factorial (2 seeds per cell, u300).",
        limitations="Opt-in flag kept in code; untested at w384+ or multi-set 9-set pools.",
        uncertainty="Transformer frames-on vs GRU frames-on native-v4 delta -5.27 pp [-9.18, -1.56].",
        revisit_when=("Testing multi-set zero-shot transfer where explicit frame structure might aid unseen mechanics",),
        inquiries=("scene-architecture",),
        evidence=(
            EvidenceSpec(
                experiment="tla_scene_encoder_2x2",
                stance="supports",
                note="Below 50% in both seeds of both encoders at equal time.",
            ),
        ),
    ),
    FindingSpec(
        id="scene-credit-clocks-no-gain",
        statement=(
            "Replacing per-decision GAE (lambda=0.50, value_lambda=0.80, global q=0.75 filter) on Scene "
            "with own-turn clocks, action-type stratification, or value_lambda=0.95 produced zero strength gain; "
            "uncoupled own-turn lambda=0.50 collapsed Main 2 casting to 11.2%."
        ),
        standing="supported",
        result="negative",
        scope="Nine warm-Adam Scene w160l8-p4 forks (u400 -> u800) scored on 128 crossed TLA deals (512 games/endpoint).",
        limitations="Single parent anchor at w160l8-p4; from-scratch runs and recurrent-history policies untested.",
        uncertainty="Best challengers tied control-a at 50.00% [46.88, 53.12]; uncoupled own-turn fell to 45.12% [41.63, 48.60].",
        revisit_when=("Policies gain recurrent public history so cross-turn credit can attach to remembered lines",),
        inquiries=("credit-assignment",),
        evidence=(
            EvidenceSpec(
                experiment="credit_assignment_forks",
                stance="supports",
                note="Standing defaults led vs native-v4 (66.02% mean); value_lambda=0.95 doubled value loss.",
            ),
            EvidenceSpec(
                experiment="tla_turn_lambda",
                stance="qualifies",
                note="Own-turn clock raised Pass priority retention (16.8% -> 27.5%) in diagnostics, but did not convert to win rate.",
            ),
        ),
    ),
    FindingSpec(
        id="state-reinjection-hurts-critic",
        statement=(
            "Mixing 20% uniform filtered mid- or late-game state restarts with independent library shuffles "
            "lost to fresh controls (42.9-47.0% H2H) and worsened contested-board critic GapMSE by +120% to +144%."
        ),
        standing="supported",
        result="negative",
        scope="Warm-Adam +200u forks from u400 w384 TLA+FDN parent on 8-slot Colab G4 (10,746 valid games).",
        limitations="20% restart episodes became 40.8-48.4% of critic rows under snapshot_critic_scope=all; belief-consistent restarts untested.",
        uncertainty="Late restarts 45.4% [43.1, 47.6] vs control-a; midgame 42.9% [40.9, 44.9].",
        revisit_when=("Restarts use belief-consistent world sampling and keep critic row share proportional",),
        inquiries=("credit-assignment",),
        evidence=(
            EvidenceSpec(
                experiment="state_reinjection",
                stance="supports",
                note="Ran 12-17% slower and degraded Value Lens GapMSE on contested 15-85% boards (+2.52 SE).",
            ),
        ),
    ),
    FindingSpec(
        id="closed-hand-belief-behavioral-gap",
        statement=(
            "Sequential OpponentHandPredictor beats physical deals by 0.2367 nats/card on closed TLA games, "
            "but beats a shuffled same-turn observation control by only 0.0138 nats/card with zero signal on turns 1-6."
        ),
        standing="supported",
        result="mixed",
        scope="Closed-decklist TLA heuristic games evaluated over PossibleWorldSpace.",
        limitations="Driven mostly by card-survivorship prior; additive HandHead, unweighted board pooling, and zero public history cap behavioral reading.",
        revisit_when=("Cross-attention hand head and recurrent public-history supervision are trained",),
        inquiries=("belief-modeling", "belief-guided-search"),
        evidence=(
            EvidenceSpec(
                experiment="hand_belief",
                stance="supports",
                note="0.2367 nats/card vs physical; 0.0138 vs shuffled same-turn control.",
            ),
            EvidenceSpec(
                experiment="deck_belief",
                stance="qualifies",
                note="Co-trained deck belief beat full-corpus EM by 0.0754 NLL across all 21 reveal cells.",
            ),
        ),
    ),
    FindingSpec(
        id="cross-set-color-bridge-zero-shot",
        statement=(
            "Redistributing eligible card-logit mass via printed mana pips (color-bridge) closed 35.5%-48.8% "
            "of the zero-shot pooled deck-belief IWAE gap across all four held-out Limited sets without target training decks."
        ),
        standing="supported",
        result="positive",
        scope="Offline 4-fold leave-one-set-out evaluation across 4,171 pools (TLA, FDN, VOW, FRA).",
        limitations="Offline likelihood only; not yet wired into live self-play or belief-guided search.",
        inquiries=("belief-modeling", "cross-set-generalization"),
        evidence=(
            EvidenceSpec(
                experiment="cross_set_deck_belief",
                stance="supports",
                note="Best zero-shot IWAE in all 4 folds; B2-slot factoring beat B1-slot by 0.188-0.353 nats/draw.",
            ),
        ),
    ),
    FindingSpec(
        id="loose-beta-flat-mirror-search",
        statement=(
            "Loosening flat magnetic-mirror regularization from beta=1.0 to beta=0.02 (with end-of-turn horizon "
            "and automatic mana rollouts) beats beta=1.0 across all tested widths/budgets (57.8%-70.3% H2H) and "
            "delivers +11.7 to +12.5 pp over raw policy against native-v4; flat mirror also beat tree and Jace S2 at matched latency."
        ),
        standing="supported",
        result="positive",
        scope="Open-deck TLA and FDN on L40S/Blackwell eager CUDA BF16 (w64 and w384).",
        limitations="Still 0.19-0.32 s/decision mean latency (0.63-0.82 s p95); closed-decklist belief gap to oracle hands remains open.",
        uncertainty="w384 flat32-b0.02 vs b1.0: 57.8% [52.3, 63.3]; auto-mana search lift vs raw: +11.7 pp [+5.9, +18.0].",
        inquiries=("search-and-exit", "belief-guided-search"),
        evidence=(
            EvidenceSpec(
                experiment="search_beta_and_heuristic",
                stance="supports",
                note="flat32-b0.02 beat tree4c1536-b0.02 28-20 (58.3%) at lower latency; flat224 reached 73.7% vs native-v4.",
            ),
            EvidenceSpec(
                experiment="search_u1868_meta",
                stance="supports",
                note="End-of-turn 32-world search scored 60.9% vs sampled u1868 and 73.8% vs native-v4 at 0.186 s mean.",
            ),
            EvidenceSpec(
                experiment="search_auto_mana",
                stance="supports",
                note="Auto-mana rollouts tied manual (50.4%) with 9% fewer forward rows and lower p95 (628 vs 696 ms).",
            ),
            EvidenceSpec(
                experiment="jace_vs_manabot_search",
                stance="supports",
                note="Flat mirror beat matched-latency Jace S2 selective search on both w64 and w384.",
            ),
        ),
    ),
    FindingSpec(
        id="small-exit-trails-pure-rl-at-2h",
        statement=(
            "Repaired hybrid and pure ExIt (with 1:1 unsearched self-KL anchors restoring 99.8% land-drop integrity) "
            "still trailed pure RL head-to-head at 2 active hours on compact Scene (44.14% hybrid, 24.22% pure) "
            "because ExIt generated only 2.7k-5.5k games vs ~90k for pure RL."
        ),
        standing="inconclusive",
        result="negative",
        scope="Closed-deck TLA w160l8-p4 Scene, 2 seeds on shared Colab G4, cancelled at 2.1h before 6h endpoint.",
        limitations="Throughput gap dominated early training; post-plateau ExIt from a strong checkpoint (w256l12-p6@u1500-ema) is untested.",
        uncertainty="2h H2H vs pure RL: hybrid 44.14% [40.82, 47.46], pure 24.22% [21.09, 27.54].",
        revisit_when=("Post-plateau ExIt runs from w256l12-p6@u1500-ema or GPU-batched search closes the 15x sample-rate gap",),
        inquiries=("search-and-exit",),
        evidence=(
            EvidenceSpec(
                experiment="small_exit_v2",
                stance="supports",
                note="Distillation anchors fixed land-drop collapse (95.5% -> 99.8%), but sample throughput still trailed pure RL.",
            ),
            EvidenceSpec(
                experiment="search_exit",
                stance="qualifies",
                note="End-of-turn teachers raised retained labels/s from 4.49 to 5.43-6.29.",
            ),
        ),
    ),
    FindingSpec(
        id="fdn-only-catastrophic-forgetting",
        statement=(
            "Training a TLA champion on FDN alone hits 65.2% on FDN but catastrophically forgets TLA "
            "(26.9% vs native-v4); joint FDN+TLA keeps both above 62%, and uniform expanding 4-set curricula "
            "gain +4.19 pp [2.92, 5.50] vs joint against native-v4 across FDN/VOW/FRA/TLA."
        ),
        standing="supported",
        result="mixed",
        scope="w384l8 multi-set runs (FDN+TLA u800, 4-set u600) and exploratory 9-set Big Scene w384l12-p6.",
        limitations="9-set geometric vs set-by-set vs flat curricula remain inconclusive before u2500 WSD consolidation.",
        uncertainty="4-set uniform expanding H2H vs joint: 51.76% [49.61, 53.91]; vs native-v4: +4.19 pp [2.92, 5.50].",
        revisit_when=("9-set Big Scene completes u2500 WSD consolidation and direct real-deck H2H",),
        inquiries=("cross-set-generalization",),
        evidence=(
            EvidenceSpec(
                experiment="fdn_vs_fdn_tla",
                stance="supports",
                note="Joint scored 80.3% H2H over FDN-only on TLA while keeping 64.4% FDN / 62.3% TLA vs native-v4.",
            ),
            EvidenceSpec(
                experiment="four_set_curriculum",
                stance="supports",
                note="Uniform FDN->VOW->FRA->TLA + 200u consolidation led joint across all 4 sets.",
            ),
            EvidenceSpec(
                experiment="big_scene_9set_jace",
                stance="qualifies",
                note="At u750 pre-consolidation on 9-set Big Scene, flat and curricula tied on real decks.",
            ),
        ),
    ),
    FindingSpec(
        id="gpu-packing-l40s-pro6000",
        statement=(
            "Packing 6 slots on RunPod L40S (49.5k games/$, 53.9k g/h) or 6-8 slots on RunPod RTX PRO 6000 "
            "Blackwell (44.2k g/$, 118.8k g/h) delivers 2.2-4.9x faster wall clock and ~1.4x better games/$ than RunPod L4."
        ),
        standing="supported",
        result="positive",
        scope="Packed self-play training runs across RunPod Secure Cloud and Modal.",
        limitations="Modal burst containers start in seconds but cost 1.7-2.2x more per game due to CPU/RAM billing.",
        inquiries=("systems-and-throughput",),
        evidence=(
            EvidenceSpec(
                experiment="gpu_packing_bench",
                stance="supports",
                note="RTX PRO 6000 8-slot reached 118.8k g/h (+54% games/$ over A100-80GB).",
            ),
        ),
    ),
)

PAPERS: tuple[PaperSpec, ...] = (
    PaperSpec(
        id="ataraxos-2026",
        identity_kind="url",
        identity_value="https://www.nature.com/articles/ataraxos-2026",
        title="Ataraxos: Regularized Self-Play and Local-Update Search in Imperfect-Information Games",
        authors=("Ataraxos Authors",),
        year=2026,
        venue="Nature",
        url="https://www.nature.com/articles/ataraxos-2026",
        placements=(
            PaperPlacementSpec(
                inquiry="self-play-recipe",
                reports=(
                    "Clipped surrogate, dual reverse-KL damping (collection KL + decaying magnet KL), "
                    "inclusive top-quartile advantage filter (q=0.75, floor 0.01), categorical WDL value head, "
                    "1-epoch updates, power-law LR, and 0.999 EMA weights."
                ),
                transfer_limit=(
                    "Magic has variable legal action spaces scored on focus objects, no learned opening setup, "
                    "and hundreds of unseen card programs per set; we also add QK-RMSNorm and logit z-loss."
                ),
            ),
            PaperPlacementSpec(
                inquiry="damping-and-schedules",
                reports="Dual reverse-KL regularization (collection KL 0.1 + decaying magnet KL tau_i = 0.05/i^0.3) prevents policy oscillation.",
                transfer_limit="Magic's skewed legal action counts require an action-type hierarchical magnet rather than flat uniform.",
            ),
            PaperPlacementSpec(
                inquiry="search-and-exit",
                reports="Section 3.7 eq. 7-8 local-update test-time search over sampled worlds.",
                transfer_limit="In Magic, hidden 40-card decklists and multi-decision priority turns require loosening beta from 1.0 to 0.02 and truncating at end-of-turn.",
            ),
        ),
    ),
    PaperSpec(
        id="mmd-2022",
        identity_kind="arxiv",
        identity_value="2206.05825",
        title="A Unified Approach to Reinforcement Learning, Quantal Response Equilibria, and Two-Player Zero-Sum Games",
        authors=("Samuel Sokota", "Ryan D'Orazio", "J. Zico Kolter", "Noam Brown", "Marc Lanctot"),
        year=2022,
        venue="ICLR 2023",
        placements=(
            PaperPlacementSpec(
                inquiry="damping-and-schedules",
                reports="Magnetic Mirror Descent (MMD) adds a reverse-KL pull toward a magnet policy, giving last-iterate convergence guarantees in zero-sum games.",
                transfer_limit="Convergence proofs assume tabular/linear function approximation and fixed action spaces, not deep transformers over variable MTG offer sets.",
            ),
            PaperPlacementSpec(
                inquiry="search-and-exit",
                reports="Mirror-descent local updates outperform standard PUCT under imperfect information by regularizing toward a prior/magnet.",
                transfer_limit="Determinized world sampling still suffers from strategy fusion when opponent hand beliefs are uniform instead of behavioral.",
            ),
        ),
    ),
    PaperSpec(
        id="ppo-2017",
        identity_kind="arxiv",
        identity_value="1707.06347",
        title="Proximal Policy Optimization Algorithms",
        authors=("John Schulman", "Filip Wolski", "Prafulla Dhariwal", "Alec Radford", "Oleg Klimov"),
        year=2017,
        venue="arXiv",
        placements=(
            PaperPlacementSpec(
                inquiry="self-play-recipe",
                reports="Clipped probability ratio surrogate (epsilon=0.2) stabilizes on-policy minibatch updates.",
                transfer_limit="We omit per-batch advantage normalization so the 0.01 advantage filter floor remains in terminal outcome units.",
            ),
        ),
    ),
    PaperSpec(
        id="gae-2015",
        identity_kind="arxiv",
        identity_value="1506.02438",
        title="High-Dimensional Continuous Control Using Generalized Advantage Estimation",
        authors=("John Schulman", "Philipp Moritz", "Sergey Levine", "Michael Jordan", "Pieter Abbeel"),
        year=2015,
        venue="ICLR 2016",
        placements=(
            PaperPlacementSpec(
                inquiry="credit-assignment",
                reports="Exponentially weighted TD residuals trade critic bias against Monte Carlo variance via lambda.",
                transfer_limit="MTG turns pack 5-10 mechanical decisions (mana taps, triggers, priority passes) into one tactical turn, causing per-decision lambda=0.50 to decay credit by 1/256 within a single turn.",
            ),
        ),
    ),
    PaperSpec(
        id="palm-zloss-2022",
        identity_kind="arxiv",
        identity_value="2204.02311",
        title="PaLM: Scaling Language Modeling with Pathways",
        authors=("Aakanksha Chowdhery", "Sharan Narang", "Jacob Devlin", "et al."),
        year=2022,
        venue="JMLR 2023",
        placements=(
            PaperPlacementSpec(
                inquiry="damping-and-schedules",
                reports="Auxiliary z-loss (1e-4 * log^2 Z) prevents softmax log-partition drift during BF16 training.",
                transfer_limit="Applied over variable-length masked legal-action logits rather than a fixed vocabulary; cut w384l8 squared log-partition drift from 38.3 to 5.8.",
            ),
        ),
    ),
    PaperSpec(
        id="qk-rmsnorm-2023",
        identity_kind="arxiv",
        identity_value="2302.05442",
        title="Scaling Vision Transformers to 22 Billion Parameters",
        authors=("Mostafa Dehghani", "Josip Djolonga", "Basil Mustafa", "et al."),
        year=2023,
        venue="ICML 2023",
        placements=(
            PaperPlacementSpec(
                inquiry="scene-architecture",
                reports="Normalizing attention queries and keys prevents attention-logit blowup at scale under BF16.",
                transfer_limit="Used parameter-free QK-RMSNorm on variable-length packed board graphs rather than fixed image patches.",
            ),
            PaperPlacementSpec(
                inquiry="damping-and-schedules",
                reports="Stabilizes deep BF16 self-attention training without extra tuned hyperparameters.",
                transfer_limit="Combined with logit z-loss for RL non-stationarity rather than supervised vision pretraining.",
            ),
        ),
    ),
    PaperSpec(
        id="film-2018",
        identity_kind="arxiv",
        identity_value="1709.07871",
        title="FiLM: Visual Reasoning with a General Conditioning Layer",
        authors=("Ethan Perez", "Florian Strub", "Harm de Vries", "Vincent Dumoulin", "Aaron Courville"),
        year=2018,
        venue="AAAI 2018",
        placements=(
            PaperPlacementSpec(
                inquiry="scene-architecture",
                reports="Feature-wise affine modulation (scale + shift) conditions a readout multiplicatively on context.",
                transfer_limit="Applied to up to two focused board objects per legal MTG offer rather than visual feature maps.",
            ),
        ),
    ),
    PaperSpec(
        id="kickstarting-2018",
        identity_kind="arxiv",
        identity_value="1803.03835",
        title="Kickstarting Deep Reinforcement Learning",
        authors=("Simon Schmitt", "Jonathan J. Hudson", "Augustin Zidek", "et al."),
        year=2018,
        venue="arXiv",
        placements=(
            PaperPlacementSpec(
                inquiry="cross-set-generalization",
                reports="Decaying forward-KL distillation from a frozen teacher accelerates training a new or wider student.",
                transfer_limit="Helps warm-start wider models or new sets, but does not prevent catastrophic forgetting on the teacher's set without joint replay.",
            ),
            PaperPlacementSpec(
                inquiry="self-play-recipe",
                reports="Provides early signal while fading out so the student can surpass the teacher.",
                transfer_limit="Adds ~11% learner compute during fade even after restricting teacher forwards to selected actor rows.",
            ),
        ),
    ),
    PaperSpec(
        id="katago-2019",
        identity_kind="arxiv",
        identity_value="1902.10565",
        title="Accelerating Self-Play Learning in Go",
        authors=("David J. Wu",),
        year=2019,
        venue="arXiv",
        placements=(
            PaperPlacementSpec(
                inquiry="search-and-exit",
                reports="Playout-cap randomization and auxiliary policy/value targets accelerate search-based self-play (ExIt).",
                transfer_limit="Go is perfect-information with fast GPU-batched MCTS; MTG's hidden information and 15x slower search generation currently make pure RL faster per hour from scratch.",
            ),
            PaperPlacementSpec(
                inquiry="batch-and-horizon",
                reports="Separating fast policy moves from full-search training rows balances throughput with target quality.",
                transfer_limit="Requires calibrated leaf V(s) and unsearched self-KL anchors to avoid land-drop and critic drift in MTG.",
            ),
        ),
    ),
)

# Attach existing unlinked queue entries to their matching inquiry when present on server.
QUEUE_INQUIRY_BACKFILL: dict[str, str] = {
    "q_aa11a4f2ad": "batch-and-horizon",
    "q_76399b7c1b": "search-and-exit",
    "q_bcac39d7e2": "search-and-exit",
    "q_35560f855c": "cross-set-generalization",
}


def _load_body(spec: InquirySpec) -> str | None:
    if spec.body_file is None:
        return None
    path = ROOT / spec.body_file
    return path.read_text(encoding="utf-8") if path.is_file() else None


def sync(*, dry_run: bool = False, only: set[str] | None = None) -> None:
    if dry_run:
        total_links = sum(len(spec.experiments) for spec in INQUIRIES)
        total_docs = sum(1 for spec in INQUIRIES if _load_body(spec) is not None)
        total_placements = sum(len(p.placements) for p in PAPERS)
        print(
            f"Manabot ontology: {len(INQUIRIES)} inquiries, {total_docs} living docs, "
            f"{total_links} experiment links, {len(FINDINGS)} findings, "
            f"{len(PAPERS)} papers ({total_placements} placements)"
        )
        for spec in INQUIRIES:
            indent = "  " if spec.refines else ""
            doc_note = f", doc={spec.body_file}" if _load_body(spec) is not None else ""
            ref_note = f", refines={','.join(spec.refines)}" if spec.refines else ""
            print(f"{indent}- {spec.slug} ({len(spec.experiments)} exps{ref_note}{doc_note}): {spec.title}")
        return

    from urllib.parse import quote

    from etude.launch.client import server
    from etude.push import control_request

    sections = only or {"inquiries", "links", "findings", "papers", "queue"}
    client = server()
    signer = client.signer

    # 1. Inquiries (roots first so every refines target exists before children are upserted).
    if "inquiries" in sections:
        for spec in INQUIRIES:
            body = _load_body(spec)
            payload: dict[str, object] = {
                "title": spec.title,
                "statement": spec.statement,
                "refines": list(spec.refines),
                "scope": spec.scope,
                "useful_evidence": spec.useful_evidence,
                "status": spec.status,
                "owner": spec.owner,
            }
            if body is not None:
                payload["body"] = body
                payload["body_authorship"] = "agent"
            view = control_request(
                signer,
                "PUT",
                f"/api/inquiries/{quote(spec.slug, safe='')}",
                body=payload,
            )
            body_len = len(str(view.get("body") or ""))
            doc_tag = f"  doc={body_len}c" if body_len else ""
            ref_tag = f"  refines={','.join(spec.refines)}" if spec.refines else ""
            print(f"inquiry  {spec.slug:28s}  {spec.title}{ref_tag}{doc_tag}", flush=True)

    # 2. Experiment links (diff against existing links to avoid redundant round trips).
    if "links" in sections:
        existing_links: set[tuple[str, str]] = set()
        catalog = control_request(signer, "GET", "/api/reports")
        for row in catalog.get("reports", ()):
            if not isinstance(row, dict):
                continue
            exp_name = row.get("experiment")
            inqs = row.get("inquiries")
            if isinstance(exp_name, str) and isinstance(inqs, list):
                for inq_slug in inqs:
                    if isinstance(inq_slug, str):
                        existing_links.add((inq_slug, exp_name))
        for spec in INQUIRIES:
            missing = [exp for exp in spec.experiments if (spec.slug, exp) not in existing_links]
            for exp in missing:
                control_request(
                    signer,
                    "PUT",
                    f"/api/inquiries/{quote(spec.slug, safe='')}/experiments/{quote(exp, safe='')}",
                )
            print(
                f"linked   {spec.slug:28s}  +{len(missing)} new ({len(spec.experiments)} total)",
                flush=True,
            )

    # 3. Scoped findings (explicitly agent-written & unreviewed until a human reviews them).
    if "findings" in sections:
        for finding in FINDINGS:
            control_request(
                signer,
                "PUT",
                f"/api/findings/{quote(finding.id, safe='')}",
                body={
                    "statement": finding.statement,
                    "standing": finding.standing,
                    "result": finding.result,
                    "scope": finding.scope,
                    "limitations": finding.limitations,
                    "uncertainty": finding.uncertainty,
                    "revisit_when": list(finding.revisit_when),
                    "authorship": "agent",
                    "inquiries": list(finding.inquiries),
                    "evidence": [
                        {
                            "experiment": ev.experiment,
                            "stance": ev.stance,
                            "note": ev.note,
                        }
                        for ev in finding.evidence
                    ],
                },
            )
            print(f"finding  {finding.id:34s}  [{finding.standing}/{finding.result}]", flush=True)

    # 4. External literature + per-inquiry placements.
    if "papers" in sections:
        for paper in PAPERS:
            control_request(
                signer,
                "PUT",
                f"/api/papers/{quote(paper.id, safe='')}",
                body={
                    "identity_kind": paper.identity_kind,
                    "identity_value": paper.identity_value,
                    "title": paper.title,
                    "authors": list(paper.authors),
                    "year": paper.year,
                    "venue": paper.venue,
                    "url": paper.url,
                },
            )
            for placement in paper.placements:
                control_request(
                    signer,
                    "PUT",
                    f"/api/papers/{quote(paper.id, safe='')}/inquiries/{quote(placement.inquiry, safe='')}",
                    body={
                        "reports": placement.reports,
                        "transfer_limit": placement.transfer_limit,
                    },
                )
            print(f"paper    {paper.id:24s}  {len(paper.placements)} placements", flush=True)

    # 5. Backfill unlinked queue entries.
    if "queue" in sections:
        board = client.queue_board()
        for entry in board.entries:
            target = QUEUE_INQUIRY_BACKFILL.get(entry.id)
            if target is not None and entry.inquiry is None:
                control_request(
                    signer,
                    "PUT",
                    f"/api/queue/{quote(entry.id, safe='')}",
                    body={"inquiry": target},
                )
                print(f"queue    {entry.id} -> {target}", flush=True)


def main() -> None:
    parser = argparse.ArgumentParser(description="Sync Manabot research ontology to Etude Server.")
    parser.add_argument("--dry-run", action="store_true", help="Print the ontology without network calls.")
    parser.add_argument(
        "--only",
        default="",
        help="Comma-separated subset of sections: inquiries,links,findings,papers,queue.",
    )
    args = parser.parse_args()
    only = {s.strip() for s in args.only.split(",") if s.strip()} or None
    sync(dry_run=args.dry_run, only=only)


if __name__ == "__main__":
    main()
