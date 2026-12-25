"""Stage 0 ($0 M4 Max MLX) diagnostic gates for Direction 1 + Card-JEPA.

Four sequential local M4 Max diagnostic gates (`ETUDE_EVAL_WORKERS=1`,
`MANABOT_EVAL_DEVICE=mlx`, `$0` cloud GPU spend):

1. **Unseen-Set & Purged-Standard Zero-Shot Audit (`eval_jobs` + `standard-audit`):**
   - Score `geo-fast-u2500` (`big_scene_9set_jace_r2/jace-geometric-fast@40902`,
     `00002500-ema`) and `flat-9set-u2500` (`big_scene_9set_jace_r2/flat-9set@40902`,
     `00002500-ema`) zero-shot vs `native-v4` and direct paired H2H on four
     never-trained playable Limited populations (`DFT`, `EOE`, `TDM`, `ECL`,
     32 disjoint deals/set; skipping `MSH` due to defect `4aa838`) AND on the
     purged playable Standard sample (32 cross-component deals over the 23
     unique `<=4`-swap components).
   - Run `standard-audit` first to emit the exact Standard near-duplicate
     leakage table (53/88 entries sit within `<=4` swaps across events) and
     count `DecisionSettings(max_actions=64, action_overflow="error")` capacity
     overflows against `max_actions=512`.
2. **One-Card-Swap Deck Oracle & `V_deck` Signal Gate (`swap-oracle`):**
   - On held-out `TLA` (48), `FDN` (48), and unseen `DFT` (32) pools, build
     128 `managym.format.Limited.build`-verified one-card swaps (96 color+MV-
     matched nonbasic swaps + 16 off-color negative controls + 16 basic-land
     controls), play paired games under frozen `geo-fast-u2500` (`16` shared
     opponents × `2` seats = `32` games per variant), verify split-half rank
     correlation clears 0, and benchmark turn-0 `V(s_0)`, `deck_stats +
     colored_sources` logistic, and frozen RL `encode_card_rules` probes.
3. **4-Way Search-Lift Decomposition (`prepare-beliefs` + `search-decomp`):**
   - On 128 held-out TLA deals (`208..335`, 4 crossed legs/deal), compare raw
     champion vs `flat32` (`beta=0.02`, `alpha=0.02`, `prior_floor=0.01`,
     `depth=12`, `gate="no_mana_payment"`, `rollout_mana_payment="auto"`) across
     4 world models: (a) closed-deck with `OpponentDeckHypothesizer` worlds,
     (b) open-deck uniform hands, (c) open-deck with `OpponentHandPredictor`,
     (d) oracle opponent hand (true hand, shuffled unseen libraries), plus a
     paired raw-open vs raw-closed decklist-disclosure control.
4. **Non-`native-v4` External Anchors (`anchors`):**
   - Score `geo-fast-u2500`, `flat-9set-u2500`, `tla-u1500-ema`, and both
     `post_plateau_exit` pure-RL seeds (`s91001`, `s91002`) alongside `random`
     and `heuristic` on the 91-position TLA tactics suite (`subset="tla"`), and
     refresh local Forge 2.0.16 (`50` mirrored pairs/arm) when JDK 17 + Forge
     are available locally.

    uv run etude check experiments/stage0_m4_gates.py
    uv run --no-sync python -m experiments.stage0_m4_gates smoke
    ETUDE_EVAL_WORKERS=1 MANABOT_EVAL_DEVICE=mlx doppler run -p loopflow -c prd -- \\
        uv run --no-sync etude eval experiments/stage0_m4_gates.py \\
        --source r2://manabot/jobs
"""

from __future__ import annotations

import argparse
from collections import Counter, defaultdict
from collections.abc import Callable, Mapping, Sequence
from contextlib import closing
from dataclasses import dataclass, replace
from decimal import Decimal
from functools import cache
from hashlib import sha256
from itertools import islice
import json
import os
from pathlib import Path
import re
from statistics import StatisticsError, correlation
from tempfile import TemporaryDirectory
from time import perf_counter
from typing import Any, Literal

from etude.checkpoints import CheckpointRef
from etude.eval.records import (
    Benchmark,
    CheckpointPlayer,
    Code,
    Environment,
    Match,
    Seating,
    assemble,
)
from etude.eval.result import Emit
from etude.jobs import EvalJob, ExperimentState, TrainingJob
from etude.records import ArtifactRef
from etude.report import Report, markdown_file
from etude.spec import Input, Variable
from etude.storage import storage_from_uri
import numpy as np
from pydantic import Field

from manabot.belief.deck_belief import (
    DeckEvidence,
    UniformDeckBelief,
    deck_evidence,
    format_cards,
)
from manabot.belief.deck_data import corpus_decks, reveal, reveal_at
from manabot.belief.deck_eval import score_deck_arm
from manabot.belief.deck_gameplay import PublicEventLog
from manabot.belief.deck_hypothesis import DeckBeliefTraining, LearnedDeckBelief
from manabot.belief.deck_stats import deck_stats, summarize as summarize_stats
from manabot.belief.hand_prediction import (
    HandBeliefTraining,
    LearnedHandBelief,
    hand_conditions,
)
from manabot.belief.state import ViewerHistory
from manabot.data import ROOT, load_manifest
from manabot.env.decision_settings import DecisionSettings
from manabot.env.match import Match as EngineMatch
from manabot.eval.batch_play import play_deals
from manabot.eval.card_metrics import CARD_ROLLUPS
from manabot.eval.pairing import Leg, PairingSpec, pairing_legs
from manabot.eval.policy_games import DecisionWave, PolicyGame, play_policy_games
from manabot.eval.results import bootstrap_mean_interval
from manabot.eval.search_benchmark import (
    CHOICE_SECONDS,
    DecisionContext,
    SearchArm,
    check_deadline,
    flat_mirror_choice,
    predict_root,
    raw_choice,
)
from manabot.eval.tla_trophy_deals import (
    Deal as TrophyDeal,
    filtered_pool_pairing,
    held_out_deal,
    held_out_pairing,
    scoring_sources,
    trophy_heuristic,
)
from manabot.experiment.setup import machine_setup
from manabot.infra.files import atomic_json
from manabot.infra.identity import StrictModel, file_sha256
from manabot.infra.provenance import source_bundle_sha256
from manabot.policy.inference import Evaluator
from manabot.policy.rows import PolicySpace
from manabot.pools import Pool, PoolCorpus
from manabot.recipes import limited_pools
from manabot.recipes.limited_pools import (
    Population,
    corpus_input,
    corpus_path,
    deck as pool_deck,
    limited_format,
    playable_population_pools,
)
from manabot.sim.heuristic import HEURISTIC_VERSION
from manabot.sim.matchup import DeckMatchup
from manabot.sim.registration import EvalPrecision
from manabot.sim.search.decision_bucket import classify_decision
from manabot.sim.search.deck_worlds import hypothesized_worlds
from manabot.sim.search.flat_mirror import ROOT_FLOOR
from manabot.sim.search.sampling_receipt import validate_hand_counts
import managym
from managym.decision import Command, DecisionFrame, Observation
from managym.recording import ScalarCapture, read_record
from managym.replay import walk
from managym.search import (
    PhysicalSearchWorld,
    physical_search_worlds,
    restrict_prior,
)

# ---------------------------------------------------------------------------
# Pinned checkpoints & frozen artifact references
# ---------------------------------------------------------------------------

R2_JOBS_ROOT = "r2://manabot/jobs"
DEFAULT_RUN_DIR = ROOT / ".runs/stage0_m4_gates"
DEFAULT_CKPT_CACHE = DEFAULT_RUN_DIR / "checkpoints"
DEFAULT_BELIEF_DIR = DEFAULT_RUN_DIR / "beliefs"
STANDARD_CORPUS_RELPATH = "experiments/data/stage0_m4_gates/standard_sample_v1.json"

GEO_FAST_U2500 = CheckpointRef(
    experiment="big_scene_9set_jace_r2",
    job="jace-geometric-fast",
    seed=40902,
    role="policy",
    name="out/policies/00002500-ema.safetensors",
    at={"updates": 2500.0},
    artifact=ArtifactRef(
        uri=(
            "r2://manabot/jobs/big_scene_9set_jace_r2/"
            "jace-geometric-fast@40902/out/policies/00002500-ema.safetensors"
        ),
        sha256="d108602d94f5f6b9b2a5a1763571e0a9b9e3a51d80c555762d178e8cdcfda9ca",
        size_bytes=168_156_896,
    ),
)

FLAT_9SET_U2500 = CheckpointRef(
    experiment="big_scene_9set_jace_r2",
    job="flat-9set",
    seed=40902,
    role="policy",
    name="out/policies/00002500-ema.safetensors",
    at={"updates": 2500.0},
    artifact=ArtifactRef(
        uri=(
            "r2://manabot/jobs/big_scene_9set_jace_r2/"
            "flat-9set@40902/out/policies/00002500-ema.safetensors"
        ),
        sha256="6071541fbbc4c4be0a4328e45d2165501ea3b38795da48a303ee37a005eb65e8",
        size_bytes=168_156_888,
    ),
)

TLA_PURE_RL_S91001 = CheckpointRef(
    experiment="post_plateau_exit",
    job="s91001-u1500-pure-rl",
    seed=91001,
    role="policy",
    name="out/policies/00003546-ema.safetensors",
    at={"updates": 3546.0},
    artifact=ArtifactRef(
        uri=(
            "r2://manabot/jobs/post_plateau_exit/"
            "s91001-u1500-pure-rl@91001/out/policies/00003546-ema.safetensors"
        ),
        sha256="c41220b4e224c862cab46fe3e10579dfa29fffbb0156b386af4fc36556cca0f8",
        size_bytes=78_594_416,
    ),
)

TLA_PURE_RL_S91002 = CheckpointRef(
    experiment="post_plateau_exit",
    job="s91002-u1500-pure-rl",
    seed=91002,
    role="policy",
    name="out/policies/00003556-ema.safetensors",
    at={"updates": 3556.0},
    artifact=ArtifactRef(
        uri=(
            "r2://manabot/jobs/post_plateau_exit/"
            "s91002-u1500-pure-rl@91002/out/policies/00003556-ema.safetensors"
        ),
        sha256="64adcc142c40acb48761df16b735be4737696fc2676eac5e497f4aaa2553fe67",
        size_bytes=78_594_416,
    ),
)

TLA_U1500_EMA = CheckpointRef(
    experiment="tla_scene_big_screen",
    job="swiglu-w256l12-p6",
    seed=40903,
    role="policy",
    name="out/policies/00001500-ema.safetensors",
    at={"updates": 1500.0},
    artifact=ArtifactRef(
        uri=(
            "r2://manabot/jobs/tla_scene_big_screen/"
            "swiglu-w256l12-p6@40903/out/policies/00001500-ema.safetensors"
        ),
        sha256="2bd2fafef222673338866102e8dec5069a5a0ac73143a4226706f8399f75d5c8",
        size_bytes=76_535_328,
    ),
)

CHECKPOINTS: dict[str, CheckpointRef] = {
    "geo-fast-u2500": GEO_FAST_U2500,
    "flat-9set-u2500": FLAT_9SET_U2500,
    "tla-pure-rl-s91001": TLA_PURE_RL_S91001,
    "tla-pure-rl-s91002": TLA_PURE_RL_S91002,
    "tla-u1500-ema": TLA_U1500_EMA,
}

# Gate 1: Never-trained playable Limited populations (MSH excluded: defect 4aa838).
UNSEEN_POPULATIONS: tuple[Population, ...] = ("DFT", "EOE", "TDM", "ECL")
UNSEEN_DEALS = range(32)
UNSEEN_DEAL_SEEDS: dict[Population, int] = {
    "DFT": 81100,
    "EOE": 82200,
    "TDM": 83300,
    "ECL": 84400,
}

# Gate 1B: Purged Standard sample deals and event-split boundaries.
STANDARD_DEALS_COUNT = 32
STANDARD_AUDIT_DEALS_COUNT = 16
STANDARD_DEAL_SEED_BASE = 85500
STANDARD_NEAR_DUP_SWAPS = 4
STANDARD_EARLY_EVENTS: frozenset[str] = frozenset({"93781", "93995", "94246"})
STANDARD_LATE_EVENTS: frozenset[str] = frozenset({"95253", "95255", "95486"})

# Gate 2: One-card-swap deck oracle (128 swaps = 48 TLA + 48 FDN + 32 DFT).
SWAP_QUOTAS: dict[Population, tuple[int, int, int]] = {
    # (matched_nonbasic, off_color_control, basic_land_control)
    "TLA": (36, 6, 6),
    "FDN": (36, 6, 6),
    "DFT": (24, 4, 4),
}
SWAP_OPPONENTS = 16  # 16 shared opponents x 2 seats = 32 games/variant (8+8 split-half)
SWAP_BASE_SEED = 86000

# Gate 3: 4-way flat32 search-lift decomposition on 128 held-out TLA deals.
SEARCH_DECOMP_DEALS = range(208, 336)  # 128 disjoint deals outside 0..159
SEARCH_DECOMP_ARM = SearchArm(
    algorithm="flat_mirror",
    params={
        "worlds": 32,
        "depth": 12,
        "beta": 0.02,
        "gate": "no_mana_payment",
        "rollout_mana_payment": "auto",
    },
)
SEARCH_WORLD_MODELS = (
    "closed-hypothesizer",
    "open-uniform",
    "open-hand-predictor",
    "oracle-hand",
)
type WorldModel = Literal[
    "closed-hypothesizer",
    "open-uniform",
    "open-hand-predictor",
    "oracle-hand",
]

# Gate 4: External anchors.
TACTICS_POLICIES: tuple[str, ...] = (
    "geo-fast-u2500",
    "flat-9set-u2500",
    "tla-u1500-ema",
    "tla-pure-rl-s91001",
    "tla-pure-rl-s91002",
)
FORGE_SEED = 60401
FORGE_PAIRS = 50
EVAL_SHARD_USD = Decimal("0.01")

