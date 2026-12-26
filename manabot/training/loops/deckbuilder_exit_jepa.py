"""Stage 2.1 matched-compute standalone 40-card Limited deckbuilding loop.

Supports the three matched-compute arms on frozen 9-set RL champion `geo-fast u2500`:
1. `exit-winrate` (Arm 1 — ZERO human decklists):
   3-generation in-pool evolutionary / local swap search over legal 40-card builds
   scored by CRN paired games against pool siblings + self-play EliteDeckBuffer,
   distilled into `TwoStageCardSetModel` + `V_deck` (MSE + pairwise ranking) with
   exact `5!` WUBRG symmetry.
2. `exit-jepa` (Arm 2 — ZERO human decklists):
   Identical zero-human-data ExIt loop as Arm 1, PLUS matchup-conditioned
   Deck-to-Board JEPA:
   `predictor(z_deck_viewer, z_deck_opp, turn_t) -> stop_grad(EMA_BoardEncoder(game_state_t))`
   sampled across real arena games at turns `T4, T6, T8` (`perm_id = 0`).
3. `bc-exit` (Arm 3 — Disjoint 5-set Control):
   Phase 1: `5!` WUBRG-augmented behavioral cloning strictly on the disjoint 5
   training sets (`FIN, SPM, SOS, HOB, TMT`), exporting `bc-kickstart-builder.safetensors`.
   Phase 2: identical self-play ExIt / in-pool search refinement under frozen
   `geo-fast u2500` for the remainder of the matched active GPU clock.

Internal module (off `PUBLIC_MODULES`, zero changes to published `SelfPlay`).
"""

from __future__ import annotations

from collections import deque
from collections.abc import Mapping, Sequence
from contextlib import nullcontext
from dataclasses import dataclass
import json
from math import cos, pi
from pathlib import Path
from time import perf_counter
from typing import Any, Literal

from etude.stopping import Stopped
from etude.train.tracking import TrainingRun
import numpy as np
from pydantic import Field
import torch
from torch import Tensor
from torch.nn import functional as F

from manabot.backends.torch import runtime
from manabot.backends.torch.arrays import from_numpy, on_device, to_numpy
from manabot.backends.torch.checkpoint import load_policy, seed as seed_torch
from manabot.backends.torch.policy import BoardEncoder, Inference, Policy
from manabot.backends.torch.precision import forward_precision
from manabot.backends.torch.two_stage_deck_builder import (
    JEPA_TURNS,
    CardRulesEncoder,
    TwoStageCardSetModel,
    TwoStageDeckBuilderConfig,
    WubrgCardBatch,
    deck_to_board_jepa_loss,
    encode_packed_decks,
    pack_deck_specs,
    rollout_two_stage_builds,
    save_two_stage_builder,
    two_stage_distillation_loss,
    v_deck_loss,
)
from manabot.env.decision_settings import DecisionSettings
from manabot.infra.files import atomic_json
from manabot.infra.identity import StrictModel
from manabot.policy.config import PolicyConfig
from manabot.policy.rows import PolicySpace, step_buffers
from manabot.pools import Pool, Population
from manabot.training.deck_build_env import (
    NUM_WUBRG_PERMS,
    WUBRG_BASICS,
    DeckSpec,
    EliteDeckBuffer,
    PoolBuildInfo,
    TwoStageLimitedBuildBatch,
    crossover_decks,
    deck_diagnostics,
    deck_spec_from_human_build,
    deck_spec_to_deck,
    mutate_mana_and_curve,
    mutate_sparse_basics,
    mutate_spell_swap,
    random_exploratory_deck,
)
from manabot.training.learning import Precision, recommended_training_precision
from manabot.training.loops.self_play import Counts, clocks, resource_metrics
import managym

SprintArm = Literal["exit-winrate", "exit-jepa", "bc-exit"]
_JEPA_TURN_TO_BUCKET = {t: i for i, t in enumerate(JEPA_TURNS)}


class DeckbuilderSprintConfig(StrictModel):
    """Complete settings for one Stage 2.1 matched-compute deckbuilder run."""

    arm: SprintArm
    policy: PolicyConfig
    builder: TwoStageDeckBuilderConfig = Field(
        default_factory=TwoStageDeckBuilderConfig
    )
    device: Literal["cpu", "mps", "cuda"] = "cuda"
    precision: Precision | None = None
    active_seconds: float = Field(default=14_400.0, gt=0.0)
    max_cycles: int = Field(default=10_000, ge=1)
    checkpoint_every_seconds: float = Field(default=3600.0, gt=0.0)

    # In-pool evolutionary search parameters
    pools_per_cycle: int = Field(default=4, ge=1)
    arena_streams: int = Field(default=128, ge=2)
    arena_threads: int = Field(default=2, ge=1)
    arena_max_steps: int = Field(default=4000, ge=40)
    elite_capacity_per_set: int = Field(default=128, ge=4)
    prescreen_mutations: int = Field(default=8, ge=1)

    # Optimization & replay parameters
    builder_lr: float = Field(default=3e-4, gt=0.0)
    encoder_lr: float = Field(default=3e-5, gt=0.0)
    refine_builder_lr: float = Field(default=1e-4, gt=0.0)
    refine_encoder_lr: float = Field(default=1.5e-5, gt=0.0)
    max_grad_norm: float = Field(default=1.0, gt=0.0)
    distill_steps_per_cycle: int = Field(default=4, ge=1)
    distill_batch_size: int = Field(default=16, ge=2)
    distill_prefixes: int = Field(default=4, ge=1)
    v_deck_steps_per_cycle: int = Field(default=4, ge=1)
    v_deck_batch_size: int = Field(default=64, ge=4)
    jepa_steps_per_cycle: int = Field(default=4, ge=0)
    jepa_batch_size: int = Field(default=128, ge=4)
    winner_replay_capacity: int = Field(default=256, ge=8)
    scored_replay_capacity: int = Field(default=1024, ge=16)

    # Arm 3 (bc-exit) Phase-1 human BC kickstart parameters (disjoint 5 sets only)
    bc_steps: int = Field(default=4000, ge=0)
    bc_batch_size: int = Field(default=32, ge=2)
    bc_prefixes: int = Field(default=4, ge=1)
    bc_seed_elites_per_set: int = Field(default=16, ge=1)

    @property
    def resolved_precision(self) -> Precision:
        if self.precision is not None:
            return self.precision
        return recommended_training_precision(self.device, self.policy)

    @property
    def jepa_active(self) -> bool:
        return self.arm == "exit-jepa" and self.builder.jepa_enabled


def _eval_precision_for(
    precision: Precision, device: str
) -> Literal["float32", "bf16"]:
    if precision == "bf16" and device in ("cuda", "mps"):
        return "bf16"
    return "float32"


def _deck_to_synthetic_pool_spec(
    deck_obj: managym.Deck,
) -> tuple[PoolBuildInfo, DeckSpec]:
    """Represent any standalone `managym.Deck` (e.g. elite opponent) for `z_deck` JEPA encoding."""
    basics_map = {name: i for i, name in enumerate(WUBRG_BASICS)}
    nb_cards: dict[str, int] = {}
    bas = [0, 0, 0, 0, 0]
    for name, cnt in deck_obj.main.items():
        if name in basics_map:
            bas[basics_map[name]] += int(cnt)
        elif cnt > 0:
            nb_cards[name] = int(cnt)
    info = PoolBuildInfo.from_pool(nb_cards, pool_id="elite-opp")
    spec = DeckSpec(
        nonbasic_counts=info.nonbasic_caps,
        basic_counts=(bas[0], bas[1], bas[2], bas[3], bas[4]),
    )
    return info, spec