COLORS = "WUBRG"
COLOR_LETTERS = dict(
    zip(("White", "Blue", "Black", "Red", "Green"), COLORS, strict=True)
)


# ---------------------------------------------------------------------------
# Checkpoint fetching & manifest helpers
# ---------------------------------------------------------------------------


def standard_corpus_input() -> Input:
    manifest = load_manifest()
    entry = manifest.files[STANDARD_CORPUS_RELPATH]
    return Input(
        name="standard_sample_v1.json",
        key=f"sha256/{entry.sha256}",
        sha256=entry.sha256,
        size_bytes=entry.bytes,
        uri=(ROOT / STANDARD_CORPUS_RELPATH).as_uri(),
    )


def standard_corpus_path() -> Path:
    directory = os.environ.get("ETUDE_INPUTS_DIR")
    if directory:
        return Path(directory) / "standard_sample_v1.json"
    return ROOT / STANDARD_CORPUS_RELPATH


def ensure_checkpoint(
    name: str,
    *,
    cache_dir: Path = DEFAULT_CKPT_CACHE,
) -> Path:
    """Download a pinned R2 checkpoint once, verifying SHA-256 and byte length."""
    ref = CHECKPOINTS[name]
    assert ref.artifact.sha256 is not None and ref.artifact.size_bytes is not None
    cache_dir.mkdir(parents=True, exist_ok=True)
    target = cache_dir / f"{name}-{ref.artifact.sha256[:12]}.safetensors"
    if (
        target.is_file()
        and target.stat().st_size == ref.artifact.size_bytes
        and file_sha256(target) == ref.artifact.sha256
    ):
        return target

    uri = ref.artifact.uri
    if not uri.startswith(f"{R2_JOBS_ROOT}/"):
        raise ValueError(f"unexpected checkpoint URI: {uri}")
    rel = uri.removeprefix(f"{R2_JOBS_ROOT}/")
    store = storage_from_uri(R2_JOBS_ROOT, region="auto")
    tmp = target.with_suffix(".tmp")
    data = store.get(rel)
    tmp.write_bytes(data)
    digest = file_sha256(tmp)
    if digest != ref.artifact.sha256 or tmp.stat().st_size != ref.artifact.size_bytes:
        tmp.unlink(missing_ok=True)
        raise ValueError(
            f"{name}: digest/size mismatch ({digest} vs {ref.artifact.sha256})"
        )
    tmp.replace(target)
    return target


# ---------------------------------------------------------------------------
# Gate 1: Unseen Limited & Purged Standard zero-shot audit
# ---------------------------------------------------------------------------


class UnseenDeal(TrophyDeal):
    population: Population


class StandardDeal(StrictModel):
    first_id: str
    second_id: str
    seed: int
    precision: EvalPrecision = Field(
        default="bf16", exclude_if=lambda value: value == "float32"
    )


@dataclass(frozen=True)
class StandardEntry:
    deck_id: str
    event_id: str
    weight: int
    label: str
    archetype: str
    main: dict[str, int]
    side: dict[str, int]
    unsupported_main: tuple[str, ...]

    @property
    def playable(self) -> bool:
        return not self.unsupported_main


def deck_swap_distance(a: Mapping[str, int], b: Mapping[str, int]) -> int:
    """Half L1 distance between equal-size maindecks (exact card-swap count)."""
    keys = set(a) | set(b)
    return sum(abs(a.get(k, 0) - b.get(k, 0)) for k in keys) // 2


@cache
def load_standard_sample(path: Path | None = None) -> tuple[StandardEntry, ...]:
    source = path or standard_corpus_path()
    expected = standard_corpus_input().sha256
    raw = source.read_bytes()
    actual = sha256(raw).hexdigest()
    if actual != expected:
        raise ValueError(
            f"Standard sample SHA-256 mismatch: expected {expected}, got {actual}"
        )
    rows = json.loads(raw)
    entries: list[StandardEntry] = []
    for row in rows:
        main = {str(k): int(v) for k, v in row["main"].items()}
        side = {str(k): int(v) for k, v in row.get("side", {}).items()}
        unsup = tuple(sorted(managym.unsupported_cards(list(main))))
        entries.append(
            StandardEntry(
                deck_id=str(row["d"]),
                event_id=str(row["e"]),
                weight=int(row["w"]),
                label=str(row["label"]),
                archetype=str(row["name"]).strip(),
                main=main,
                side=side,
                unsupported_main=unsup,
            )
        )
    return tuple(entries)


def connected_components(
    entries: Sequence[StandardEntry], *, max_swaps: int = STANDARD_NEAR_DUP_SWAPS
) -> list[list[StandardEntry]]:
    n = len(entries)
    parent = list(range(n))

    def find(x: int) -> int:
        while parent[x] != x:
            parent[x] = parent[parent[x]]
            x = parent[x]
        return x

    for i in range(n):
        for j in range(i + 1, n):
            if deck_swap_distance(entries[i].main, entries[j].main) <= max_swaps:
                ri, rj = find(i), find(j)
                if ri != rj:
                    parent[ri] = rj

    grouped: dict[int, list[StandardEntry]] = defaultdict(list)
    for i, entry in enumerate(entries):
        grouped[find(i)].append(entry)
    return sorted(
        grouped.values(),
        key=lambda comp: (
            -len(comp),
            -max(e.weight for e in comp),
            min(e.deck_id for e in comp),
        ),
    )


def purged_standard_roster(
    entries: Sequence[StandardEntry] | None = None,
    *,
    max_swaps: int = STANDARD_NEAR_DUP_SWAPS,
) -> tuple[tuple[StandardEntry, ...], dict[str, Any]]:
    """Collapse `<=max_swaps` components to one canonical playable deck each."""
    all_entries = load_standard_sample() if entries is None else tuple(entries)
    playable = tuple(entry for entry in all_entries if entry.playable)

    def _leakage_stats(subset: Sequence[StandardEntry]) -> dict[str, Any]:
        comps = connected_components(subset, max_swaps=max_swaps)
        near_cross = 0
        for i, left in enumerate(subset):
            if any(
                i != j
                and left.event_id != right.event_id
                and deck_swap_distance(left.main, right.main) <= max_swaps
                for j, right in enumerate(subset)
            ):
                near_cross += 1
        cross_comps = [c for c in comps if len({e.event_id for e in c}) > 1]
        early_only = [
            c for c in comps if all(e.event_id in STANDARD_EARLY_EVENTS for e in c)
        ]
        late_only = [
            c for c in comps if all(e.event_id in STANDARD_LATE_EVENTS for e in c)
        ]
        overlap_split = [
            c
            for c in comps
            if any(e.event_id in STANDARD_EARLY_EVENTS for e in c)
            and any(e.event_id in STANDARD_LATE_EVENTS for e in c)
        ]
        return {
            "total_decks": len(subset),
            "within_max_swaps_cross_event": near_cross,
            "components": len(comps),
            "cross_event_components": len(cross_comps),
            "early_only_components": len(early_only),
            "late_only_components": len(late_only),
            "cross_split_overlapping_components_purged": len(overlap_split),
            "late_purged_deck_ids": [
                min(c, key=lambda e: (-e.weight, e.event_id, e.deck_id)).deck_id
                for c in late_only
            ],
        }

    playable_comps = connected_components(playable, max_swaps=max_swaps)
    canonical = tuple(
        min(comp, key=lambda e: (-e.weight, e.event_id, e.deck_id))
        for comp in playable_comps
    )
    audit = {
        "max_swaps": max_swaps,
        "early_events": sorted(STANDARD_EARLY_EVENTS),
        "late_events": sorted(STANDARD_LATE_EVENTS),
        "all_sample": _leakage_stats(all_entries),
        "playable_at_head": _leakage_stats(playable),
        "canonical_decks": [
            {
                "deck_id": deck.deck_id,
                "event_id": deck.event_id,
                "weight": deck.weight,
                "archetype": deck.archetype,
                "component_size": len(comp),
                "component_events": sorted({e.event_id for e in comp}),
                "late_only_purged": all(
                    e.event_id in STANDARD_LATE_EVENTS for e in comp
                ),
            }
            for deck, comp in zip(canonical, playable_comps, strict=True)
        ],
    }
    return canonical, audit


def standard_deal_schedule(
    canonical: Sequence[StandardEntry],
    *,
    count: int = STANDARD_DEALS_COUNT,
) -> tuple[StandardDeal, ...]:
    """Balanced deterministic cross-component pairs with zero mirrors."""
    n = len(canonical)
    if n < 2:
        raise ValueError("need at least two distinct purged Standard components")
    pairs: list[tuple[int, int]] = []
    # Cycle disjoint offsets so every canonical deck appears nearly equally often.
    for stride in range(1, n):
        for i in range(n):
            j = (i + stride) % n
            if i < j:
                pairs.append((i, j))
    rng = np.random.default_rng(STANDARD_DEAL_SEED_BASE)
    chosen: list[tuple[int, int]] = []
    used = Counter[int]()
    remaining = list(pairs)
    while len(chosen) < count and remaining:
        min_use = min(used[i] + used[j] for i, j in remaining)
        candidates = [p for p in remaining if used[p[0]] + used[p[1]] == min_use]
        pick = candidates[int(rng.integers(len(candidates)))]
        chosen.append(pick)
        remaining.remove(pick)
        used[pick[0]] += 1
        used[pick[1]] += 1
    return tuple(
        StandardDeal(
            first_id=canonical[i].deck_id,
            second_id=canonical[j].deck_id,
            seed=STANDARD_DEAL_SEED_BASE + idx,
            precision="bf16",
        )
        for idx, (i, j) in enumerate(chosen)
    )


def unseen_pairing_spec(match: Match[UnseenDeal]) -> PairingSpec:
    deal = UnseenDeal.model_validate(match.config)
    pools = playable_population_pools(deal.population, "held_out")
    return filtered_pool_pairing(
        deal,
        pools,
        corpus_input(deal.population).sha256,
        arena=f"stage0-unseen-{deal.population.lower()}",
    )


def standard_pairing_spec(match: Match[StandardDeal]) -> PairingSpec:
    deal = StandardDeal.model_validate(match.config)
    canonical, _ = purged_standard_roster()
    by_id = {entry.deck_id: entry for entry in canonical}
    first, second = by_id[deal.first_id], by_id[deal.second_id]
    matchup = DeckMatchup(
        population_sha256=standard_corpus_input().sha256,
        entries=(first.deck_id, second.deck_id),
        lists=(managym.Deck(first.main, {}), managym.Deck(second.main, {})),
        decklists="closed",
    )
    return PairingSpec(
        matchup=matchup,
        deal=deal.seed,
        matchup_mode="cross",
        game_seconds=180,
        arena="stage0-purged-standard",
        precision=deal.precision,
    )


def play_unseen_batch(
    matches: Sequence[Match[UnseenDeal]], emit: Emit[UnseenDeal]
) -> None:
    play_deals(matches, emit, unseen_pairing_spec)


def play_standard_batch(
    matches: Sequence[Match[StandardDeal]], emit: Emit[StandardDeal]
) -> None:
    play_deals(matches, emit, standard_pairing_spec)


def training_jobs() -> list[TrainingJob]:
    """Stage 0 is strictly $0 local M4 Max evaluation — zero GPU training jobs."""
    return []


def eval_jobs(state: ExperimentState) -> list[EvalJob]:
    """Declare Gate 1A (4 unseen Limited sets) & Gate 1B (purged Standard) evals."""
    del state
    files = source_bundle_sha256(
        [
            *scoring_sources(),
            Path(limited_pools.__file__).resolve(),
            Path(__file__).resolve(),
        ]
    )
    card_digest = managym.world_identity()["card_digest"]
    native = trophy_heuristic(HEURISTIC_VERSION)
    geo_fast = CheckpointPlayer(name="geo-fast-u2500", checkpoint=GEO_FAST_U2500)
    flat_9set = CheckpointPlayer(name="flat-9set-u2500", checkpoint=FLAT_9SET_U2500)
    jobs: list[EvalJob] = []

    def _local_env_vars(shard: str) -> tuple[Variable, ...]:
        return (
            Variable(name="MANABOT_EVAL_DEVICE", value="mlx"),
            Variable(name="MANABOT_EVAL_SHARD", value=shard),
            Variable(name="OMP_NUM_THREADS", value="1"),
            Variable(name="MKL_NUM_THREADS", value="1"),
        )

    # Gate 1A: Unseen Limited populations (DFT, EOE, TDM, ECL; skip MSH).
    for population in UNSEEN_POPULATIONS:
        prefix = population.lower()
        pools_inp = corpus_input(population)
        env = Environment(
            name=f"stage0-unseen-{prefix}",
            files=files,
            config={
                "population": population,
                "pools": pools_inp.sha256,
                "heuristic_version": HEURISTIC_VERSION,
                "card_digest": card_digest,
            },
        )
        deals = [
            UnseenDeal(
                population=population,
                first=2 * i,
                second=2 * i + 1,
                seed=UNSEEN_DEAL_SEEDS[population] + i,
                precision="bf16",
            )
            for i in UNSEEN_DEALS
        ]
        matchups: tuple[
            tuple[str, CheckpointPlayer, CheckpointPlayer | Code, str], ...
        ] = (
            (
                f"stage0-{prefix}-geo-fast-native-agents-v1",
                geo_fast,
                native,
                f"{prefix}-geo-fast-native",
            ),
            (
                f"stage0-{prefix}-flat-9set-native-agents-v1",
                flat_9set,
                native,
                f"{prefix}-flat-9set-native",
            ),
            (
                f"stage0-{prefix}-geo-vs-flat-agents-v1",
                geo_fast,
                flat_9set,
                f"{prefix}-geo-vs-flat",
            ),
        )
        for name, first_p, second_p, tag in matchups:
            jobs.append(
                EvalJob(
                    play_batch=play_unseen_batch,
                    workers=1,
                    tournament=Benchmark(
                        name=name,
                        environment=env,
                        seatings=tuple(
                            Seating(
                                name=f"{name}-deal-{i + 1}",
                                players=(first_p, second_p),
                                config=deal,
                                games=1,
                                tags=(tag, f"unseen-{prefix}"),
                            )
                            for i, deal in enumerate(deals)
                        ),
                        rollups=CARD_ROLLUPS,
                    ),
                    inputs=(pools_inp,),
                    environment=_local_env_vars(name),
                    setup=machine_setup(
                        " --extra artifacts --extra evaluation --extra mlx"
                    ),
                    extras=("artifacts", "evaluation", "mlx"),
                    max_hours=4.0,
                    max_usd=EVAL_SHARD_USD,
                    max_attempts=2,
                )
            )

    # Gate 1B: Purged Standard zero-shot audit (32 cross-component deals).
    std_inp = standard_corpus_input()
    canonical, _ = purged_standard_roster()
    std_deals = standard_deal_schedule(canonical, count=STANDARD_DEALS_COUNT)
    std_env = Environment(
        name="stage0-purged-standard",
        files=files,
        config={
            "corpus": std_inp.sha256,
            "max_swaps": STANDARD_NEAR_DUP_SWAPS,
            "canonical_count": len(canonical),
            "heuristic_version": HEURISTIC_VERSION,
            "card_digest": card_digest,
        },
    )
    std_matchups: tuple[
        tuple[str, CheckpointPlayer, CheckpointPlayer | Code, str], ...
    ] = (
        (
            "stage0-standard-geo-fast-native-agents-v1",
            geo_fast,
            native,
            "standard-geo-fast-native",
        ),
        (
            "stage0-standard-flat-9set-native-agents-v1",
            flat_9set,
            native,
            "standard-flat-9set-native",
        ),
        (
            "stage0-standard-geo-vs-flat-agents-v1",
            geo_fast,
            flat_9set,
            "standard-geo-vs-flat",
        ),
    )
    for name, first_p, second_p, tag in std_matchups:
        jobs.append(
            EvalJob(
                play_batch=play_standard_batch,
                workers=1,
                tournament=Benchmark(
                    name=name,
                    environment=std_env,
                    seatings=tuple(
                        Seating(
                            name=f"{name}-deal-{i + 1}",
                            players=(first_p, second_p),
                            config=deal,
                            games=1,
                            tags=(tag, "purged-standard"),
                        )
                        for i, deal in enumerate(std_deals)
                    ),
                    rollups=CARD_ROLLUPS,
                ),
                inputs=(std_inp,),
                environment=_local_env_vars(name),
                setup=machine_setup(
                    " --extra artifacts --extra evaluation --extra mlx"
                ),
                extras=("artifacts", "evaluation", "mlx"),
                max_hours=4.0,
                max_usd=EVAL_SHARD_USD,
                max_attempts=2,
            )
        )

    return jobs


def run_standard_audit(
    *,
    out_dir: Path,
    deals: int = STANDARD_AUDIT_DEALS_COUNT,
    device: Literal["mlx", "cpu"] = "mlx",
    precision: EvalPrecision = "bf16",
    checkpoint_path: Path | None = None,
    use_heuristic_only: bool = False,
) -> dict[str, Any]:
    """Run Standard near-duplicate leakage check and `max_actions=64` overflow audit."""
    canonical, leakage_audit = purged_standard_roster()
    schedule = standard_deal_schedule(canonical, count=deals)
    by_id = {entry.deck_id: entry for entry in canonical}

    games: list[PolicyGame] = []
    game_meta: list[dict[str, Any]] = []
    for deal in schedule:
        first, second = by_id[deal.first_id], by_id[deal.second_id]
        d1 = managym.Deck(first.main, {})
        d2 = managym.Deck(second.main, {})
        for leg_idx, (p0, p1) in enumerate(((d1, d2), (d2, d1))):
            setup = managym.GameSetup((p0.player(), p1.player()), decklists="closed")
            games.append(PolicyGame(setup=setup, seed=deal.seed * 4 + leg_idx))
            game_meta.append(
                {
                    "deal_seed": deal.seed,
                    "leg": leg_idx,
                    "seat0_id": first.deck_id if leg_idx == 0 else second.deck_id,
                    "seat1_id": second.deck_id if leg_idx == 0 else first.deck_id,
                    "seat0_arch": first.archetype if leg_idx == 0 else second.archetype,
                    "seat1_arch": second.archetype if leg_idx == 0 else first.archetype,
                }
            )

    overflow_64_report: dict[str, Any]
    distribution_512_report: dict[str, Any]

    if use_heuristic_only:
        # Fast CPU smoke mode: step directly with native Heuristic and count offers.
        offer_counts: list[int] = []
        overflow_games = 0
        overflow_decisions = 0
        for g in games:
            env = managym.Env(seed=g.seed, skip_trivial=True)
            obs, _ = env.reset(g.setup)
            h = managym.Heuristic(max_actions=512)
            hit = False
            for _ in range(1500):
                cnt = env.action_count()
                offer_counts.append(cnt)
                if cnt > 64:
                    overflow_decisions += 1
                    hit = True
                action = h.select_action(obs)
                obs, _, done, truncated, _ = env.step(action)
                if done or truncated:
                    break
            if hit:
                overflow_games += 1
        arr = np.asarray(offer_counts, dtype=np.int32)
        overflow_64_report = {
            "mode": "heuristic-smoke",
            "games": len(games),
            "capacity_failure_games": overflow_games,
            "decisions_over_64": overflow_decisions,
            "total_decisions": int(arr.size),
        }
        distribution_512_report = {
            "total_decisions": int(arr.size),
            "max_offers": int(arr.max()) if arr.size else 0,
            "p95_offers": float(np.percentile(arr, 95)) if arr.size else 0.0,
            "p99_offers": float(np.percentile(arr, 99)) if arr.size else 0.0,
            "gt_64_decisions": int((arr > 64).sum()),
            "gt_64_fraction": float((arr > 64).mean()) if arr.size else 0.0,
        }
    else:
        from manabot.backends.inference import load_evaluator

        ckpt = checkpoint_path or ensure_checkpoint("geo-fast-u2500")
        evaluator = load_evaluator(ckpt, precision, device=device)
        base_space = evaluator.policy.observation_space
        space_64 = PolicySpace(
            settings=DecisionSettings(max_actions=64, action_overflow="error"),
            card_frames=base_space.card_frames,
        )
        space_512 = PolicySpace(
            settings=DecisionSettings(max_actions=512, action_overflow="error"),
            card_frames=base_space.card_frames,
        )
        seeds = [STANDARD_DEAL_SEED_BASE + 10_000 + i for i in range(len(games))]

        # Pass 1: strict max_actions=64 with action_overflow="error"
        outcomes_64 = play_policy_games(
            space_64,
            games,
            seeds,
            evaluator.prepare,
            evaluator.forward,
            lambda _v, _w: None,
            max_steps=2000,
            censor_game_errors=True,
        )
        failures_64 = Counter(o.failure or "complete" for o in outcomes_64)
        overflow_examples = [
            game_meta[i] for i, o in enumerate(outcomes_64) if o.failure == "capacity"
        ]
        overflow_64_report = {
            "checkpoint": "geo-fast-u2500",
            "games": len(games),
            "outcomes": dict(failures_64),
            "capacity_failure_games": failures_64["capacity"],
            "capacity_failure_rate": failures_64["capacity"] / max(len(games), 1),
            "overflow_examples": overflow_examples[:12],
        }

        # Pass 2: max_actions=512 to measure exact legal offer histogram & peak offers
        counts_512: list[int] = []
        gt64_games: set[int] = set()

        def _visit_512(_v: managym.VectorEnv, wave: DecisionWave) -> None:
            for slot, cnt in zip(wave.slots, wave.rows.action_counts, strict=True):
                c = int(cnt)
                counts_512.append(c)
                if c > 64:
                    gt64_games.add(int(slot))

        outcomes_512 = play_policy_games(
            space_512,
            games,
            seeds,
            evaluator.prepare,
            evaluator.forward,
            _visit_512,
            max_steps=2000,
            censor_game_errors=True,
        )
        arr = np.asarray(counts_512, dtype=np.int32)
        distribution_512_report = {
            "games": len(games),
            "outcomes": dict(Counter(o.failure or "complete" for o in outcomes_512)),
            "total_decisions": int(arr.size),
            "max_offers": int(arr.max()) if arr.size else 0,
            "p95_offers": float(np.percentile(arr, 95)) if arr.size else 0.0,
            "p99_offers": float(np.percentile(arr, 99)) if arr.size else 0.0,
            "gt_64_decisions": int((arr > 64).sum()),
            "gt_64_fraction": float((arr > 64).mean()) if arr.size else 0.0,
            "gt_64_games": len(gt64_games),
        }

    payload = {
        "leakage": leakage_audit,
        "overflow_64": overflow_64_report,
        "distribution_512": distribution_512_report,
    }
    out_dir.mkdir(parents=True, exist_ok=True)
    atomic_json(out_dir / "standard_audit.json", payload)
    return payload


# ---------------------------------------------------------------------------
# Gate 2: One-Card-Swap Deck Oracle & V_deck Signal Gate
# ---------------------------------------------------------------------------


@dataclass(frozen=True)
class CardProfile:
    name: str
    definition_id: int
    colors: frozenset[str]
    category: Literal["land", "creature", "spell"]
    mana_value: int
    basic: bool
    land_mana_colors: frozenset[str]


def _land_mana_colors(text: str) -> frozenset[str]:
    outputs = re.findall(r"\badd ([^.;\n]+)", text.lower())
    colors = {
        c for output in outputs for c in re.findall(r"\{([WUBRGC])\}", output.upper())
    }
    if any("mana of any color" in output for output in outputs) or (
        "search your library for a basic land" in text.lower()
    ):
        colors.update(COLORS)
    return frozenset(colors)


@cache
def catalog_profiles() -> dict[str, CardProfile]:
    eligible = {
        row["registry_name"]: row["card_def_id"]
        for row in managym.content_pool(managym.WORLD_SETUP)["definitions"]
        if row["eligibility"] == "eligible"
    }
    profiles: dict[str, CardProfile] = {}
    for row in json.loads(managym.card_definitions_json()):
        name = row["name"]
        if name not in eligible or row["is_token"]:
            continue
        types = row["types"]["types"]
        cost = row["mana_cost"]
        if row["color_override"] is not None:
            cols = {COLOR_LETTERS[c] for c in row["color_override"]}
        elif cost is not None:
            cols = {c for i, c in enumerate(COLORS) if cost["cost"][i]}
            extra = set(cost.get("monocolored_hybrid", ()))
            extra.update(c for pair in cost.get("hybrid", ()) for c in pair)
            cols.update(COLOR_LETTERS[c] for c in extra & COLOR_LETTERS.keys())
        else:
            cols = set()
        cat: Literal["land", "creature", "spell"] = (
            "land"
            if "Land" in types
            else "creature"
            if "Creature" in types
            else "spell"
        )
        profiles[name] = CardProfile(
            name=name,
            definition_id=int(eligible[name]),
            colors=frozenset(cols),
            category=cat,
            mana_value=int(cost["mana_value"]) if cost is not None else 0,
            basic="basic" in row["supertypes"],
            land_mana_colors=_land_mana_colors(row["text_box"])
            if cat == "land"
            else frozenset(),
        )
    return profiles


def _deck_colored_sources(
    deck_main: Mapping[str, int], profiles: Mapping[str, CardProfile]
) -> dict[str, int]:
    sources = {c: 0 for c in COLORS}
    for name, count in deck_main.items():
        prof = profiles[name]
        if prof.category == "land":
            for c in prof.land_mana_colors:
                if c in sources:
                    sources[c] += count
    return sources


def _verify_limited_build(
    fmt: managym.format.Limited,
    pool: Pool,
    main: Mapping[str, int],
) -> managym.Deck:
    """Validate legality through `managym.format.Limited.build` and `issues`."""
    card_pool = managym.CardPool(pool.cards)
    builder = fmt.build(card_pool)
    for name in sorted(main):
        for _ in range(main[name]):
            builder.select(name)
    if not builder.can_stop:
        raise ValueError(f"pool {pool.id}: Limited.build cannot stop on maindeck")
    issues = fmt.issues(builder.deck, pool=card_pool)
    if issues:
        raise ValueError(f"pool {pool.id}: Limited.issues rejected build: {issues}")
    side = {
        name: count - main.get(name, 0)
        for name, count in pool.cards.items()
        if count > main.get(name, 0)
    }
    return managym.Deck(dict(main), side)


@dataclass(frozen=True)
class SwapCase:
    swap_id: str
    population: Population
    pool_id: str
    stratum: Literal["matched", "off_color", "basic_land"]
    card_out: str
    card_in: str
    base_main: dict[str, int]
    swapped_main: dict[str, int]
    base_deck: managym.Deck
    swapped_deck: managym.Deck
    mv_delta: int
    same_colors: bool