# ---------------------------------------------------------------------------
# Deterministic / stochastic two-stage deck builder helper (eval & inference)


@torch.no_grad()
def build_two_stage_decks_for_pools(
    builder: TwoStageCardSetModel,
    card_encoder: CardRulesEncoder,
    pools: Sequence[Pool | managym.CardPool | Mapping[str, int] | PoolBuildInfo],
    *,
    device: str | torch.device = "cpu",
    batch_size: int = 32,
    greedy: bool = True,
    temperature: float = 1.0,
    seed: int = 0,
) -> tuple[list[DeckSpec], list[managym.Deck]]:
    """Build exact 40-card legal Limited decks via Stage 1 + Stage 2."""
    dev = torch.device(device)
    was_b = builder.training
    was_e = card_encoder.training
    builder.eval()
    card_encoder.eval()
    gen = torch.Generator(device=dev)
    gen.manual_seed(seed)

    all_specs: list[DeckSpec] = []
    all_decks: list[managym.Deck] = []
    try:
        for start in range(0, len(pools), batch_size):
            chunk = pools[start : start + batch_size]
            batch = TwoStageLimitedBuildBatch.from_pools(
                chunk,
                min_nonbasics=builder.config.min_nonbasics,
                max_nonbasics=builder.config.max_nonbasics,
                target_deck_size=builder.config.target_deck_size,
            )
            unique_vecs = card_encoder.encode_definitions(
                batch.unique_def_ids, perm_id=0
            )
            specs, decks = rollout_two_stage_builds(
                builder,
                unique_vecs,
                batch,
                temperature=temperature,
                greedy=greedy,
                generator=gen,
                verify=True,
            )
            all_specs.extend(specs)
            all_decks.extend(decks)
    finally:
        if was_b:
            builder.train()
        if was_e:
            card_encoder.train()
    return all_specs, all_decks


@torch.no_grad()
def score_decks_with_v_deck(
    builder: TwoStageCardSetModel,
    card_encoder: CardRulesEncoder,
    pairs: Sequence[tuple[PoolBuildInfo, DeckSpec]],
    *,
    batch_size: int = 64,
) -> np.ndarray:
    """Compute scalar `V_deck` predictions `[N]` for arbitrary `(PoolBuildInfo, DeckSpec)` pairs."""
    if not pairs:
        return np.zeros(0, dtype=np.float32)
    was_b = builder.training
    was_e = card_encoder.training
    builder.eval()
    card_encoder.eval()
    out: list[np.ndarray] = []
    try:
        for start in range(0, len(pairs), batch_size):
            chunk = pairs[start : start + batch_size]
            packed = pack_deck_specs(chunk)
            u_vecs = card_encoder.encode_definitions(packed.unique_def_ids, perm_id=0)
            _, v = encode_packed_decks(builder, u_vecs, packed)
            out.append(to_numpy(v))
    finally:
        if was_b:
            builder.train()
        if was_e:
            card_encoder.train()
    return np.concatenate(out, axis=0)


# ---------------------------------------------------------------------------
# Fast CRN arena with zero-overhead T4/T6/T8 BoardEncoder JEPA target capture


@dataclass
class JepaCaptureBatch:
    """Captured `(viewer_deck_idx, opp_deck_idx, turn_bucket, target_board)` samples."""

    deck_pairs: list[tuple[PoolBuildInfo, DeckSpec]]
    viewer_deck_idx: np.ndarray  # int64 [N]
    opp_deck_idx: np.ndarray  # int64 [N]
    turn_buckets: np.ndarray  # int64 [N] in {0, 1, 2}
    target_boards: Tensor  # float32 [N, 2*pilot_width] on CPU