def build_swap_benchmark(
    quotas: Mapping[Population, tuple[int, int, int]] = SWAP_QUOTAS,
) -> tuple[tuple[SwapCase, ...], dict[Population, tuple[Pool, ...]]]:
    """Construct `Limited.build`-verified matched & control one-card swaps."""
    profiles = catalog_profiles()
    basics_by_color = {
        "W": "Plains",
        "U": "Island",
        "B": "Swamp",
        "R": "Mountain",
        "G": "Forest",
    }
    swaps: list[SwapCase] = []
    pools_by_pop: dict[Population, tuple[Pool, ...]] = {}

    for pop, (n_matched, n_off, n_basic) in quotas.items():
        pools = playable_population_pools(pop, "held_out")
        pools_by_pop[pop] = pools
        fmt = limited_format(pop)
        used_pools: set[str] = set()
        counts = {"matched": 0, "off_color": 0, "basic_land": 0}
        targets = {"matched": n_matched, "off_color": n_off, "basic_land": n_basic}

        for pool in pools:
            if all(counts[k] >= targets[k] for k in targets):
                break
            if pool.id in used_pools:
                continue
            main = dict(pool.human_build)
            side = {
                name: n - main.get(name, 0)
                for name, n in pool.cards.items()
                if n > main.get(name, 0)
            }
            sources = _deck_colored_sources(main, profiles)
            active_colors = {c for c, n in sources.items() if n > 0}
            main_nonbasics = sorted(
                n
                for n in main
                if not profiles[n].basic and profiles[n].category != "land"
            )
            side_nonbasics = sorted(
                n
                for n in side
                if not profiles[n].basic and profiles[n].category != "land"
            )
            if not main_nonbasics:
                continue

            # 1. Try color+MV-matched nonbasic swap first.
            if counts["matched"] < targets["matched"] and side_nonbasics:
                candidates: list[tuple[tuple[int, int, int, str, str], str, str]] = []
                for c_out in main_nonbasics:
                    p_out = profiles[c_out]
                    for c_in in side_nonbasics:
                        if c_in == c_out:
                            continue
                        p_in = profiles[c_in]
                        if not p_in.colors.issubset(active_colors):
                            continue
                        mv_diff = abs(p_in.mana_value - p_out.mana_value)
                        if mv_diff > 1:
                            continue
                        same_col = int(p_in.colors == p_out.colors)
                        same_cat = int(p_in.category == p_out.category)
                        candidates.append(
                            ((-same_col, mv_diff, -same_cat, c_out, c_in), c_out, c_in)
                        )
                if candidates:
                    candidates.sort()
                    _, c_out, c_in = candidates[0]
                    swapped = dict(main)
                    swapped[c_out] -= 1
                    if swapped[c_out] == 0:
                        del swapped[c_out]
                    swapped[c_in] = swapped.get(c_in, 0) + 1
                    base_d = _verify_limited_build(fmt, pool, main)
                    swap_d = _verify_limited_build(fmt, pool, swapped)
                    p_out, p_in = profiles[c_out], profiles[c_in]
                    swaps.append(
                        SwapCase(
                            swap_id=f"{pop.lower()}-matched-{counts['matched']:03d}",
                            population=pop,
                            pool_id=pool.id,
                            stratum="matched",
                            card_out=c_out,
                            card_in=c_in,
                            base_main=main,
                            swapped_main=swapped,
                            base_deck=base_d,
                            swapped_deck=swap_d,
                            mv_delta=p_in.mana_value - p_out.mana_value,
                            same_colors=p_in.colors == p_out.colors,
                        )
                    )
                    counts["matched"] += 1
                    used_pools.add(pool.id)
                    continue

            # 2. Try off-color negative control (uncastable sideboard spell).
            if counts["off_color"] < targets["off_color"] and side_nonbasics:
                off_side = [
                    c
                    for c in side_nonbasics
                    if bool(profiles[c].colors - active_colors)
                ]
                on_main = [
                    c
                    for c in main_nonbasics
                    if profiles[c].colors.issubset(active_colors)
                ]
                if off_side and on_main:
                    c_out = on_main[0]
                    c_in = min(
                        off_side,
                        key=lambda c: (
                            abs(profiles[c].mana_value - profiles[c_out].mana_value),
                            c,
                        ),
                    )
                    swapped = dict(main)
                    swapped[c_out] -= 1
                    if swapped[c_out] == 0:
                        del swapped[c_out]
                    swapped[c_in] = swapped.get(c_in, 0) + 1
                    base_d = _verify_limited_build(fmt, pool, main)
                    swap_d = _verify_limited_build(fmt, pool, swapped)
                    swaps.append(
                        SwapCase(
                            swap_id=f"{pop.lower()}-offcolor-{counts['off_color']:03d}",
                            population=pop,
                            pool_id=pool.id,
                            stratum="off_color",
                            card_out=c_out,
                            card_in=c_in,
                            base_main=main,
                            swapped_main=swapped,
                            base_deck=base_d,
                            swapped_deck=swap_d,
                            mv_delta=profiles[c_in].mana_value
                            - profiles[c_out].mana_value,
                            same_colors=False,
                        )
                    )
                    counts["off_color"] += 1
                    used_pools.add(pool.id)
                    continue

            # 3. Try basic-land / mana-count control (alternating +1 land / -1 land).
            if counts["basic_land"] < targets["basic_land"]:
                add_land = counts["basic_land"] % 2 == 0
                if add_land:
                    c_out = main_nonbasics[0]
                    top_color = max(COLORS, key=lambda c: (sources[c], c))
                    c_in = basics_by_color[top_color]
                else:
                    main_basics = sorted(n for n in main if profiles[n].basic)
                    on_side = [
                        c
                        for c in side_nonbasics
                        if profiles[c].colors.issubset(active_colors)
                    ]
                    if not main_basics or not on_side:
                        continue
                    c_out = main_basics[0]
                    c_in = on_side[0]
                swapped = dict(main)
                swapped[c_out] -= 1
                if swapped[c_out] == 0:
                    del swapped[c_out]
                swapped[c_in] = swapped.get(c_in, 0) + 1
                base_d = _verify_limited_build(fmt, pool, main)
                swap_d = _verify_limited_build(fmt, pool, swapped)
                swaps.append(
                    SwapCase(
                        swap_id=f"{pop.lower()}-basic-{counts['basic_land']:03d}",
                        population=pop,
                        pool_id=pool.id,
                        stratum="basic_land",
                        card_out=c_out,
                        card_in=c_in,
                        base_main=main,
                        swapped_main=swapped,
                        base_deck=base_d,
                        swapped_deck=swap_d,
                        mv_delta=profiles[c_in].mana_value - profiles[c_out].mana_value,
                        same_colors=False,
                    )
                )
                counts["basic_land"] += 1
                used_pools.add(pool.id)

        for k, target in targets.items():
            if counts[k] < target:
                raise ValueError(
                    f"{pop}: only built {counts[k]}/{target} swaps for stratum {k}"
                )

    return tuple(swaps), pools_by_pop


def _deck_stats_features(
    deck_main: Mapping[str, int],
    fmt_cards,
    stats_table,
    profiles: Mapping[str, CardProfile],
) -> np.ndarray:
    """13D `deck_stats.summarize` + 7D colored sources / uncastable spell fraction."""
    vec = np.zeros((1, len(fmt_cards.keys)), dtype=np.float32)
    index = {key: i for i, key in enumerate(fmt_cards.keys)}
    for name, count in deck_main.items():
        if name in index:
            vec[0, index[name]] = count
    base13 = summarize_stats(stats_table, vec)[0]
    sources = _deck_colored_sources(deck_main, profiles)
    active = {c for c, n in sources.items() if n > 0}
    total_cards = max(sum(deck_main.values()), 1)
    nonlands = sum(
        cnt for n, cnt in deck_main.items() if profiles[n].category != "land"
    )
    uncastable = sum(
        cnt
        for n, cnt in deck_main.items()
        if profiles[n].category != "land" and bool(profiles[n].colors - active)
    )
    src_vec = np.array(
        [
            *(sources[c] / total_cards for c in COLORS),
            sum(sources.values()) / total_cards,
            uncastable / max(nonlands, 1),
        ],
        dtype=np.float32,
    )
    return np.concatenate((base13, src_vec))


def _fit_l2_logistic(
    x_train: np.ndarray, y_train: np.ndarray, *, l2: float = 1.0
) -> tuple[np.ndarray, float]:
    """Deterministic L2-regularized logistic regression via Newton-IRLS."""
    n, d = x_train.shape
    mean = x_train.mean(axis=0)
    std = x_train.std(axis=0)
    std = np.where(std > 1e-6, std, 1.0)
    z = (x_train - mean) / std
    xa = np.hstack([z, np.ones((n, 1), dtype=np.float64)])
    w = np.zeros(d + 1, dtype=np.float64)
    reg = np.eye(d + 1, dtype=np.float64) * l2
    reg[-1, -1] = 0.0
    for _ in range(30):
        logits = np.clip(xa @ w, -30.0, 30.0)
        p = 1.0 / (1.0 + np.exp(-logits))
        grad = xa.T @ (p - y_train) + reg @ w
        weight = np.maximum(p * (1.0 - p), 1e-6)
        hess = (xa.T * weight) @ xa + reg
        step = np.linalg.solve(hess, grad)
        w -= step
        if float(np.max(np.abs(step))) < 1e-6:
            break
    coef = w[:-1] / std
    intercept = float(w[-1] - np.dot(coef, mean))
    return coef, intercept


def _fit_ridge(
    x_train: np.ndarray, y_train: np.ndarray, *, l2: float = 10.0
) -> tuple[np.ndarray, float]:
    mean = x_train.mean(axis=0)
    std = x_train.std(axis=0)
    std = np.where(std > 1e-6, std, 1.0)
    z = (x_train - mean) / std
    y_mean = float(y_train.mean())
    reg = np.eye(z.shape[1], dtype=np.float64) * l2
    w = np.linalg.solve(z.T @ z + reg, z.T @ (y_train - y_mean))
    coef = w / std
    intercept = float(y_mean - np.dot(coef, mean))
    return coef, intercept


def _rank_metrics(scores: np.ndarray, deltas: np.ndarray) -> dict[str, Any]:
    nonzero = deltas != 0
    sign_acc = (
        float(((scores[nonzero] > 0) == (deltas[nonzero] > 0)).mean())
        if nonzero.any()
        else None
    )
    pos = scores[deltas > 0]
    neg = scores[deltas < 0]
    auc = None
    if len(pos) and len(neg):
        diff = pos[:, None] - neg[None, :]
        auc = float((diff > 0).mean() + 0.5 * (diff == 0).mean())
    try:
        rho = float(correlation(scores.tolist(), deltas.tolist(), method="ranked"))
    except StatisticsError:
        rho = None
    return {
        "n": int(len(deltas)),
        "nonzero_n": int(nonzero.sum()),
        "sign_accuracy": sign_acc,
        "auc": auc,
        "spearman_rho": rho,
    }


def _cv_evaluate_probe(
    features: np.ndarray,
    deltas: np.ndarray,
    populations: Sequence[Population],
    strata: Sequence[str],
    *,
    l2_logit: float = 1.0,
    l2_ridge: float = 10.0,
) -> dict[str, Any]:
    """5-fold stratified CV + zero-shot leave-one-set-out (`TLA+FDN -> DFT`)."""
    n = len(deltas)
    folds = np.arange(n) % 5
    logit_preds = np.zeros(n, dtype=np.float64)
    ridge_preds = np.zeros(n, dtype=np.float64)
    for fold in range(5):
        train_mask = folds != fold
        test_mask = folds == fold
        nz = train_mask & (deltas != 0)
        if nz.sum() >= 4 and len(np.unique(deltas[nz] > 0)) == 2:
            w, b = _fit_l2_logistic(
                features[nz], (deltas[nz] > 0).astype(np.float64), l2=l2_logit
            )
            logit_preds[test_mask] = features[test_mask] @ w + b
        if train_mask.sum() >= 4:
            wr, br = _fit_ridge(features[train_mask], deltas[train_mask], l2=l2_ridge)
            ridge_preds[test_mask] = features[test_mask] @ wr + br

    # Leave-one-set-out to unseen DFT
    pop_arr = np.asarray(populations)
    stratum_arr = np.asarray(strata)
    dft_mask = pop_arr == "DFT"
    train_seen = ~dft_mask
    dft_logit = np.zeros(int(dft_mask.sum()), dtype=np.float64)
    dft_ridge = np.zeros(int(dft_mask.sum()), dtype=np.float64)
    nz_seen = train_seen & (deltas != 0)
    if (
        dft_mask.any()
        and nz_seen.sum() >= 4
        and len(np.unique(deltas[nz_seen] > 0)) == 2
    ):
        w, b = _fit_l2_logistic(
            features[nz_seen], (deltas[nz_seen] > 0).astype(np.float64), l2=l2_logit
        )
        dft_logit = features[dft_mask] @ w + b
    if dft_mask.any() and train_seen.sum() >= 4:
        wr, br = _fit_ridge(features[train_seen], deltas[train_seen], l2=l2_ridge)
        dft_ridge = features[dft_mask] @ wr + br

    return {
        "cv5_logistic_all": _rank_metrics(logit_preds, deltas),
        "cv5_logistic_matched": _rank_metrics(
            logit_preds[stratum_arr == "matched"], deltas[stratum_arr == "matched"]
        ),
        "cv5_logistic_controls": _rank_metrics(
            logit_preds[stratum_arr != "matched"], deltas[stratum_arr != "matched"]
        ),
        "cv5_ridge_all": _rank_metrics(ridge_preds, deltas),
        "cv5_ridge_matched": _rank_metrics(
            ridge_preds[stratum_arr == "matched"], deltas[stratum_arr == "matched"]
        ),
        "zero_shot_dft_logistic": _rank_metrics(dft_logit, deltas[dft_mask])
        if dft_mask.any()
        else None,
        "zero_shot_dft_ridge": _rank_metrics(dft_ridge, deltas[dft_mask])
        if dft_mask.any()
        else None,
    }


def _extract_frozen_card_embeddings(
    checkpoint_path: Path, definition_ids: Sequence[int]
) -> dict[int, np.ndarray]:
    """Extract frozen RL `Policy.encode_card_rules` vectors on Torch CPU."""
    import torch

    from manabot.backends.torch.checkpoint import load_policy

    policy, _ = load_policy(checkpoint_path)
    policy.eval()
    unique_ids = tuple(sorted(set(definition_ids)))
    with torch.no_grad():
        vectors = policy.encode_card_rules(unique_ids).cpu().numpy()
    return {def_id: vectors[i] for i, def_id in enumerate(unique_ids)}


def run_swap_oracle(
    *,
    out_dir: Path,
    quotas: Mapping[Population, tuple[int, int, int]] = SWAP_QUOTAS,
    opponents_per_swap: int = SWAP_OPPONENTS,
    streams: int = 64,
    device: Literal["mlx", "cpu"] = "mlx",
    precision: EvalPrecision = "bf16",
    checkpoint_path: Path | None = None,
    use_heuristic_smoke: bool = False,
) -> dict[str, Any]:
    """Play paired games on 128 legal swaps and benchmark the three V_deck baselines."""
    if opponents_per_swap < 2 or opponents_per_swap % 2 != 0:
        raise ValueError("opponents_per_swap must be an even integer >= 2")
    swaps, pools_by_pop = build_swap_benchmark(quotas)
    profiles = catalog_profiles()
    half_k = opponents_per_swap // 2

    # Schedule paired CRN games: for each swap, opponent k, seat s in (0, 1):
    # play base_deck vs opp and swapped_deck vs opp with identical deal & policy seeds.
    games: list[PolicyGame] = []
    seeds: list[int] = []
    # index map: (swap_idx, is_swapped, opp_idx, hero_seat) -> game_idx
    game_index: list[tuple[int, int, int, int]] = []
    rng = np.random.default_rng(SWAP_BASE_SEED)

    for s_idx, swap in enumerate(swaps):
        opp_candidates = [
            p for p in pools_by_pop[swap.population] if p.id != swap.pool_id
        ]
        chosen_idx = rng.choice(
            len(opp_candidates), size=opponents_per_swap, replace=False
        )
        for o_idx, pool_pos in enumerate(chosen_idx):
            opp_deck = pool_deck(opp_candidates[int(pool_pos)])
            for hero_seat in (0, 1):
                deal_seed = SWAP_BASE_SEED + s_idx * 1000 + o_idx * 10 + hero_seat
                policy_seed = (
                    SWAP_BASE_SEED + 1_000_000 + s_idx * 1000 + o_idx * 10 + hero_seat
                )
                for variant_idx, hero_deck in enumerate(
                    (swap.base_deck, swap.swapped_deck)
                ):
                    players = (
                        (hero_deck.player(), opp_deck.player())
                        if hero_seat == 0
                        else (opp_deck.player(), hero_deck.player())
                    )
                    games.append(
                        PolicyGame(
                            setup=managym.GameSetup(players, decklists="closed"),
                            seed=deal_seed,
                        )
                    )
                    seeds.append(policy_seed)
                    game_index.append((s_idx, variant_idx, o_idx, hero_seat))

    n_swaps = len(swaps)
    # Scores [swap, variant(0=base,1=swapped), opp, seat] and turn-0 V(s_0)
    win_grid = np.full((n_swaps, 2, opponents_per_swap, 2), np.nan, dtype=np.float64)
    v0_grid = np.full((n_swaps, 2, opponents_per_swap, 2), np.nan, dtype=np.float64)
    failures = Counter[str]()

    if use_heuristic_smoke:
        for idx, (g, (s_idx, v_idx, o_idx, hero_seat)) in enumerate(
            zip(games, game_index, strict=True)
        ):
            env = managym.Env(seed=g.seed, skip_trivial=True)
            obs, _ = env.reset(g.setup)
            h = managym.Heuristic(max_actions=64)
            v0_grid[s_idx, v_idx, o_idx, hero_seat] = 0.0
            for _ in range(1000):
                obs, _, done, truncated, _ = env.step(h.select_action(obs))
                if done:
                    w = env.winner_index()
                    win_grid[s_idx, v_idx, o_idx, hero_seat] = (
                        0.5 if w is None or w < 0 else float(w == hero_seat)
                    )
                    break
                if truncated:
                    failures["truncated"] += 1
                    break
    else:
        cache_npz = out_dir / "swap_oracle_games.npz"
        cache_meta = out_dir / "swap_oracle_games_meta.json"
        loaded_cache = False
        if cache_npz.is_file() and cache_meta.is_file():
            meta = json.loads(cache_meta.read_text())
            if (
                meta.get("n_swaps") == n_swaps
                and meta.get("opponents_per_swap") == opponents_per_swap
                and meta.get("total_games") == len(games)
            ):
                npz = np.load(cache_npz)
                win_grid = npz["win_grid"]
                v0_grid = npz["v0_grid"]
                failures.update(meta.get("failures", {}))
                loaded_cache = True

        if not loaded_cache:
            from manabot.backends.inference import load_evaluator

            ckpt = checkpoint_path or ensure_checkpoint("geo-fast-u2500")
            evaluator = load_evaluator(ckpt, precision, device=device)
            space = evaluator.policy.observation_space
            t_games = perf_counter()

            for batch_idx, batch_start in enumerate(range(0, len(games), streams)):
                batch_end = min(batch_start + streams, len(games))
                batch_games = games[batch_start:batch_end]
                batch_seeds = seeds[batch_start:batch_end]
                seen_hero_v0 = np.zeros(len(batch_games), dtype=bool)

                def _visit_v0(_v: managym.VectorEnv, wave: DecisionWave) -> None:
                    if wave.values is None:
                        return
                    for row_i, (slot, actor) in enumerate(
                        zip(wave.slots, wave.actors, strict=True)
                    ):
                        if seen_hero_v0[slot]:
                            continue
                        s_i, v_i, o_i, hero_seat = game_index[batch_start + int(slot)]
                        if int(actor) == hero_seat:
                            v0_grid[s_i, v_i, o_i, hero_seat] = float(
                                wave.values[row_i]
                            )
                            seen_hero_v0[slot] = True

                outcomes = play_policy_games(
                    space,
                    batch_games,
                    batch_seeds,
                    evaluator.prepare,
                    evaluator.forward,
                    _visit_v0,
                    max_steps=2000,
                    censor_game_errors=True,
                )
                for local_i, out in enumerate(outcomes):
                    s_i, v_i, o_i, hero_seat = game_index[batch_start + local_i]
                    if out.failure:
                        failures[out.failure] += 1
                    else:
                        w = out.winner
                        win_grid[s_i, v_i, o_i, hero_seat] = (
                            0.5 if w is None or w < 0 else float(w == hero_seat)
                        )
                if (batch_idx + 1) % 16 == 0 or batch_end == len(games):
                    print(
                        f"[swap-oracle] {batch_end}/{len(games)} games "
                        f"({perf_counter() - t_games:.0f}s elapsed, failures={dict(failures)})",
                        flush=True,
                    )

            out_dir.mkdir(parents=True, exist_ok=True)
            np.savez(cache_npz, win_grid=win_grid, v0_grid=v0_grid)
            atomic_json(
                cache_meta,
                {
                    "n_swaps": n_swaps,
                    "opponents_per_swap": opponents_per_swap,
                    "total_games": len(games),
                    "failures": dict(failures),
                },
            )

    # Paired deltas (only on opponent/seat pairs where both base & swapped completed)
    valid_pair = np.isfinite(win_grid[:, 0]) & np.isfinite(win_grid[:, 1])
    pair_diff = np.where(valid_pair, win_grid[:, 1] - win_grid[:, 0], np.nan)
    delta_all = np.nanmean(pair_diff, axis=(1, 2))
    delta_half_a = np.nanmean(pair_diff[:, :half_k, :], axis=(1, 2))
    delta_half_b = np.nanmean(pair_diff[:, half_k:, :], axis=(1, 2))

    valid_v0 = np.isfinite(v0_grid[:, 0]) & np.isfinite(v0_grid[:, 1])
    v0_diff = np.where(valid_v0, v0_grid[:, 1] - v0_grid[:, 0], np.nan)
    delta_v0 = np.nanmean(v0_diff, axis=(1, 2))

    def _split_half(mask: np.ndarray) -> dict[str, Any]:
        a = delta_half_a[mask]
        b = delta_half_b[mask]
        ok = np.isfinite(a) & np.isfinite(b)
        a, b = a[ok], b[ok]
        if len(a) < 3:
            return {"n": int(len(a)), "rho": None, "ci95": None, "spearman_brown": None}
        try:
            rho = float(correlation(a.tolist(), b.tolist(), method="ranked"))
        except StatisticsError:
            rho = None
        boot = []
        brng = np.random.default_rng(SWAP_BASE_SEED + 77)
        for _ in range(4000):
            idx = brng.integers(0, len(a), size=len(a))
            try:
                boot.append(
                    float(
                        correlation(a[idx].tolist(), b[idx].tolist(), method="ranked")
                    )
                )
            except StatisticsError:
                continue
        ci = (
            [float(np.percentile(boot, 2.5)), float(np.percentile(boot, 97.5))]
            if boot
            else None
        )
        sb = (2 * rho / (1 + rho)) if (rho is not None and rho > -0.99) else None
        return {
            "n": int(len(a)),
            "rho": rho,
            "ci95": ci,
            "spearman_brown": sb,
            "mean_abs_delta": float(np.nanmean(np.abs(delta_all[mask]))),
            "mean_delta": float(np.nanmean(delta_all[mask])),
        }

    strata = [s.stratum for s in swaps]
    populations = [s.population for s in swaps]
    stratum_arr = np.asarray(strata)
    pop_arr = np.asarray(populations)

    reliability = {
        "all": _split_half(np.ones(n_swaps, dtype=bool)),
        "matched": _split_half(stratum_arr == "matched"),
        "off_color": _split_half(stratum_arr == "off_color"),
        "basic_land": _split_half(stratum_arr == "basic_land"),
        "by_set": {pop: _split_half(pop_arr == pop) for pop in quotas},
    }

    # Baseline 1: Turn-0 V(s_0)
    v0_baseline = {
        "all": _rank_metrics(np.nan_to_num(delta_v0), delta_all),
        "matched": _rank_metrics(
            np.nan_to_num(delta_v0[stratum_arr == "matched"]),
            delta_all[stratum_arr == "matched"],
        ),
        "controls": _rank_metrics(
            np.nan_to_num(delta_v0[stratum_arr != "matched"]),
            delta_all[stratum_arr != "matched"],
        ),
        "dft_only": _rank_metrics(
            np.nan_to_num(delta_v0[pop_arr == "DFT"]),
            delta_all[pop_arr == "DFT"],
        )
        if (pop_arr == "DFT").any()
        else None,
    }

    # Baseline 2: deck_stats + colored mana sources logistic / ridge
    stats_by_pop = {}
    for pop in quotas:
        fc = format_cards(limited_format(pop))
        stats_by_pop[pop] = (fc, deck_stats(fc))
    x_stats = np.stack(
        [
            _deck_stats_features(s.swapped_main, *stats_by_pop[s.population], profiles)
            - _deck_stats_features(s.base_main, *stats_by_pop[s.population], profiles)
            for s in swaps
        ],
        axis=0,
    ).astype(np.float64)
    stats_baseline = _cv_evaluate_probe(x_stats, delta_all, populations, strata)

    # Baseline 3: frozen RL encode_card_rules (skipped only in heuristic smoke)
    rl_rules_baseline: dict[str, Any] | None = None
    if not use_heuristic_smoke:
        ckpt = checkpoint_path or ensure_checkpoint("geo-fast-u2500")
        all_card_names = {
            name for s in swaps for name in (*s.base_main, *s.swapped_main)
        }
        def_ids = [profiles[name].definition_id for name in all_card_names]
        emb_map = _extract_frozen_card_embeddings(ckpt, def_ids)
        x_delta_e = np.stack(
            [
                emb_map[profiles[s.card_in].definition_id]
                - emb_map[profiles[s.card_out].definition_id]
                for s in swaps
            ],
            axis=0,
        ).astype(np.float64)
        # Also test zero-shot cosine synergy with the rest of the deck.
        cos_scores = np.zeros(n_swaps, dtype=np.float64)
        for i, s in enumerate(swaps):
            rest = []
            for name, cnt in s.base_main.items():
                rem = cnt - (1 if name == s.card_out else 0)
                if rem > 0 and not profiles[name].basic:
                    rest.extend([emb_map[profiles[name].definition_id]] * rem)
            if rest:
                mean_deck = np.mean(rest, axis=0)
                norm_d = np.linalg.norm(mean_deck) + 1e-8
                e_in = emb_map[profiles[s.card_in].definition_id]
                e_out = emb_map[profiles[s.card_out].definition_id]
                cos_scores[i] = float(
                    np.dot(e_in, mean_deck) / ((np.linalg.norm(e_in) + 1e-8) * norm_d)
                    - np.dot(e_out, mean_deck)
                    / ((np.linalg.norm(e_out) + 1e-8) * norm_d)
                )
        rl_rules_baseline = {
            "linear_probe": _cv_evaluate_probe(
                x_delta_e, delta_all, populations, strata, l2_logit=10.0, l2_ridge=100.0
            ),
            "zero_shot_cosine_synergy_all": _rank_metrics(cos_scores, delta_all),
            "zero_shot_cosine_synergy_matched": _rank_metrics(
                cos_scores[stratum_arr == "matched"],
                delta_all[stratum_arr == "matched"],
            ),
        }

    payload = {
        "n_swaps": n_swaps,
        "opponents_per_swap": opponents_per_swap,
        "total_games": len(games),
        "failures": dict(failures),
        "reliability": reliability,
        "baselines": {
            "turn0_v_s0": v0_baseline,
            "deck_stats_colored_sources": stats_baseline,
            "frozen_rl_encode_card_rules": rl_rules_baseline,
        },
        "swaps": [
            {
                "swap_id": s.swap_id,
                "population": s.population,
                "pool_id": s.pool_id,
                "stratum": s.stratum,
                "card_out": s.card_out,
                "card_in": s.card_in,
                "mv_delta": s.mv_delta,
                "same_colors": s.same_colors,
                "delta_wr": float(delta_all[i]),
                "delta_half_a": float(delta_half_a[i]),
                "delta_half_b": float(delta_half_b[i]),
                "delta_v0": float(delta_v0[i]) if np.isfinite(delta_v0[i]) else None,
            }
            for i, s in enumerate(swaps)
        ],
    }
    out_dir.mkdir(parents=True, exist_ok=True)
    atomic_json(out_dir / "swap_oracle.json", payload)
    return payload