@torch.no_grad()
def _play_crn_games(
    pilot: Policy,
    matchups: Sequence[tuple[managym.Deck, managym.Deck, int, int, int]],
    *,
    space: PolicySpace,
    device: str,
    precision: Precision,
    num_slots: int,
    threads: int,
    max_steps: int,
    rng: np.random.Generator,
    capture_jepa: bool = False,
) -> tuple[
    np.ndarray,
    dict[str, float],
    tuple[list[int], list[int], list[int], list[Tensor]],
]:
    """Play CRN matchups `(deck0, deck1, seed, deck0_id, deck1_id)` under frozen `pilot`.

    Returns:
    - `seat0_outcomes`: float32 `[len(matchups)]` in `{-1, 0, +1}`
    - `stats`: arena game/decision/cap/error counters
    - `jepa_raw`: `(viewer_ids, opp_ids, turn_buckets, board_tensors)` when `capture_jepa=True`
    """
    n_games = len(matchups)
    outcomes = np.zeros(n_games, dtype=np.float32)
    j_viewer: list[int] = []
    j_opp: list[int] = []
    j_turn: list[int] = []
    j_board: list[Tensor] = []
    if n_games == 0:
        return (
            outcomes,
            {"arena/games": 0.0, "arena/decisions": 0.0},
            (
                j_viewer,
                j_opp,
                j_turn,
                j_board,
            ),
        )

    pilot.eval()
    eval_prec = _eval_precision_for(precision, device)
    dev = torch.device(device)
    torch_gen = torch.Generator(device=dev)
    torch_gen.manual_seed(int(rng.integers(1, 2**31 - 1)))

    slots = min(max(1, num_slots), n_games)
    vec = managym.VectorEnv(
        num_envs=slots,
        seed=int(rng.integers(1, 2**31 - 1)),
        skip_trivial=True,
        threads=threads,
    )
    buffers = step_buffers(slots)
    vec.set_step_outcomes(buffers)

    next_game = 0
    slot_game_idx: list[int | None] = [None] * slots
    slot_steps = np.zeros(slots, dtype=np.int32)
    # Track which JEPA turns `{0, 1, 2}` have already been captured in each live slot.
    slot_jepa_seen = np.zeros((slots, len(JEPA_TURNS)), dtype=bool)

    completed = 0
    decisions = 0
    capped = 0
    errored = 0

    def _setup(idx: int) -> managym.GameSetup:
        d0, d1, _, _, _ = matchups[idx]
        return managym.GameSetup([d0.player(), d1.player()], decklists="closed")

    init_setups: list[managym.GameSetup] = []
    init_seeds: list[int] = []
    for s in range(slots):
        g_idx = next_game
        next_game += 1
        slot_game_idx[s] = g_idx
        init_setups.append(_setup(g_idx))
        init_seeds.append(matchups[g_idx][2])
    vec.reset_each_into_buffers(init_setups, seeds=init_seeds, isolated=True)

    inference = Inference(pilot, compiled=False)
    pilot_width = pilot.config.width
    try:
        while any(g is not None for g in slot_game_idx):
            while True:
                refills: list[managym.SlotLoad] = []
                winners = vec.winner_indices()
                infos = vec.get_last_info()
                for s in range(slots):
                    g_idx = slot_game_idx[s]
                    if g_idx is None:
                        continue
                    err = bool(infos[s].get("game_error"))
                    term = bool(buffers["terminated"][s]) or bool(
                        buffers["truncated"][s]
                    )
                    over = slot_steps[s] >= max_steps
                    if err or term or over:
                        completed += 1
                        if err:
                            errored += 1
                            outcomes[g_idx] = 0.0
                        elif over and not term:
                            capped += 1
                            outcomes[g_idx] = 0.0
                        else:
                            w = int(winners[s])
                            outcomes[g_idx] = (
                                1.0 if w == 0 else (-1.0 if w == 1 else 0.0)
                            )
                        slot_steps[s] = 0
                        slot_jepa_seen[s] = False
                        if next_game < n_games:
                            nxt = next_game
                            next_game += 1
                            slot_game_idx[s] = nxt
                            refills.append(
                                managym.SlotLoad.fresh(
                                    s, _setup(nxt), seed=matchups[nxt][2]
                                )
                            )
                        else:
                            slot_game_idx[s] = None
                if not refills:
                    break
                vec.load_slots_into_buffers(refills, isolated=True)

            live = [s for s, g in enumerate(slot_game_idx) if g is not None]
            if not live:
                break
            mask = [g is not None for g in slot_game_idx]
            rows, failures = space.read_slots(vec, mask, space.settings.action_overflow)
            if failures:
                for bad_s in failures:
                    g_idx = slot_game_idx[bad_s]
                    if g_idx is not None:
                        completed += 1
                        errored += 1
                        outcomes[g_idx] = 0.0
                        slot_game_idx[bad_s] = None
                        slot_steps[bad_s] = 0
                        slot_jepa_seen[bad_s] = False
                live = [s for s in live if s not in failures]
                if not live:
                    continue
                live_set = set(live)
                mask = [s in live_set for s in range(slots)]
                rows, _ = space.read_slots(vec, mask, space.settings.action_overflow)

            decisions += len(live)

            # Identify which live rows hit an uncaptured JEPA turn (T4, T6, T8).
            capture_hits: list[
                tuple[int, int, int, int]
            ] = []  # (row_idx, slot, bucket, viewer)
            if capture_jepa:
                for r_idx, s in enumerate(live):
                    row = rows.inputs[r_idx]
                    t_num = int(row.turn_number)
                    bucket = _JEPA_TURN_TO_BUCKET.get(t_num)
                    if bucket is not None and not slot_jepa_seen[s, bucket]:
                        slot_jepa_seen[s, bucket] = True
                        capture_hits.append((r_idx, s, bucket, int(row.viewer)))

            prepared = on_device(pilot.prepare(rows, inference=True), dev)
            with forward_precision(eval_prec, dev):
                if capture_hits:
                    programs = pilot.encode_programs(prepared.programs, inference)
                    encoded = pilot.encode_batch(
                        prepared.graph, programs, max(prepared.graph.node_lengths)
                    )
                    logits_flat, _ = pilot._readout(prepared.graph, encoded)
                    scores = logits_flat.new_zeros(prepared.legal.numel()).index_copy(
                        0, prepared.offer_slots, logits_flat
                    )
                    logits = scores.view_as(prepared.legal)
                    board_pooled = F.layer_norm(
                        BoardEncoder.pool_nodes(prepared.graph, encoded.nodes.float()),
                        (pilot_width,),
                    )
                    viewer_node = F.layer_norm(
                        encoded.nodes[prepared.graph.viewer_players].float(),
                        (pilot_width,),
                    )
                    for r_idx, s, bucket, viewer in capture_hits:
                        g_idx = slot_game_idx[s]
                        assert g_idx is not None
                        _, _, _, d0_id, d1_id = matchups[g_idx]
                        v_id, o_id = (d0_id, d1_id) if viewer == 0 else (d1_id, d0_id)
                        if v_id >= 0 and o_id >= 0:
                            j_viewer.append(v_id)
                            j_opp.append(o_id)
                            j_turn.append(bucket)
                            j_board.append(
                                torch.cat(
                                    (board_pooled[r_idx], viewer_node[r_idx]), dim=-1
                                )
                                .detach()
                                .cpu()
                            )
                else:
                    logits, _ = inference.forward_distribution(prepared)

            logits = logits.float().masked_fill(~prepared.legal, -torch.inf)
            probs = torch.softmax(logits, dim=-1)
            chosen = to_numpy(
                torch.multinomial(probs, num_samples=1, generator=torch_gen).squeeze(-1)
            )
            actions = [0] * slots
            active_step = [False] * slots
            for idx, s in enumerate(live):
                actions[s] = int(chosen[idx])
                active_step[s] = True
                slot_steps[s] += 1
            vec.step_isolated_into_buffers(actions, active_step)
    finally:
        inference.close()

    return (
        outcomes,
        {
            "arena/games": float(completed),
            "arena/decisions": float(decisions),
            "arena/capped": float(capped),
            "arena/errored": float(errored),
        },
        (j_viewer, j_opp, j_turn, j_board),
    )


# ---------------------------------------------------------------------------
# 3-Generation In-Pool Evolutionary / Local Swap Search (ZERO human decklists)


@dataclass
class _PoolSearchResult:
    population: Population
    pool_info: PoolBuildInfo
    winner_spec: DeckSpec
    winner_deck: managym.Deck
    winner_score: float
    policy_greedy_score: float
    mean_score: float
    scored_specs: list[tuple[DeckSpec, float]]


def _prescreen_with_v_deck(
    builder: TwoStageCardSetModel,
    card_encoder: CardRulesEncoder,
    pool_info: PoolBuildInfo,
    candidates: Sequence[DeckSpec],
    *,
    pick_top: int = 1,
) -> list[DeckSpec]:
    if len(candidates) <= pick_top:
        return list(candidates)
    scores = score_decks_with_v_deck(
        builder, card_encoder, [(pool_info, c) for c in candidates], batch_size=64
    )
    order = np.argsort(-scores)
    return [candidates[int(i)] for i in order[:pick_top]]