# ---------------------------------------------------------------------------
# Gate 3: 4-Way Search-Lift Decomposition (flat32 vs raw)
# ---------------------------------------------------------------------------


def prepare_tla_beliefs(
    *,
    out_dir: Path = DEFAULT_BELIEF_DIR,
    deck_games: int = 2400,
    deck_steps: int = 3000,
    hand_games: int = 1200,
    hand_steps: int = 2000,
    device: str = "mps",
) -> dict[str, Any]:
    """Fit & verify TLA `OpponentDeckHypothesizer` and `OpponentHandPredictor` on train split."""
    import torch

    from experiments.deck_belief import play_and_record_closed_games, training_pools
    from experiments.hand_belief import journal_roots, score_held_out
    from manabot.backends.torch.deck_hypothesis import save_deck_hypothesizer
    from manabot.backends.torch.deck_hypothesis_fit import (
        create_deck_hypothesis_trainer,
        ingest_from_directory,
        train_steps as fit_deck_steps,
    )
    from manabot.backends.torch.hand_prediction import (
        OpponentHandPredictor,
        save_hand_predictor,
    )
    from manabot.backends.torch.hand_prediction_fit import train_steps as fit_hand_steps

    out_dir.mkdir(parents=True, exist_ok=True)
    corpus = PoolCorpus.read(corpus_path("TLA"))
    fit_pools, _ = training_pools(corpus)
    held_out = list(playable_population_pools("TLA", "held_out"))
    fmt = limited_format("TLA")

    # 1. Record closed-deck TLA training games (fit pools ONLY, zero held-out leakage).
    train_games_dir = out_dir / "train_games"
    train_games_dir.mkdir(parents=True, exist_ok=True)
    train_journal = train_games_dir / "live.jsonl"
    if not train_journal.is_file():
        play_and_record_closed_games(
            fit_pools, train_journal, num_games=max(deck_games, hand_games), seed=0
        )

    # 2. Fit OpponentDeckHypothesizer from recorded closed games.
    deck_ckpt = out_dir / "opponent-deck-hypothesizer.safetensors"
    deck_device = (
        "cpu"
        if device == "cpu"
        else ("mps" if torch.backends.mps.is_available() else "cpu")
    )
    deck_cfg = DeckBeliefTraining(
        max_games_buffer=max(deck_games, 16),
        warmup_games=min(64, max(deck_games, 1)),
    )
    trainer = create_deck_hypothesis_trainer(
        deck_cfg, seed=0, device=deck_device, fmt=fmt
    )
    ingest_from_directory(trainer, train_games_dir, max_games=deck_games)
    fit_deck_steps(trainer, steps=deck_steps)
    trainer.model.eval()
    save_deck_hypothesizer(trainer.model, deck_ckpt)

    # Verify held-out NLL beats UniformDeckBelief on held-out TLA pools.
    rng = np.random.default_rng(0)
    ho_decks = corpus_decks(corpus, "held_out")[: min(128, max(deck_games, 8))]
    reveals_8 = [reveal_at(reveal(ex.main, rng), 8) for ex in ho_decks]
    uniform_nll = score_deck_arm(
        UniformDeckBelief(fmt), reveals_8, samples=0
    ).nats_per_draw
    learned_belief = LearnedDeckBelief(trainer.model, fmt)
    fmt_id = format_cards(fmt).format_identity
    bound_rows = [
        (
            DeckEvidence(
                fmt_id,
                sum(row.known_main.values()) + sum(row.residual.values()),
                0,
                row.known_main,
                {},
            ),
            row.residual,
        )
        for row in reveals_8
    ]
    _, iwae_arr = learned_belief.order_bound_nll(bound_rows, perms=8, seed=0)
    total_rem = sum(ev.remaining_main for ev, _ in bound_rows)
    learned_nll = float(np.sum(iwae_arr) / total_rem) if total_rem else None

    # 3. Fit OpponentHandPredictor from recorded closed games.
    hand_ckpt = out_dir / "opponent-hand-predictor.safetensors"
    hand_cfg = HandBeliefTraining()
    hand_space = PolicySpace(
        settings=DecisionSettings(max_actions=64, action_overflow="first-legal"),
        card_frames=False,
    )
    hand_model = OpponentHandPredictor(
        hand_cfg.encoder_config(hand_space), hand_space
    ).to(deck_device)
    hand_optimizer = torch.optim.AdamW(
        hand_model.parameters(),
        lr=hand_cfg.learning_rate,
        weight_decay=hand_cfg.weight_decay,
    )
    ho_games_dir = out_dir / "held_out_hand_check"
    ho_games_dir.mkdir(parents=True, exist_ok=True)
    ho_journal = ho_games_dir / "held_out.jsonl"
    if not ho_journal.is_file():
        play_and_record_closed_games(
            held_out, ho_journal, num_games=min(64, max(hand_games, 4)), seed=99
        )

    train_trajs = [
        entry.trajectory
        for entry in islice(
            journal_roots(train_games_dir, hand_space, np.random.default_rng(1)),
            hand_games,
        )
    ]
    train_roots = [root for traj in train_trajs for root in traj.roots]
    fit_hand_steps(
        hand_model,
        hand_optimizer,
        train_roots,
        np.random.default_rng(2),
        steps=hand_steps,
        batch_size=min(hand_cfg.batch_size, max(len(train_roots), 1)),
        prefixes_per_row=hand_cfg.prefixes_per_row,
    )
    save_hand_predictor(hand_model, hand_ckpt)
    hand_model.eval()
    ho_entries = list(journal_roots(ho_games_dir, hand_space, np.random.default_rng(3)))
    scored, opened, total_roots = score_held_out(
        hand_model, ho_entries, np.random.default_rng(4)
    )
    phys_nll = sum(r.nll[0] for r in scored) / max(
        sum(r.hidden_cards for r in scored), 1
    )
    pred_nll = sum(r.nll[1] for r in scored) / max(
        sum(r.hidden_cards for r in scored), 1
    )

    receipt = {
        "deck_checkpoint": str(deck_ckpt),
        "hand_checkpoint": str(hand_ckpt),
        "deck_nll_8reveals": {
            "uniform": uniform_nll,
            "hypothesizer": learned_nll,
            "delta_nats": (
                learned_nll - uniform_nll
                if learned_nll is not None and uniform_nll is not None
                else None
            ),
        },
        "hand_nll_held_out": {
            "physical": phys_nll,
            "predictor": pred_nll,
            "delta_nats": pred_nll - phys_nll,
            "materialized": opened,
            "roots": total_roots,
        },
    }
    atomic_json(out_dir / "belief_receipt.json", receipt)
    return receipt


def _make_world_drawer(
    world_model: WorldModel,
    env: managym.Env,
    frame: DecisionFrame,
    viewer_hash: str,
    seed: int,
    deadline: float,
    *,
    fmt: managym.format.Limited,
    deck_belief: Any | None,
    hand_belief: Any | None,
    opponent_main: Mapping[str, int],
    event_log: PublicEventLog,
    obs: managym.Observation,
    stats: Counter[str],
) -> Callable[[int], tuple[PhysicalSearchWorld, ...]]:
    """Build one of the four world-model samplers for `flat_mirror`."""
    viewer = frame.actor
    rollout_rng = np.random.default_rng(seed ^ 0x98BCDA)
    world_rng = np.random.default_rng(seed ^ 0x345ABC)

    def check() -> None:
        check_deadline(deadline)

    def _wrap_branches(
        branches: Sequence[tuple[managym.Env, int]],
    ) -> tuple[PhysicalSearchWorld, ...]:
        return tuple(
            PhysicalSearchWorld(
                branch.snapshot(),
                w_seed,
                rollout_rng.integers(0, 2**63, size=len(frame.offers)).tolist(),
            )
            for branch, w_seed in branches
        )

    if world_model == "open-uniform":
        cached: list[PhysicalSearchWorld] = []
        gen = None

        def draw_open(count: int) -> tuple[PhysicalSearchWorld, ...]:
            nonlocal gen
            if gen is None:
                gen = physical_search_worlds(
                    env, frame, viewer_hash, seed=seed, check=check
                )
            cached.extend(islice(gen, max(0, count - len(cached))))
            stats["open_uniform_roots"] += 1
            return tuple(cached[:count])

        return draw_open

    if world_model == "oracle-hand":

        def draw_oracle(count: int) -> tuple[PhysicalSearchWorld, ...]:
            opp = 1 - viewer
            true_hand = dict(env.hand_snapshot(opp).cards)
            cj = env.hidden_hand_constraints_json(viewer)
            branches: list[tuple[managym.Env, int]] = []
            for _ in range(count):
                check()
                w_seed = int(world_rng.integers(0, 2**63))
                branch = env.materialize_sampled_hand(viewer, cj, true_hand, w_seed)
                branches.append((branch, w_seed))
            stats["oracle_hand_roots"] += 1
            return _wrap_branches(branches)

        return draw_oracle

    if world_model == "open-hand-predictor":

        def draw_hand_pred(count: int) -> tuple[PhysicalSearchWorld, ...]:
            assert hand_belief is not None
            cj = env.hidden_hand_constraints_json(viewer)
            cond = hand_conditions(opponent_main, cj)
            if cond is None or cond.hidden_size == 0:
                stats["hand_pred_zero_hidden_or_skipped"] += 1
                return tuple(
                    islice(
                        physical_search_worlds(
                            env, frame, viewer_hash, seed=seed, check=check
                        ),
                        count,
                    )
                )
            try:
                rows = hand_belief.observation_space.encode(env)
                draws = hand_belief.sample(rows, [cond] * count, seed=seed, check=check)
            except (managym.ObservationCapacity, managym.AgentError):
                stats["hand_pred_encode_fallback"] += 1
                return tuple(
                    islice(
                        physical_search_worlds(
                            env, frame, viewer_hash, seed=seed, check=check
                        ),
                        count,
                    )
                )
            branches: list[tuple[managym.Env, int]] = []
            for draw in draws:
                check()
                w_seed = int(world_rng.integers(0, 2**63))
                try:
                    counts = validate_hand_counts(draw.counts, cj)
                    branch = env.materialize_sampled_hand(viewer, cj, counts, w_seed)
                    branches.append((branch, w_seed))
                except (ValueError, managym.AgentError):
                    stats["hand_pred_infeasible"] += 1
            if not branches:
                stats["hand_pred_all_infeasible_fallback"] += 1
                return tuple(
                    islice(
                        physical_search_worlds(
                            env, frame, viewer_hash, seed=seed, check=check
                        ),
                        count,
                    )
                )
            stats["hand_pred_roots"] += 1
            return _wrap_branches(branches)

        return draw_hand_pred

    # world_model == "closed-hypothesizer"
    def draw_closed(count: int) -> tuple[PhysicalSearchWorld, ...]:
        assert deck_belief is not None
        viewer_obs = Observation.from_json(env.semantic_observation_json(viewer))
        history = ViewerHistory.from_observation(viewer_obs)
        evidence = deck_evidence(env, history, fmt)
        evidence = replace(evidence, gameplay=event_log.snapshot(obs, viewer=viewer))
        batch = deck_belief.sample(evidence, count=count, seed=seed, check=check)
        proposals = hypothesized_worlds(env, batch, fmt, seed=seed, check=check)
        stats["closed_hyp_roots"] += 1
        stats["closed_hyp_worlds"] += len(proposals.worlds)
        stats["closed_hyp_infeasible"] += proposals.infeasible
        stats["closed_hyp_exhausted"] += proposals.exhausted
        return _wrap_branches([(w.engine, w.deal_seed) for w in proposals.worlds])

    return draw_closed


def _play_decomp_leg(
    spec: PairingSpec,
    leg: Leg,
    *,
    world_model: WorldModel,
    evaluator: Evaluator,
    space: PolicySpace,
    fmt: managym.format.Limited,
    deck_belief: Any | None,
    hand_belief: Any | None,
    record: Path,
    stats: Counter[str],
    search_arm: SearchArm = SEARCH_DECOMP_ARM,
    candidate_raw: bool = False,
) -> tuple[int | None, float, list[float]]:
    """Play one replay-verified crossed leg: candidate (search or raw) vs raw."""
    env = managym.Env(seed=spec.deal, skip_trivial=True)
    counts = [0, 0]
    latencies: list[float] = []
    started = perf_counter()
    leg_deadline = started + spec.game_seconds
    fmt_cards = format_cards(fmt)
    event_log = PublicEventLog(
        name_to_idx={name: i for i, name in enumerate(fmt_cards.names)},
        num_cards=len(fmt_cards.names),
    )
    overflow = space.settings.action_overflow
    deck_by_seat = [
        dict(leg.setup.hero_deck),
        dict(leg.setup.villain_deck),
    ]

    with closing(
        ScalarCapture(spec.deal, games_path=record, failure_directory=record.parent)
    ) as capture:
        obs, _ = capture.reset(env, EngineMatch(leg.setup).to_rust())
        predict_root(evaluator, space, env)
        with capture.guard():
            for revision in range(spec.max_commands):
                clock = perf_counter()
                frame = DecisionFrame.from_json(env.semantic_decision_frame_json())
                actor = frame.actor
                participant = leg.seat_players[actor]
                seed = int(
                    np.random.SeedSequence(
                        [spec.deal, actor, counts[actor]]
                    ).generate_state(1, dtype=np.uint64)[0]
                )
                counts[actor] += 1
                deadline = min(clock + CHOICE_SECONDS, leg_deadline)
                prior, _ = predict_root(evaluator, space, env)

                if participant == "opponent" or candidate_raw:
                    ctx = DecisionContext(
                        evaluator,
                        space,
                        actor,
                        prior,
                        frame.offers[: len(prior)],
                        seed,
                        deadline,
                        lambda _n: (),
                        overflow,
                        1,
                        None,
                    )
                    choice = raw_choice(ctx, SearchArm(algorithm="raw"))
                else:
                    _, actions = restrict_prior(prior, ROOT_FLOOR)
                    bucket = classify_decision(
                        obs, retained_offers=len(actions), max_prior=float(prior.max())
                    )
                    drawer = _make_world_drawer(
                        world_model,
                        env,
                        frame,
                        env.semantic_viewer_state_hash(actor),
                        seed,
                        deadline,
                        fmt=fmt,
                        deck_belief=deck_belief,
                        hand_belief=hand_belief,
                        opponent_main=deck_by_seat[1 - actor],
                        event_log=event_log,
                        obs=obs,
                        stats=stats,
                    )
                    ctx = DecisionContext(
                        evaluator,
                        space,
                        actor,
                        prior,
                        frame.offers[: len(prior)],
                        seed,
                        deadline,
                        drawer,
                        overflow,
                        1,
                        bucket,
                    )
                    choice = flat_mirror_choice(ctx, search_arm)
                    latencies.append(perf_counter() - clock)

                offer = frame.offers[choice.action]
                event_log.record_action(obs, choice.action)
                cmd = Command(f"decomp-{revision}", frame.revision, int(offer["id"]))
                _, obs, _, ended, truncated, _ = capture.command(
                    env, cmd.to_json(), transition_only=False
                )
                check_deadline(leg_deadline)
                if truncated:
                    raise ValueError("game truncated")
                if ended:
                    break
            else:
                raise ValueError("game exceeded Command limit")

    replay = walk(read_record(record))
    for _ in replay:
        pass
    if (
        replay.stop is None
        or replay.stop.status != "complete"
        or replay.stop.winner != env.winner_index()
    ):
        raise ValueError(f"Command replay failed: {replay.stop}")
    return replay.stop.winner, perf_counter() - started, latencies


def _paired_ci(values: np.ndarray, *, seed: int = 0) -> list[float]:
    if len(values) < 2:
        val = float(values[0]) if len(values) else 0.0
        return [val, val]
    indices = np.random.default_rng(seed).integers(
        0, len(values), size=(10_000, len(values))
    )
    interval = bootstrap_mean_interval(values, indices)
    return [float(interval.lower), float(interval.upper)]


def run_search_decomp(
    *,
    out_dir: Path,
    champion: str = "tla-pure-rl-s91002",
    deal_positions: Sequence[int] = tuple(SEARCH_DECOMP_DEALS),
    world_models: Sequence[WorldModel] = SEARCH_WORLD_MODELS,
    belief_dir: Path = DEFAULT_BELIEF_DIR,
    device: Literal["mlx", "cpu"] = "mlx",
    precision: EvalPrecision = "bf16",
    checkpoint_path: Path | None = None,
    worlds_override: int | None = None,
    uniform_deck_fallback: bool = False,
) -> dict[str, Any]:
    """Run the 4-way flat32 (beta=0.02) vs raw decomposition on held-out TLA deals."""
    from manabot.backends.inference import load_evaluator

    out_dir.mkdir(parents=True, exist_ok=True)
    ckpt = checkpoint_path or ensure_checkpoint(champion)
    evaluator = load_evaluator(ckpt, precision, device=device)
    space = evaluator.policy.observation_space
    fmt = limited_format("TLA")
    pools_inp = corpus_input("TLA")
    tla_path = corpus_path("TLA")

    deck_belief: Any | None = None
    hand_belief: Any | None = None
    if "closed-hypothesizer" in world_models:
        deck_ckpt = belief_dir / "opponent-deck-hypothesizer.safetensors"
        if deck_ckpt.is_file():
            from manabot.backends.torch.deck_hypothesis import load_deck_hypothesizer

            deck_belief = LearnedDeckBelief(
                load_deck_hypothesizer(deck_ckpt, fmt, device="cpu"), fmt
            )
        elif uniform_deck_fallback:
            deck_belief = UniformDeckBelief(fmt)
        else:
            raise FileNotFoundError(
                f"Missing {deck_ckpt}. Run `prepare-beliefs` first."
            )
    if "open-hand-predictor" in world_models:
        hand_ckpt = belief_dir / "opponent-hand-predictor.safetensors"
        if hand_ckpt.is_file():
            from manabot.backends.torch.hand_prediction import load_hand_predictor

            hand_belief = LearnedHandBelief(
                load_hand_predictor(hand_ckpt, device="cpu")
            )
        else:
            raise FileNotFoundError(
                f"Missing {hand_ckpt}. Run `prepare-beliefs` first."
            )

    search_arm = (
        SEARCH_DECOMP_ARM
        if worlds_override is None
        else SearchArm(
            algorithm="flat_mirror",
            params={**SEARCH_DECOMP_ARM.params, "worlds": worlds_override},
        )
    )

    # Resumable per-(world_model, deal_position) JSONL cache.
    jsonl_path = out_dir / "search_decomp_deals.jsonl"
    done_rows: dict[tuple[str, int], dict[str, Any]] = {}
    if jsonl_path.is_file():
        for line in jsonl_path.read_text().splitlines():
            if not line.strip():
                continue
            row = json.loads(line)
            done_rows[row["world_model"], int(row["deal_index"])] = row

    # Dummy Match wrapper purely for pairing_legs() seed derivation.
    dummy_player = CheckpointPlayer(name=champion, checkpoint=CHECKPOINTS[champion])

    for wm in world_models:
        disclosure: Literal["closed", "open"] = (
            "closed" if wm == "closed-hypothesizer" else "open"
        )
        for pos in deal_positions:
            if (wm, pos) in done_rows:
                continue
            deal = held_out_deal(pos, precision)
            base_spec = held_out_pairing(
                deal, tla_path, pools_inp.sha256, arena="stage0-search-decomp"
            )
            spec = replace(
                base_spec,
                matchup=base_spec.matchup.model_copy(update={"decklists": disclosure}),
                game_seconds=1800,
            )
            match = Match(
                players=(dummy_player, dummy_player),
                config=deal,
            )
            stats = Counter[str]()
            leg_scores: list[float] = []
            latencies: list[float] = []
            elapsed_total = 0.0
            with TemporaryDirectory(prefix="stage0-decomp-") as tmp:
                for leg in pairing_legs(
                    match,
                    spec,
                    {"candidate": space.settings, "opponent": space.settings},
                ):
                    winner, elapsed, lats = _play_decomp_leg(
                        spec,
                        leg,
                        world_model=wm,
                        evaluator=evaluator,
                        space=space,
                        fmt=fmt,
                        deck_belief=deck_belief,
                        hand_belief=hand_belief,
                        record=Path(tmp) / f"leg-{leg.index}.jsonl",
                        stats=stats,
                        search_arm=search_arm,
                    )
                    cand_seat = leg.seat_players.index("candidate")
                    score = 0.5 if winner is None else float(winner == cand_seat)
                    leg_scores.append(score)
                    latencies.extend(lats)
                    elapsed_total += elapsed
            row = {
                "world_model": wm,
                "disclosure": disclosure,
                "deal_index": pos,
                "deal_seed": deal.seed,
                "leg_scores": leg_scores,
                "mean_score": float(np.mean(leg_scores)),
                "elapsed_seconds": elapsed_total,
                "mean_decision_seconds": float(np.mean(latencies))
                if latencies
                else 0.0,
                "p95_decision_seconds": float(np.percentile(latencies, 95))
                if latencies
                else 0.0,
                "stats": dict(stats),
            }
            done_rows[wm, pos] = row
            with jsonl_path.open("a") as fh:
                fh.write(json.dumps(row) + "\n")
            completed_wm = sum(1 for p in deal_positions if (wm, p) in done_rows)
            if completed_wm % 8 == 0 or completed_wm == len(deal_positions) or completed_wm == 1:
                print(
                    f"[search-decomp] {wm}: {completed_wm}/{len(deal_positions)} deals "
                    f"(last deal={pos}, score={row['mean_score']:.2f}, {elapsed_total:.1f}s)",
                    flush=True,
                )

    # Summarize per-arm scores & paired decomposition contrasts on common deals.
    summary: dict[str, Any] = {"champion": champion, "arms": {}, "contrasts": {}}
    arm_arrays: dict[str, np.ndarray] = {}
    for wm in world_models:
        rows = [done_rows[wm, pos] for pos in deal_positions if (wm, pos) in done_rows]
        scores = np.array([r["mean_score"] for r in rows], dtype=np.float64)
        arm_arrays[wm] = scores
        summary["arms"][wm] = {
            "deals": len(rows),
            "games": len(rows) * 4,
            "win_rate": float(scores.mean()) if len(scores) else None,
            "ci95": _paired_ci(scores, seed=101) if len(scores) else None,
            "mean_decision_seconds": float(
                np.mean([r["mean_decision_seconds"] for r in rows])
            )
            if rows
            else None,
            "p95_decision_seconds": float(
                np.mean([r["p95_decision_seconds"] for r in rows])
            )
            if rows
            else None,
            "stats": dict(sum((Counter(r["stats"]) for r in rows), Counter())),
        }

    contrast_pairs = (
        ("decklist_in_search", "open-uniform", "closed-hypothesizer"),
        ("learned_hand_belief", "open-hand-predictor", "open-uniform"),
        ("remaining_hand_headroom", "oracle-hand", "open-hand-predictor"),
        ("total_hidden_hand_gap", "oracle-hand", "open-uniform"),
        ("total_info_gap_oracle_minus_closed", "oracle-hand", "closed-hypothesizer"),
    )
    for label, right, left in contrast_pairs:
        if (
            right in arm_arrays
            and left in arm_arrays
            and len(arm_arrays[right]) == len(arm_arrays[left])
        ):
            diff = arm_arrays[right] - arm_arrays[left]
            summary["contrasts"][label] = {
                "deals": len(diff),
                "delta": float(diff.mean()),
                "ci95": _paired_ci(diff, seed=202),
            }

    # Raw open-vs-closed disclosure confound control on the same deals:
    # checks whether `decklists="open"` alone shifts raw policy win rate.
    raw_disclosure_rows: list[float] = []
    raw_games_open: list[PolicyGame] = []
    raw_games_closed: list[PolicyGame] = []
    raw_seeds: list[int] = []
    for pos in deal_positions:
        deal = held_out_deal(pos, precision)
        base_spec = held_out_pairing(
            deal, tla_path, pools_inp.sha256, arena="stage0-raw-disclosure"
        )
        d0, d1 = base_spec.matchup.lists
        for leg_i, (p0, p1) in enumerate(((d0, d1), (d1, d0))):
            raw_games_open.append(
                PolicyGame(
                    setup=managym.GameSetup(
                        (p0.player(), p1.player()), decklists="open"
                    ),
                    seed=deal.seed * 4 + leg_i,
                )
            )
            raw_games_closed.append(
                PolicyGame(
                    setup=managym.GameSetup(
                        (p0.player(), p1.player()), decklists="closed"
                    ),
                    seed=deal.seed * 4 + leg_i,
                )
            )
            raw_seeds.append(deal.seed * 8 + leg_i)
    # Score open vs closed raw policy win-rate shift against identical seeds
    # (seat 0 outcome consistency between open and closed disclosures).
    out_open = play_policy_games(
        space,
        raw_games_open,
        raw_seeds,
        evaluator.prepare,
        evaluator.forward,
        lambda _v, _w: None,
        max_steps=2000,
        censor_game_errors=True,
    )
    out_closed = play_policy_games(
        space,
        raw_games_closed,
        raw_seeds,
        evaluator.prepare,
        evaluator.forward,
        lambda _v, _w: None,
        max_steps=2000,
        censor_game_errors=True,
    )
    agree = 0
    total_raw = 0
    for o_op, o_cl in zip(out_open, out_closed, strict=True):
        if o_op.failure is None and o_cl.failure is None:
            total_raw += 1
            agree += int(o_op.winner == o_cl.winner)
            s_op = 0.5 if o_op.winner is None else float(o_op.winner == 0)
            s_cl = 0.5 if o_cl.winner is None else float(o_cl.winner == 0)
            raw_disclosure_rows.append(s_op - s_cl)
    summary["raw_open_vs_closed_control"] = {
        "games": total_raw,
        "identical_winner_rate": agree / max(total_raw, 1),
        "seat0_score_delta_mean": float(np.mean(raw_disclosure_rows))
        if raw_disclosure_rows
        else None,
    }

    atomic_json(out_dir / "search_decomp.json", summary)
    return summary


# ---------------------------------------------------------------------------
# Gate 4: Non-native-v4 External Anchors (91-Position Tactics + Forge AI)
# ---------------------------------------------------------------------------