def _run_evolutionary_search_cycle(
    pilot: Policy,
    builder: TwoStageCardSetModel,
    card_encoder: CardRulesEncoder,
    selected_pools: Sequence[tuple[Population, PoolBuildInfo]],
    elite_buffer: EliteDeckBuffer,
    config: DeckbuilderSprintConfig,
    *,
    space: PolicySpace,
    rng: np.random.Generator,
    torch_gen: torch.Generator,
    capture_jepa: bool,
) -> tuple[
    list[_PoolSearchResult],
    JepaCaptureBatch | None,
    dict[str, float],
]:
    """Run 3-generation in-pool evolutionary search across `selected_pools` via CRN games."""
    dev = card_encoder.device
    cfg = builder.config
    n_pools = len(selected_pools)
    prescreen_n = config.prescreen_mutations

    # Shared deck registry for JEPA indexing across all 3 generations in this cycle.
    jepa_decks: list[tuple[PoolBuildInfo, DeckSpec]] = []
    j_v_all: list[int] = []
    j_o_all: list[int] = []
    j_t_all: list[int] = []
    j_b_all: list[Tensor] = []

    def _register_jepa_deck(info: PoolBuildInfo, spec: DeckSpec) -> int:
        if not capture_jepa:
            return -1
        idx = len(jepa_decks)
        jepa_decks.append((info, spec))
        return idx

    # Track per-pool cumulative (sum_score, count) per DeckSpec across generations.
    cum_sum: list[dict[DeckSpec, float]] = [{} for _ in range(n_pools)]
    cum_cnt: list[dict[DeckSpec, int]] = [{} for _ in range(n_pools)]
    deck_cache: list[dict[DeckSpec, managym.Deck]] = [{} for _ in range(n_pools)]
    jepa_id_cache: list[dict[DeckSpec, int]] = [{} for _ in range(n_pools)]

    def _ensure_materialized(p_idx: int, spec: DeckSpec) -> tuple[managym.Deck, int]:
        info = selected_pools[p_idx][1]
        d = deck_cache[p_idx].get(spec)
        if d is None:
            d = deck_spec_to_deck(info, spec, verify=True)
            deck_cache[p_idx][spec] = d
            jepa_id_cache[p_idx][spec] = _register_jepa_deck(info, spec)
        return d, jepa_id_cache[p_idx][spec]

    total_games = 0.0
    total_decisions = 0.0
    total_capped = 0.0
    total_errored = 0.0

    def _score_generation(
        gen_cands: list[list[DeckSpec]],
    ) -> list[list[tuple[DeckSpec, float]]]:
        nonlocal total_games, total_decisions, total_capped, total_errored
        matchups: list[tuple[managym.Deck, managym.Deck, int, int, int]] = []
        # Each matchup records which (p_idx, spec, seat_sign) entries receive its outcome.
        routing: list[tuple[int, DeckSpec | None, DeckSpec | None]] = []

        for p_idx, cands in enumerate(gen_cands):
            pop = selected_pools[p_idx][0]
            k = len(cands)
            # 1. Paired sibling matches (shuffle into k//2 pairs, 2 seat-balanced CRN games each).
            order = list(range(k))
            rng.shuffle(order)
            for i in range(0, k - 1, 2):
                s_a, s_b = cands[order[i]], cands[order[i + 1]]
                d_a, id_a = _ensure_materialized(p_idx, s_a)
                d_b, id_b = _ensure_materialized(p_idx, s_b)
                seed = int(rng.integers(1, 2**31 - 1))
                matchups.append((d_a, d_b, seed, id_a, id_b))
                routing.append((p_idx, s_a, s_b))
                matchups.append((d_b, d_a, seed, id_b, id_a))
                routing.append((p_idx, s_b, s_a))

            # 2. CRN matches vs self-play EliteDeckBuffer opponent (or fallback sibling if empty).
            elite_opp = elite_buffer.sample(pop, rng)
            if elite_opp is not None:
                e_info, e_spec = _deck_to_synthetic_pool_spec(elite_opp)
                e_id = _register_jepa_deck(e_info, e_spec)
                e_seed = int(rng.integers(1, 2**31 - 1))
                for s_c in cands:
                    d_c, id_c = _ensure_materialized(p_idx, s_c)
                    matchups.append((d_c, elite_opp, e_seed, id_c, e_id))
                    routing.append((p_idx, s_c, None))
                    matchups.append((elite_opp, d_c, e_seed, e_id, id_c))
                    routing.append((p_idx, None, s_c))
            elif k >= 2:
                # Cycle 1 before EliteDeckBuffer fills: second independent sibling pairing!
                shift = 1
                for i in range(0, k - 1, 2):
                    s_a = cands[order[i]]
                    s_b = cands[order[(i + 1 + shift) % k]]
                    d_a, id_a = _ensure_materialized(p_idx, s_a)
                    d_b, id_b = _ensure_materialized(p_idx, s_b)
                    seed = int(rng.integers(1, 2**31 - 1))
                    matchups.append((d_a, d_b, seed, id_a, id_b))
                    routing.append((p_idx, s_a, s_b))
                    matchups.append((d_b, d_a, seed, id_b, id_a))
                    routing.append((p_idx, s_b, s_a))

        outcomes, a_stats, j_raw = _play_crn_games(
            pilot,
            matchups,
            space=space,
            device=config.device,
            precision=config.resolved_precision,
            num_slots=config.arena_streams,
            threads=config.arena_threads,
            max_steps=config.arena_max_steps,
            rng=rng,
            capture_jepa=capture_jepa,
        )
        total_games += a_stats.get("arena/games", 0.0)
        total_decisions += a_stats.get("arena/decisions", 0.0)
        total_capped += a_stats.get("arena/capped", 0.0)
        total_errored += a_stats.get("arena/errored", 0.0)
        if capture_jepa:
            j_v_all.extend(j_raw[0])
            j_o_all.extend(j_raw[1])
            j_t_all.extend(j_raw[2])
            j_b_all.extend(j_raw[3])

        for g_i, (p_idx, s0, s1) in enumerate(routing):
            val = float(outcomes[g_i])
            if s0 is not None:
                cum_sum[p_idx][s0] = cum_sum[p_idx].get(s0, 0.0) + val
                cum_cnt[p_idx][s0] = cum_cnt[p_idx].get(s0, 0) + 1
            if s1 is not None:
                cum_sum[p_idx][s1] = cum_sum[p_idx].get(s1, 0.0) - val
                cum_cnt[p_idx][s1] = cum_cnt[p_idx].get(s1, 0) + 1

        ranked: list[list[tuple[DeckSpec, float]]] = []
        for p_idx, cands in enumerate(gen_cands):
            uniq = list(dict.fromkeys(cands))
            scored = [
                (
                    s,
                    cum_sum[p_idx].get(s, 0.0) / max(cum_cnt[p_idx].get(s, 1), 1),
                )
                for s in uniq
            ]
            scored.sort(key=lambda x: x[1], reverse=True)
            ranked.append(scored)
        return ranked

    # --- Generation 0: 1 greedy + 3 stochastic policy + 2 sparse-basic mutations + 2 V_deck-screened global exploratory ---
    infos = [info for _, info in selected_pools]
    greedy_specs, _ = build_two_stage_decks_for_pools(
        builder,
        card_encoder,
        infos,
        device=dev,
        greedy=True,
        seed=int(rng.integers(1, 2**31 - 1)),
    )
    stoch_temps = (0.75, 1.0, 1.25)
    stoch_by_pool: list[list[DeckSpec]] = [[] for _ in range(n_pools)]
    for temp in stoch_temps:
        specs_t, _ = build_two_stage_decks_for_pools(
            builder,
            card_encoder,
            infos,
            device=dev,
            greedy=False,
            temperature=temp,
            seed=int(rng.integers(1, 2**31 - 1)),
        )
        for p_idx, sp in enumerate(specs_t):
            stoch_by_pool[p_idx].append(sp)

    gen0_cands: list[list[DeckSpec]] = []
    for p_idx, info in enumerate(infos):
        cands: list[DeckSpec] = [greedy_specs[p_idx], *stoch_by_pool[p_idx]]
        # 2 sparse-basic + spell-swap mutations of policy builds (escapes 5-color trap).
        cands.append(
            mutate_sparse_basics(
                info,
                greedy_specs[p_idx],
                rng,
                min_nonbasics=cfg.min_nonbasics,
                max_nonbasics=cfg.max_nonbasics,
            )
        )
        cands.append(
            mutate_sparse_basics(
                info,
                stoch_by_pool[p_idx][1],
                rng,
                min_nonbasics=cfg.min_nonbasics,
                max_nonbasics=cfg.max_nonbasics,
            )
        )
        # 2 global-basin exploratory builds (1 V_deck-best of 2*prescreen_n, 1 pure random).
        expl_pool = [
            random_exploratory_deck(info, rng) for _ in range(max(2, 2 * prescreen_n))
        ]
        best_expl = _prescreen_with_v_deck(
            builder, card_encoder, info, expl_pool, pick_top=1
        )[0]
        cands.append(best_expl)
        cands.append(random_exploratory_deck(info, rng))
        gen0_cands.append(cands)

    gen0_ranked = _score_generation(gen0_cands)

    # --- Generation 1: Top-2 winners + 4 evolutionary children (swap, mana/curve, crossover, unscreened) ---
    gen1_cands: list[list[DeckSpec]] = []
    for p_idx, info in enumerate(infos):
        top = gen0_ranked[p_idx]
        p1 = top[0][0]
        p2 = top[1][0] if len(top) > 1 else p1
        # Child 1: V_deck-screened spell swap of p1
        c1 = _prescreen_with_v_deck(
            builder,
            card_encoder,
            info,
            [
                mutate_spell_swap(info, p1, rng, min_swaps=2, max_swaps=4)
                for _ in range(prescreen_n)
            ],
            pick_top=1,
        )[0]
        # Child 2: V_deck-screened mana & curve tweak of p1
        c2 = _prescreen_with_v_deck(
            builder,
            card_encoder,
            info,
            [
                mutate_mana_and_curve(
                    info,
                    p1,
                    rng,
                    min_nonbasics=cfg.min_nonbasics,
                    max_nonbasics=cfg.max_nonbasics,
                )
                for _ in range(prescreen_n)
            ],
            pick_top=1,
        )[0]
        # Child 3: Crossover of p1 and p2
        c3 = _prescreen_with_v_deck(
            builder,
            card_encoder,
            info,
            [
                crossover_decks(
                    info,
                    p1,
                    p2,
                    rng,
                    min_nonbasics=cfg.min_nonbasics,
                    max_nonbasics=cfg.max_nonbasics,
                )
                for _ in range(max(2, prescreen_n // 2))
            ],
            pick_top=1,
        )[0]
        # Child 4: Unscreened exploration mutation of p2 (guards against early V_deck bias)
        c4 = mutate_mana_and_curve(
            info,
            mutate_spell_swap(info, p2, rng, min_swaps=1, max_swaps=3),
            rng,
            min_nonbasics=cfg.min_nonbasics,
            max_nonbasics=cfg.max_nonbasics,
        )
        gen1_cands.append([p1, p2, c1, c2, c3, c4])

    gen1_ranked = _score_generation(gen1_cands)

    # --- Generation 2: Top-2 finalists + 2 fine-grained 1-2 card local-swap refinements ---
    gen2_cands: list[list[DeckSpec]] = []
    for p_idx, info in enumerate(infos):
        top = gen1_ranked[p_idx]
        f1 = top[0][0]
        f2 = top[1][0] if len(top) > 1 else f1
        fine1 = _prescreen_with_v_deck(
            builder,
            card_encoder,
            info,
            [
                mutate_spell_swap(info, f1, rng, min_swaps=1, max_swaps=2)
                for _ in range(prescreen_n)
            ],
            pick_top=1,
        )[0]
        fine2 = _prescreen_with_v_deck(
            builder,
            card_encoder,
            info,
            [
                mutate_mana_and_curve(
                    info,
                    f1,
                    rng,
                    min_nonbasics=cfg.min_nonbasics,
                    max_nonbasics=cfg.max_nonbasics,
                )
                for _ in range(prescreen_n)
            ],
            pick_top=1,
        )[0]
        gen2_cands.append([f1, f2, fine1, fine2])

    _ = _score_generation(gen2_cands)

    # Assemble final per-pool results across all evaluated candidates.
    results: list[_PoolSearchResult] = []
    for p_idx, (pop, info) in enumerate(selected_pools):
        all_scored = [
            (spec, cum_sum[p_idx][spec] / max(cum_cnt[p_idx][spec], 1))
            for spec in cum_sum[p_idx]
        ]
        all_scored.sort(key=lambda x: x[1], reverse=True)
        win_spec, win_score = all_scored[0]
        win_deck = deck_cache[p_idx][win_spec]
        g_spec = greedy_specs[p_idx]
        g_score = cum_sum[p_idx].get(g_spec, 0.0) / max(
            cum_cnt[p_idx].get(g_spec, 1), 1
        )
        mean_sc = float(np.mean([sc for _, sc in all_scored]))
        results.append(
            _PoolSearchResult(
                population=pop,
                pool_info=info,
                winner_spec=win_spec,
                winner_deck=win_deck,
                winner_score=win_score,
                policy_greedy_score=g_score,
                mean_score=mean_sc,
                scored_specs=all_scored,
            )
        )

    jepa_batch: JepaCaptureBatch | None = None
    if capture_jepa and j_b_all:
        jepa_batch = JepaCaptureBatch(
            deck_pairs=jepa_decks,
            viewer_deck_idx=np.asarray(j_v_all, dtype=np.int64),
            opp_deck_idx=np.asarray(j_o_all, dtype=np.int64),
            turn_buckets=np.asarray(j_t_all, dtype=np.int64),
            target_boards=torch.stack(j_b_all, dim=0),
        )

    return (
        results,
        jepa_batch,
        {
            "arena/games": total_games,
            "arena/decisions": total_decisions,
            "arena/capped": total_capped,
            "arena/errored": total_errored,
        },
    )


# ---------------------------------------------------------------------------
# Phase 1 for Arm 3 (`bc-exit`): Disjoint 5-set 5! WUBRG Behavioral Cloning


def _run_bc_kickstart(
    builder: TwoStageCardSetModel,
    card_encoder: CardRulesEncoder,
    bc_dataset: Sequence[tuple[PoolBuildInfo, DeckSpec]],
    config: DeckbuilderSprintConfig,
    *,
    rng: np.random.Generator,
    use_bf16: bool,
) -> tuple[dict[str, float], float]:
    """Pretrain `builder` + `card_encoder` with `5!` WUBRG BC strictly on disjoint 5 sets."""
    t0 = perf_counter()
    if config.bc_steps <= 0 or not bc_dataset:
        return {}, 0.0
    dev = card_encoder.device
    amp_ctx = (
        (lambda: torch.autocast(device_type=config.device, dtype=torch.bfloat16))
        if use_bf16
        else nullcontext
    )
    opt = torch.optim.AdamW(
        [
            {"params": list(builder.parameters()), "lr": config.builder_lr},
            {"params": list(card_encoder.parameters()), "lr": config.encoder_lr},
        ],
        weight_decay=1e-2,
    )
    all_params = list(builder.parameters()) + list(card_encoder.parameters())
    builder.train()
    card_encoder.train()

    n_data = len(bc_dataset)
    last_stats: dict[str, float] = {}
    for step in range(config.bc_steps):
        # Cosine LR decay from builder_lr -> refine_builder_lr across Phase 1.
        frac = 0.5 * (1.0 + cos(pi * float(step) / max(config.bc_steps, 1)))
        opt.param_groups[0]["lr"] = config.refine_builder_lr + frac * (
            config.builder_lr - config.refine_builder_lr
        )
        opt.param_groups[1]["lr"] = config.refine_encoder_lr + frac * (
            config.encoder_lr - config.refine_encoder_lr
        )

        idx = rng.integers(0, n_data, size=min(config.bc_batch_size, n_data))
        batch_pairs = [bc_dataset[int(i)] for i in idx]
        packed = pack_deck_specs(batch_pairs)
        wb = WubrgCardBatch.prepare(packed.unique_def_ids, card_encoder.catalog, dev)
        perm_id = (
            int(rng.integers(0, NUM_WUBRG_PERMS))
            if builder.config.wubrg_symmetry
            else 0
        )

        opt.zero_grad(set_to_none=True)
        with amp_ctx():
            u_vecs = card_encoder.encode_wubrg(wb, perm_id=perm_id)
            loss, last_stats = two_stage_distillation_loss(
                builder,
                u_vecs,
                batch_pairs,
                rng=rng,
                prefixes_per_deck=config.bc_prefixes,
            )
        loss.backward()
        torch.nn.utils.clip_grad_norm_(all_params, config.max_grad_norm)
        opt.step()

    elapsed = perf_counter() - t0
    return {f"bc/{k.split('/')[-1]}": v for k, v in last_stats.items()}, elapsed


# ---------------------------------------------------------------------------
# Main matched-compute Stage 2.1 runner


def _export_builder_checkpoint(
    run: TrainingRun,
    cycle: int,
    counts: Counts,
    builder: TwoStageCardSetModel,
    card_encoder: CardRulesEncoder,
    config: DeckbuilderSprintConfig,
    *,
    filename: str | None = None,
    register: bool = True,
) -> Path:
    name = filename if filename is not None else f"{cycle:08d}-builder.safetensors"
    builder_file = run.out / "builders" / name
    latest_file = run.out / "builders" / "latest-builder.safetensors"
    meta = {
        "arm": config.arm,
        "cycle": str(cycle),
        "training_seconds": f"{counts.training_seconds:.2f}",
    }
    save_two_stage_builder(
        builder_file,
        builder,
        card_encoder=card_encoder,
        policy_config=config.policy,
        extra_meta=meta,
    )
    if filename is None:
        save_two_stage_builder(
            latest_file,
            builder,
            card_encoder=card_encoder,
            policy_config=config.policy,
            extra_meta=meta,
        )
    if register:
        run.checkpoint(builder_file, role="builder", updates=cycle, **clocks(counts))
    return builder_file


def _save_resume_state(
    resume_path: Path,
    buffer_path: Path,
    *,
    cycle: int,
    bc_done: bool,
    counts: Counts,
    next_checkpoint_sec: float,
    builder: TwoStageCardSetModel,
    card_encoder: CardRulesEncoder,
    optimizer: torch.optim.Optimizer,
    elite_buffer: EliteDeckBuffer,
    winner_replay: deque[tuple[PoolBuildInfo, DeckSpec, float]],
    scored_replay: deque[tuple[PoolBuildInfo, DeckSpec, float, int]],
    next_pool_group_id: int,
) -> None:
    payload: dict[str, Any] = {
        "cycle": cycle,
        "bc_done": bc_done,
        "counts": counts.model_dump(mode="json"),
        "next_checkpoint_sec": next_checkpoint_sec,
        "next_pool_group_id": next_pool_group_id,
        "builder": builder.state_dict(),
        "card_encoder": card_encoder.state_dict(),
        "optimizer": optimizer.state_dict(),
        "winner_replay": list(winner_replay),
        "scored_replay": list(scored_replay),
    }
    resume_path.parent.mkdir(parents=True, exist_ok=True)
    tmp = resume_path.with_suffix(".tmp")
    torch.save(payload, tmp)
    tmp.replace(resume_path)
    atomic_json(buffer_path, elite_buffer.to_state())


def run_deckbuilder_sprint(
    config: DeckbuilderSprintConfig,
    run: TrainingRun,
    train_pools_by_set: Mapping[Population, Sequence[Pool]],
    *,
    pretrained_pilot: Path | None = None,
) -> dict[str, Any]:
    """Run one matched-compute Stage 2.1 arm (`exit-winrate`, `exit-jepa`, `bc-exit`)."""
    runtime.admit_execution(config.device)
    dev = torch.device(config.device)
    seed_torch(run.seed)
    rng = np.random.default_rng(run.seed)
    torch_gen = torch.Generator(device=dev)
    torch_gen.manual_seed(run.seed + 131)

    populations = tuple(pop for pop, pools in train_pools_by_set.items() if pools)
    if not populations:
        raise ValueError("train_pools_by_set must contain at least one playable set")

    # Pre-index PoolBuildInfos (Arm 1 & Arm 2 NEVER touch pool.human_build!).
    pool_infos_by_set: dict[Population, list[PoolBuildInfo]] = {
        pop: [PoolBuildInfo.from_pool(p) for p in train_pools_by_set[pop]]
        for pop in populations
    }

    # Only Arm 3 (`bc-exit`) builds a disjoint-5-set human BC dataset.
    bc_dataset: list[tuple[PoolBuildInfo, DeckSpec]] = []
    if config.arm == "bc-exit":
        for pop in populations:
            for pool, info in zip(
                train_pools_by_set[pop], pool_infos_by_set[pop], strict=True
            ):
                spec = deck_spec_from_human_build(
                    info,
                    pool.human_build,
                    min_nonbasics=config.builder.min_nonbasics,
                    max_nonbasics=config.builder.max_nonbasics,
                )
                if spec is not None:
                    bc_dataset.append((info, spec))

    # 1. Load frozen 9-set RL champion pilot (`geo-fast u2500-ema`).
    space = PolicySpace(
        DecisionSettings(max_actions=64, action_overflow="first-legal"),
        card_frames=config.policy.card_frames,
    )
    if pretrained_pilot is not None:
        pilot, loaded_space = load_policy(pretrained_pilot)
        if loaded_space != space:
            raise ValueError(
                "pretrained pilot space differs from standing DecisionSettings"
            )
        if pilot.config != config.policy:
            raise ValueError("pretrained pilot architecture differs from config.policy")
        pilot = pilot.to(dev)
    else:
        pilot = Policy.from_config(config.policy, space=space).to(dev)
    pilot.requires_grad_(False).eval()

    # 2. Initialize trainable CardRulesEncoder (copy of frozen pilot) + TwoStageCardSetModel.
    card_encoder = CardRulesEncoder.copy_from_board(pilot).to(dev)
    builder_cfg = config.builder.model_copy(
        update={
            "jepa_enabled": config.arm == "exit-jepa",
            "jepa_target_dim": 2 * config.policy.width,
        }
    )
    builder = TwoStageCardSetModel(builder_cfg, card_input_dim=config.policy.width).to(
        dev
    )

    b_lr = config.refine_builder_lr if config.arm == "bc-exit" else config.builder_lr
    e_lr = config.refine_encoder_lr if config.arm == "bc-exit" else config.encoder_lr
    optimizer = torch.optim.AdamW(
        [
            {"params": list(builder.parameters()), "lr": b_lr},
            {"params": list(card_encoder.parameters()), "lr": e_lr},
        ],
        weight_decay=1e-2,
    )
    all_params = list(builder.parameters()) + list(card_encoder.parameters())

    elite_buffer = EliteDeckBuffer(
        populations=populations, capacity_per_set=config.elite_capacity_per_set
    )
    winner_replay: deque[tuple[PoolBuildInfo, DeckSpec, float]] = deque(
        maxlen=config.winner_replay_capacity
    )
    scored_replay: deque[tuple[PoolBuildInfo, DeckSpec, float, int]] = deque(
        maxlen=config.scored_replay_capacity
    )

    counts = Counts()
    cycle = 0
    bc_done = config.arm != "bc-exit"
    next_pool_group_id = 1
    next_checkpoint_sec = config.checkpoint_every_seconds
    resume_every_sec = min(900.0, config.checkpoint_every_seconds)
    next_resume_sec = resume_every_sec

    resume_path = run.out / "resume_state.pt"
    buffer_path = run.out / "elite_decks.json"
    if resume_path.is_file():
        saved = torch.load(resume_path, map_location=dev, weights_only=False)
        cycle = int(saved["cycle"])
        bc_done = bool(saved["bc_done"])
        counts = Counts.model_validate(saved["counts"])
        next_checkpoint_sec = float(saved["next_checkpoint_sec"])
        next_pool_group_id = int(saved.get("next_pool_group_id", 1))
        next_resume_sec = counts.training_seconds + resume_every_sec
        builder.load_state_dict(saved["builder"])
        card_encoder.load_state_dict(saved["card_encoder"])
        optimizer.load_state_dict(saved["optimizer"])
        winner_replay = deque(
            saved.get("winner_replay", ()), maxlen=config.winner_replay_capacity
        )
        scored_replay = deque(
            saved.get("scored_replay", ()), maxlen=config.scored_replay_capacity
        )
        if buffer_path.is_file():
            elite_buffer = EliteDeckBuffer.from_state(
                json.loads(buffer_path.read_text(encoding="utf-8"))
            )

    use_bf16 = config.resolved_precision == "bf16" and config.device in ("cuda", "mps")
    amp_ctx = (
        (lambda: torch.autocast(device_type=config.device, dtype=torch.bfloat16))
        if use_bf16
        else nullcontext
    )

    if cycle == 0 and bc_done:
        _export_builder_checkpoint(
            run, 0, counts, builder, card_encoder, config, register=True
        )

    # --- Arm 3 Phase 1: Disjoint 5-set 5! WUBRG Behavioral Cloning Kickstart ---
    if not bc_done:
        bc_stats, bc_sec = _run_bc_kickstart(
            builder,
            card_encoder,
            bc_dataset,
            config,
            rng=rng,
            use_bf16=use_bf16,
        )
        counts.training_seconds += bc_sec
        counts.learner_transitions += config.bc_steps * config.bc_batch_size
        bc_done = True

        # Seed EliteDeckBuffer with greedy BC builds (zero human decks in arena!)
        sample_diag_decks: list[managym.Deck] = []
        for pop in populations:
            pop_infos = pool_infos_by_set[pop]
            pick_n = min(config.bc_seed_elites_per_set, len(pop_infos))
            pick_idx = rng.choice(len(pop_infos), size=pick_n, replace=False)
            chosen_infos = [pop_infos[int(i)] for i in pick_idx]
            _, bc_decks = build_two_stage_decks_for_pools(
                builder,
                card_encoder,
                chosen_infos,
                device=dev,
                greedy=True,
                seed=run.seed,
            )
            elite_buffer.add(pop, bc_decks, tag_prefix="bc-init")
            sample_diag_decks.extend(bc_decks[:4])

        # Export dedicated bc-kickstart checkpoint so eval measures BOTH pure BC and BC+ExIt.
        _export_builder_checkpoint(
            run,
            0,
            counts,
            builder,
            card_encoder,
            config,
            filename="bc-kickstart-builder.safetensors",
            register=False,
        )
        _export_builder_checkpoint(
            run, 0, counts, builder, card_encoder, config, register=True
        )
        run.log(
            {
                "arm/cycle": 0.0,
                "time/bc_kickstart": bc_sec,
                "coordinates/training_seconds": counts.training_seconds,
                "coordinates/learner_transitions": float(counts.learner_transitions),
                "coordinates/games": float(counts.games),
                **bc_stats,
                **deck_diagnostics(sample_diag_decks),
                **resource_metrics(config.device),
            },
            updates=0,
            **clocks(counts),
        )
        _save_resume_state(
            resume_path,
            buffer_path,
            cycle=0,
            bc_done=True,
            counts=counts,
            next_checkpoint_sec=next_checkpoint_sec,
            builder=builder,
            card_encoder=card_encoder,
            optimizer=optimizer,
            elite_buffer=elite_buffer,
            winner_replay=winner_replay,
            scored_replay=scored_replay,
            next_pool_group_id=next_pool_group_id,
        )
        if config.device == "cuda":
            torch.cuda.empty_cache()

    # --- Main Matched-Compute ExIt (+ JEPA for Arm 2) Loop ---
    last_metrics: dict[str, Any] = {}
    while cycle < config.max_cycles and counts.training_seconds < config.active_seconds:
        cycle_t0 = perf_counter()
        cycle += 1

        # Sample balanced pools uniformly across the 5 disjoint training sets.
        selected: list[tuple[Population, PoolBuildInfo]] = []
        for i in range(config.pools_per_cycle):
            pop = populations[(cycle * config.pools_per_cycle + i) % len(populations)]
            pop_infos = pool_infos_by_set[pop]
            chosen = pop_infos[int(rng.integers(0, len(pop_infos)))]
            selected.append((pop, chosen))

        search_t0 = perf_counter()
        results, jepa_batch, arena_stats = _run_evolutionary_search_cycle(
            pilot,
            builder,
            card_encoder,
            selected,
            elite_buffer,
            config,
            space=space,
            rng=rng,
            torch_gen=torch_gen,
            capture_jepa=config.jepa_active,
        )
        search_s = perf_counter() - search_t0

        # Admit tournament winners to EliteDeckBuffer & replay buffers.
        fresh_winners: list[tuple[PoolBuildInfo, DeckSpec, float]] = []
        cycle_winner_decks: list[managym.Deck] = []
        for res in results:
            elite_buffer.add(res.population, [res.winner_deck], tag_prefix=f"c{cycle}")
            margin = max(0.25, 1.0 + (res.winner_score - res.mean_score))
            fresh_winners.append((res.pool_info, res.winner_spec, margin))
            winner_replay.append((res.pool_info, res.winner_spec, margin))
            cycle_winner_decks.append(res.winner_deck)
            gid = next_pool_group_id
            next_pool_group_id += 1
            for spec, sc in res.scored_specs:
                scored_replay.append((res.pool_info, spec, sc, gid))

        # --- Learning Phase: ExIt Distillation + V_deck (Rank+MSE) + (Arm 2) JEPA ---
        learn_t0 = perf_counter()
        builder.train()
        card_encoder.train()

        # 1. ExIt Distillation (Rao-Blackwellized Stage 1 + Stop + Stage 2 Basics, 5! WUBRG)
        distill_logs: list[dict[str, float]] = []
        replay_w = list(winner_replay)
        for _ in range(config.distill_steps_per_cycle):
            batch_items = list(fresh_winners)
            need = max(0, config.distill_batch_size - len(batch_items))
            if need > 0 and replay_w:
                r_idx = rng.integers(0, len(replay_w), size=need)
                batch_items.extend(replay_w[int(i)] for i in r_idx)
            pairs = [(info, spec) for info, spec, _ in batch_items]
            weights = [w for _, _, w in batch_items]
            packed = pack_deck_specs(pairs)
            wb = WubrgCardBatch.prepare(
                packed.unique_def_ids, card_encoder.catalog, dev
            )
            perm_id = (
                int(rng.integers(0, NUM_WUBRG_PERMS))
                if builder.config.wubrg_symmetry
                else 0
            )
            optimizer.zero_grad(set_to_none=True)
            with amp_ctx():
                u_vecs = card_encoder.encode_wubrg(wb, perm_id=perm_id)
                d_loss, d_stats = two_stage_distillation_loss(
                    builder,
                    u_vecs,
                    pairs,
                    rng=rng,
                    weights=weights,
                    prefixes_per_deck=config.distill_prefixes,
                )
            d_loss.backward()
            torch.nn.utils.clip_grad_norm_(all_params, config.max_grad_norm)
            optimizer.step()
            distill_logs.append(d_stats)

        # 2. V_deck MSE + within-pool pairwise Bradley-Terry ranking (5! WUBRG)
        v_logs: list[dict[str, float]] = []
        replay_s = list(scored_replay)
        if len(replay_s) >= 4:
            for _ in range(config.v_deck_steps_per_cycle):
                n_s = min(config.v_deck_batch_size, len(replay_s))
                s_idx = rng.integers(0, len(replay_s), size=n_s)
                chosen_s = [replay_s[int(i)] for i in s_idx]
                s_pairs = [(info, spec) for info, spec, _, _ in chosen_s]
                s_out = from_numpy(
                    np.asarray([sc for _, _, sc, _ in chosen_s], dtype=np.float32), dev
                )
                s_gids = np.asarray([g for _, _, _, g in chosen_s], dtype=np.int64)
                packed_s = pack_deck_specs(s_pairs)
                wb_s = WubrgCardBatch.prepare(
                    packed_s.unique_def_ids, card_encoder.catalog, dev
                )
                perm_id = (
                    int(rng.integers(0, NUM_WUBRG_PERMS))
                    if builder.config.wubrg_symmetry
                    else 0
                )
                optimizer.zero_grad(set_to_none=True)
                with amp_ctx():
                    u_vecs_s = card_encoder.encode_wubrg(wb_s, perm_id=perm_id)
                    vl, vs = v_deck_loss(builder, u_vecs_s, packed_s, s_out, s_gids)
                vl.backward()
                torch.nn.utils.clip_grad_norm_(all_params, config.max_grad_norm)
                optimizer.step()
                v_logs.append(vs)

        # 3. Arm 2 ONLY: Matchup-Conditioned Deck-to-Board JEPA (`T4, T6, T8`, strictly perm_id=0!)
        jepa_logs: list[dict[str, float]] = []
        jepa_turn_counts = [0, 0, 0]
        if (
            config.jepa_active
            and jepa_batch is not None
            and config.jepa_steps_per_cycle > 0
            and len(jepa_batch.viewer_deck_idx) > 0
        ):
            for tb in range(len(JEPA_TURNS)):
                jepa_turn_counts[tb] = int(np.sum(jepa_batch.turn_buckets == tb))
            packed_j = pack_deck_specs(jepa_batch.deck_pairs)
            wb_j = WubrgCardBatch.prepare(
                packed_j.unique_def_ids, card_encoder.catalog, dev
            )
            n_j = len(jepa_batch.viewer_deck_idx)
            for _ in range(config.jepa_steps_per_cycle):
                mb = min(config.jepa_batch_size, n_j)
                j_idx = rng.integers(0, n_j, size=mb)
                v_ids = from_numpy(jepa_batch.viewer_deck_idx[j_idx], dev)
                o_ids = from_numpy(jepa_batch.opp_deck_idx[j_idx], dev)
                t_ids = from_numpy(jepa_batch.turn_buckets[j_idx], dev)
                tgt_b = jepa_batch.target_boards[j_idx].to(dev)

                optimizer.zero_grad(set_to_none=True)
                with amp_ctx():
                    # Strictly perm_id=0 so z_deck colors match unpermuted game_state_t!
                    u_vecs_j = card_encoder.encode_wubrg(wb_j, perm_id=0)
                    z_all, _ = encode_packed_decks(builder, u_vecs_j, packed_j)
                    j_loss, j_stats = deck_to_board_jepa_loss(
                        builder, z_all, v_ids, o_ids, t_ids, tgt_b
                    )
                    (builder_cfg.jepa_weight * j_loss).backward()
                torch.nn.utils.clip_grad_norm_(all_params, config.max_grad_norm)
                optimizer.step()
                jepa_logs.append(j_stats)

        learn_s = perf_counter() - learn_t0
        if config.device == "cuda":
            torch.cuda.empty_cache()

        # Advance clocks.
        counts.updates = cycle
        counts.training_seconds += search_s + learn_s
        counts.games += int(arena_stats.get("arena/games", 0.0))
        counts.learner_transitions += sum(len(r.scored_specs) for r in results)

        # Compute V_deck correlation on this cycle's freshly scored decks.
        fresh_pairs = [(r.pool_info, sp) for r in results for sp, _ in r.scored_specs]
        fresh_targets = np.asarray(
            [sc for r in results for _, sc in r.scored_specs], dtype=np.float32
        )
        v_preds = score_decks_with_v_deck(builder, card_encoder, fresh_pairs)
        v_corr = 0.0
        if (
            len(v_preds) >= 2
            and np.std(v_preds) > 1e-6
            and np.std(fresh_targets) > 1e-6
        ):
            v_corr = float(np.corrcoef(v_preds, fresh_targets)[0, 1])

        mean_winner_wr = float(np.mean([0.5 * (r.winner_score + 1.0) for r in results]))
        mean_policy_wr = float(
            np.mean([0.5 * (r.policy_greedy_score + 1.0) for r in results])
        )

        def _mean_log(logs: list[dict[str, float]], key: str) -> float:
            return float(np.mean([d[key] for d in logs])) if logs else 0.0

        row: dict[str, Any] = {
            "arm/cycle": float(cycle),
            "build/winner_win_rate": mean_winner_wr,
            "build/policy_win_rate": mean_policy_wr,
            "build/search_lift": mean_winner_wr - mean_policy_wr,
            "build/v_deck_corr": v_corr,
            "build/elite_buffer_size": float(elite_buffer.count()),
            "distill/stage1_ce": _mean_log(distill_logs, "distill/stage1_ce"),
            "distill/stop_bce": _mean_log(distill_logs, "distill/stop_bce"),
            "distill/stage2_basic_ce": _mean_log(
                distill_logs, "distill/stage2_basic_ce"
            ),
            "v_deck/mse": _mean_log(v_logs, "v_deck/mse"),
            "v_deck/pair_acc": _mean_log(v_logs, "v_deck/pair_acc"),
            "jepa/loss": _mean_log(jepa_logs, "jepa/loss"),
            "jepa/cos_sim": _mean_log(jepa_logs, "jepa/cos_sim"),
            "jepa/samples_t4": float(jepa_turn_counts[0]),
            "jepa/samples_t6": float(jepa_turn_counts[1]),
            "jepa/samples_t8": float(jepa_turn_counts[2]),
            "time/search_arena": search_s,
            "time/learn": learn_s,
            "time/cycle_total": perf_counter() - cycle_t0,
            "coordinates/training_seconds": counts.training_seconds,
            "coordinates/learner_transitions": float(counts.learner_transitions),
            "coordinates/games": float(counts.games),
            **deck_diagnostics(cycle_winner_decks),
            **arena_stats,
            **resource_metrics(config.device),
        }
        runtime.reset_peak_memory(config.device)
        run.log(row, updates=cycle, **clocks(counts))
        last_metrics = row

        stopping = bool(run.should_stop)
        should_ckpt = (
            counts.training_seconds >= next_checkpoint_sec
            or counts.training_seconds >= config.active_seconds
            or cycle >= config.max_cycles
            or stopping
        )
        if should_ckpt:
            _export_builder_checkpoint(
                run, cycle, counts, builder, card_encoder, config, register=True
            )
            while next_checkpoint_sec <= counts.training_seconds:
                next_checkpoint_sec += config.checkpoint_every_seconds
        if should_ckpt or counts.training_seconds >= next_resume_sec:
            while next_resume_sec <= counts.training_seconds:
                next_resume_sec += resume_every_sec
            _save_resume_state(
                resume_path,
                buffer_path,
                cycle=cycle,
                bc_done=bc_done,
                counts=counts,
                next_checkpoint_sec=next_checkpoint_sec,
                builder=builder,
                card_encoder=card_encoder,
                optimizer=optimizer,
                elite_buffer=elite_buffer,
                winner_replay=winner_replay,
                scored_replay=scored_replay,
                next_pool_group_id=next_pool_group_id,
            )
        if stopping:
            raise Stopped("etude requested stop")

    return last_metrics