def run_anchors(
    *,
    out_dir: Path,
    tactics_policies: Sequence[str] = TACTICS_POLICIES,
    tactics_backend: Literal["mlx", "torch"] = "mlx",
    forge_pairs: int = FORGE_PAIRS,
    run_forge: bool = True,
    max_tactics_positions: int | None = None,
) -> dict[str, Any]:
    """Score 91-position TLA tactics suite and refresh local Forge AI."""
    from manabot.tactics.admission import SUITE_ROOT, load_suite
    from manabot.tactics.matrix import MatrixEntry, score_matrix, write_matrix

    out_dir.mkdir(parents=True, exist_ok=True)
    suite = load_suite(SUITE_ROOT, subset="tla")
    if max_tactics_positions is not None:
        suite = replace(suite, positions=suite.positions[:max_tactics_positions])

    entries: list[MatrixEntry] = [
        MatrixEntry(label="random", solver="random", group="baseline"),
        MatrixEntry(label="heuristic", solver="heuristic", group="baseline"),
    ]
    for name in tactics_policies:
        entries.append(
            MatrixEntry(
                label=name,
                solver=ensure_checkpoint(name),
                group="checkpoint",
            )
        )

    matrix = score_matrix(suite, entries, workers=1, backend=tactics_backend)
    write_matrix(out_dir / "tactics_matrix", matrix)
    tactics_summary = {
        "suite_identity": matrix.suite_identity,
        "positions": len(suite.positions),
        "backend": tactics_backend,
        "rows": [
            {
                "label": row.label,
                "overall_rate": row.score.overall.rate if row.score.overall else None,
                "overall_solved": row.score.overall.solved if row.score.overall else 0,
                "overall_trials": row.score.overall.trials if row.score.overall else 0,
                "failures": len(row.score.failures),
                "categories": {
                    cat: {"solved": agg.solved, "trials": agg.trials, "rate": agg.rate}
                    for cat, agg in row.score.categories.items()
                },
            }
            for row in matrix.rows
        ],
    }

    forge_summary: dict[str, Any] = {"available": False, "runs": {}}
    if run_forge:
        from manabot.eval.forge.decks import ScheduledPair, trophy_main_decks
        from manabot.eval.forge.run import TROPHY_CORPORA, play_forge
        from manabot.eval.forge.seats import EvaluationSeat, checkpoint_seat
        from manabot.eval.forge.setup import launch_files

        try:
            launch_files()
            forge_summary["available"] = True
        except RuntimeError as exc:
            forge_summary["reason"] = str(exc)

        if forge_summary["available"]:
            forge_dir = out_dir / "forge"
            forge_dir.mkdir(parents=True, exist_ok=True)
            arms: list[tuple[str, str, str | None]] = [
                ("tla-heuristic", "tla-trophies", None),
                ("tla-geo-fast-u2500", "tla-trophies", "geo-fast-u2500"),
                ("tla-pure-rl-s91002", "tla-trophies", "tla-pure-rl-s91002"),
                ("fdn-geo-fast-u2500", "fdn-trophies", "geo-fast-u2500"),
            ]
            for arm_name, deck_suite, ckpt_name in arms:
                decks, screening = trophy_main_decks(
                    forge_pairs, FORGE_SEED, corpus=TROPHY_CORPORA[deck_suite]
                )
                pairs = [
                    ScheduledPair(deck_id, FORGE_SEED + idx, deck_cards)
                    for idx, (deck_id, deck_cards) in enumerate(decks.items())
                ]
                if ckpt_name is None:
                    seat = EvaluationSeat(decklists="closed")
                else:
                    seat = checkpoint_seat(
                        ensure_checkpoint(ckpt_name),
                        deterministic=False,
                        decklists="closed",
                        precision="bf16",
                    )
                seat.warm(next(pairs[0].games()), control=False)
                res = play_forge(
                    pairs,
                    forge_dir / f"{arm_name}.log",
                    seat,
                    game_seconds=600,
                )
                res["screening"] = screening
                atomic_json(forge_dir / f"{arm_name}.json", res)
                forge_summary["runs"][arm_name] = {
                    "deck_suite": deck_suite,
                    "pairs": res["pairs"],
                    "win_rate": res["win_rate"],
                    "paired_deal_95_ci": res["paired_deal_95_ci"],
                    "zero_fallback_win_rate": res["zero_fallback_win_rate"],
                    "fallback_rate": res["fallback_rate"],
                    "translation_errors": res["translation_errors"],
                }

    payload = {"tactics": tactics_summary, "forge": forge_summary}
    atomic_json(out_dir / "anchors.json", payload)
    return payload


# ---------------------------------------------------------------------------
# Summary & Etude Report
# ---------------------------------------------------------------------------


def summarize_gate1(source: str | Path) -> dict[str, Any]:
    """Aggregate Gate 1 Etude tournament results with paired whole-deal 95% CIs."""
    import duckdb

    base = Path(str(source).removeprefix("file://")) / "stage0_m4_gates"
    con = duckdb.connect()
    rows_out: dict[str, Any] = {}
    tournaments = [
        *(
            f"stage0-{pop.lower()}-{suffix}-agents-v1"
            for pop in UNSEEN_POPULATIONS
            for suffix in ("geo-fast-native", "flat-9set-native", "geo-vs-flat")
        ),
        *(
            f"stage0-standard-{suffix}-agents-v1"
            for suffix in ("geo-fast-native", "flat-9set-native", "geo-vs-flat")
        ),
    ]
    for name in tournaments:
        run_dirs = sorted(
            d for d in base.iterdir() if d.is_dir() and d.name.startswith(f"{name}-")
        )
        if not run_dirs:
            continue
        plays_files = [
            str(pf) for rd in run_dirs for pf in sorted(rd.glob("blocks/*/plays.parquet"))
        ]
        failed_matches = 0
        errors: Counter[str] = Counter()
        for rd in run_dirs:
            for bf in sorted(rd.glob("blocks/*/block.json")):
                blk = json.loads(bf.read_text())
                for m in blk.get("matches", ()):
                    err = m.get("error")
                    if err:
                        failed_matches += 1
                        errors[str(err).splitlines()[0]] += 1
        by_match: dict[str, list[float]] = defaultdict(list)
        invalid_games = 0
        if plays_files:
            for match_id, score, valid in con.execute(
                "SELECT match, score, valid FROM read_parquet(?) WHERE seat = 0",
                [plays_files],
            ).fetchall():
                if valid:
                    by_match[str(match_id)].append(float(score))
                else:
                    invalid_games += 1
        complete = [
            float(np.mean(scores)) for scores in by_match.values() if len(scores) == 4
        ]
        arr = np.asarray(complete, dtype=np.float64)
        rows_out[name] = {
            "run_ids": [rd.name for rd in run_dirs],
            "scheduled_deals": 32,
            "complete_deals": len(complete),
            "failed_matches": failed_matches,
            "invalid_games": invalid_games,
            "games": len(complete) * 4,
            "win_rate": float(arr.mean()) if len(arr) else None,
            "ci95": _paired_ci(arr, seed=303) if len(arr) else None,
            "errors": dict(errors),
        }
    return rows_out


def report() -> Report:
    return Report(
        title="Stage 0: zero-shot transfer, one-card-swap deck oracle, and where search lift comes from",
        summary=(
            "Exploratory $0 M4 Max audit. 9-set champions transfer zero-shot to unseen "
            "Limited (66-67% macro vs native-v4) and deduplicated Standard (~66%). A "
            "32-game one-card-swap oracle is noise (split-half rho +0.04), so it cannot "
            "gate Card-JEPA. Closed-deck flat32 search with the deck hypothesizer gets "
            "63.3% vs raw against 64.8% with the oracle hand; the learned hand predictor "
            "hurts search. Neural policies beat local Forge (59-65%); 9-set generalists "
            "trail the heuristic on TLA tactics."
        ),
        tier="experiment",
        verdict="inconclusive",
        tags=(
            "stage0",
            "zero-shot",
            "standard",
            "deck-oracle",
            "search-decomposition",
            "beliefs",
            "tactics",
            "forge",
        ),
        revisit=(
            "Standard coverage PRs #1160/#1163/#1164 merged",
            "NameScope defect 80651a or MSH defect 4aa838 fixed",
            "swap oracle reaches split-half rho >= 0.5",
            "calibrated OpponentHandPredictor or cross-set deck belief",
        ),
        body=markdown_file("reports/stage0_m4_gates.md"),
    )


# ---------------------------------------------------------------------------
# Fast local smoke & CLI
# ---------------------------------------------------------------------------


def run_smoke(out_dir: Path) -> None:
    """Fast $0 CPU/local smoke verifying every gate's data & execution pipeline."""
    t0 = perf_counter()
    std = run_standard_audit(out_dir=out_dir, deals=2, use_heuristic_only=True)
    print(
        f"[smoke 1/4] standard-audit ok: playable={std['leakage']['playable_at_head']['total_decks']}/"
        f"{std['leakage']['all_sample']['total_decks']}, "
        f"components={std['leakage']['playable_at_head']['components']}, "
        f"max_offers={std['distribution_512']['max_offers']}",
        flush=True,
    )

    swaps = run_swap_oracle(
        out_dir=out_dir,
        quotas={"TLA": (2, 1, 1), "FDN": (2, 1, 1), "DFT": (2, 1, 1)},
        opponents_per_swap=2,
        use_heuristic_smoke=True,
    )
    print(
        f"[smoke 2/4] swap-oracle ok: swaps={swaps['n_swaps']}, games={swaps['total_games']}, "
        f"failures={swaps['failures']}",
        flush=True,
    )

    # Verify Gate 3 belief-fitting pipeline on 4 closed games / 2 steps (CPU).
    beliefs = prepare_tla_beliefs(
        out_dir=out_dir / "beliefs",
        deck_games=4,
        deck_steps=2,
        hand_games=4,
        hand_steps=2,
        device="cpu",
    )
    print(
        f"[smoke 3/4] prepare-beliefs ok: deck_nll={beliefs['deck_nll_8reveals']['hypothesizer']:.3f}, "
        f"hand_roots={beliefs['hand_nll_held_out']['roots']}",
        flush=True,
    )

    # Verify Gate 4 tactics baseline loading on 2 positions.
    anchors = run_anchors(
        out_dir=out_dir,
        tactics_policies=(),
        tactics_backend="torch",
        run_forge=False,
        max_tactics_positions=2,
    )
    print(
        f"[smoke 4/4] tactics ok: positions={anchors['tactics']['positions']}, "
        f"rows={len(anchors['tactics']['rows'])}, elapsed={perf_counter() - t0:.1f}s",
        flush=True,
    )


def main(argv: Sequence[str] | None = None) -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)

    p_std = sub.add_parser("standard-audit")
    p_std.add_argument("--out", type=Path, default=DEFAULT_RUN_DIR)
    p_std.add_argument("--deals", type=int, default=STANDARD_AUDIT_DEALS_COUNT)
    p_std.add_argument("--device", choices=["mlx", "cpu"], default="mlx")

    p_swap = sub.add_parser("swap-oracle")
    p_swap.add_argument("--out", type=Path, default=DEFAULT_RUN_DIR)
    p_swap.add_argument("--opponents", type=int, default=SWAP_OPPONENTS)
    p_swap.add_argument("--streams", type=int, default=64)
    p_swap.add_argument("--device", choices=["mlx", "cpu"], default="mlx")

    p_bel = sub.add_parser("prepare-beliefs")
    p_bel.add_argument("--out", type=Path, default=DEFAULT_BELIEF_DIR)
    p_bel.add_argument("--deck-games", type=int, default=2400)
    p_bel.add_argument("--deck-steps", type=int, default=3000)
    p_bel.add_argument("--hand-games", type=int, default=1200)
    p_bel.add_argument("--hand-steps", type=int, default=2000)
    p_bel.add_argument("--device", default="mps")

    p_dec = sub.add_parser("search-decomp")
    p_dec.add_argument("--out", type=Path, default=DEFAULT_RUN_DIR)
    p_dec.add_argument(
        "--champion",
        choices=tuple(CHECKPOINTS),
        default="tla-pure-rl-s91002",
    )
    p_dec.add_argument("--deals", type=int, default=len(SEARCH_DECOMP_DEALS))
    p_dec.add_argument("--belief-dir", type=Path, default=DEFAULT_BELIEF_DIR)
    p_dec.add_argument("--device", choices=["mlx", "cpu"], default="mlx")
    p_dec.add_argument("--worlds", type=int, default=None)

    p_anc = sub.add_parser("anchors")
    p_anc.add_argument("--out", type=Path, default=DEFAULT_RUN_DIR)
    p_anc.add_argument("--tactics-backend", choices=["mlx", "torch"], default="mlx")
    p_anc.add_argument("--forge-pairs", type=int, default=FORGE_PAIRS)
    p_anc.add_argument("--skip-forge", action="store_true")

    p_sum = sub.add_parser("summarize")
    p_sum.add_argument("--source", default=R2_JOBS_ROOT)
    p_sum.add_argument("--out", type=Path, default=DEFAULT_RUN_DIR)

    p_smk = sub.add_parser("smoke")
    p_smk.add_argument("--out", type=Path, default=DEFAULT_RUN_DIR / "smoke")

    args = parser.parse_args(argv)
    if args.command == "standard-audit":
        res = run_standard_audit(out_dir=args.out, deals=args.deals, device=args.device)
        print(json.dumps(res, indent=2))
    elif args.command == "swap-oracle":
        res = run_swap_oracle(
            out_dir=args.out,
            opponents_per_swap=args.opponents,
            streams=args.streams,
            device=args.device,
        )
        print(json.dumps({k: v for k, v in res.items() if k != "swaps"}, indent=2))
    elif args.command == "prepare-beliefs":
        res = prepare_tla_beliefs(
            out_dir=args.out,
            deck_games=args.deck_games,
            deck_steps=args.deck_steps,
            hand_games=args.hand_games,
            hand_steps=args.hand_steps,
            device=args.device,
        )
        print(json.dumps(res, indent=2))
    elif args.command == "search-decomp":
        deals = tuple(SEARCH_DECOMP_DEALS)[: args.deals]
        res = run_search_decomp(
            out_dir=args.out,
            champion=args.champion,
            deal_positions=deals,
            belief_dir=args.belief_dir,
            device=args.device,
            worlds_override=args.worlds,
        )
        print(json.dumps(res, indent=2))
    elif args.command == "anchors":
        res = run_anchors(
            out_dir=args.out,
            tactics_backend=args.tactics_backend,
            forge_pairs=args.forge_pairs,
            run_forge=not args.skip_forge,
        )
        print(json.dumps(res, indent=2))
    elif args.command == "summarize":
        res = summarize_gate1(args.source)
        atomic_json(args.out / "gate1_summary.json", res)
        print(json.dumps(res, indent=2))
    elif args.command == "smoke":
        run_smoke(args.out)


if __name__ == "__main__":
    main()
