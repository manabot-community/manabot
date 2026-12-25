"""Internal multi-policy league loops: specialist pool training and symmetric co-evolution.

Kept strictly internal (off PUBLIC_MODULES and off SelfPlay fields) so exploratory
specialist and league experiments stay patch-clean.

Two loops share the same family-constrained deck-profile routing and damped-policy
learning rule:

1. `pool_league`: pure 1-seat learning (alternating play/draw across streams) against
   a mix of current-self and frozen/lagged opponents weighted by Prioritized Fictitious
   Self-Play (PFSP), with optional cosine/linear early entropy pulse. Powers both
   Stage 1 archetype specialists and Stage 2 generalist-vs-specialist-pool runs.
2. `coevolution_league`: symmetric 1-seat-per-learner co-evolution among K live
   specialists (`pi_A` vs `pi_B`). Every game trains both seats strictly on-policy
   (2x simulation efficiency), pairing specialists via PFSP matchup weights within
   the same Limited set.
"""

from __future__ import annotations

from collections.abc import Sequence
from contextlib import ExitStack
from copy import deepcopy
from dataclasses import dataclass, replace
import math
from pathlib import Path
from time import perf_counter

from etude.stopping import Stopped
from etude.train.tracking import TrainingRun
import numpy as np
import torch

from manabot.backends.torch import runtime
from manabot.backends.torch.checkpoint import load_policy
from manabot.backends.torch.collection import CollectionSession
from manabot.backends.torch.learner import Learner, update_ema
from manabot.backends.torch.policy import Inference, Policy, fixed_inference
from manabot.env.failures import RecordedVectorEnv, read_vector_for_players, vector_rows
from manabot.env.match import Match
from manabot.infra.profiler import Profiler
from manabot.policy.credit_clock import ENGINE_CLOCKS
from manabot.policy.rows import PolicyRow, PolicyRows, PolicySpace, step_buffers
from manabot.training.learning import DampedPolicyLearning, DecayKind, ema_decay
from manabot.training.loops.self_play import (
    COLLECTION_SEED,
    MINIBATCH_SEED,
    Counts,
    SelfPlay,
    clocks,
    create,
    device_settings,
    is_checkpoint,
    resource_metrics,
    root_match,
    write_policy,
)
from manabot.training.rollout.actions import PackedActions
from manabot.training.rollout.collection import RolloutBatch, TrajectorySpan
from manabot.training.state.game_errors import (
    GameErrorPolicy,
)
from manabot.training.state.policy_sources import policy_path
from manabot.training.update_metrics import metric_row
from manabot.training.updates.damped_policy import update_damped_iteration
from managym import GameSetup, SlotLoad

# ---------------------------------------------------------------------------
# Pure schedule and PFSP allocation helpers


@dataclass(frozen=True, slots=True)
class EntropyPulse:
    """Temporary early entropy/KL relaxation decayed over completed learner transitions."""

    window_transitions: int = 0
    tau_boost: float = 1.0
    collection_kl_scale: float = 1.0
    decay_kind: DecayKind = "cosine"

    def __post_init__(self) -> None:
        if self.window_transitions < 0:
            raise ValueError("window_transitions must be nonnegative")
        if self.tau_boost < 1.0:
            raise ValueError("tau_boost must be at least 1.0")
        if not 0.0 < self.collection_kl_scale <= 1.0:
            raise ValueError("collection_kl_scale must lie in (0, 1]")

    def remaining(self, learner_transitions: int) -> float:
        if (
            self.window_transitions <= 0
            or learner_transitions >= self.window_transitions
        ):
            return 0.0
        progress = max(0.0, learner_transitions / self.window_transitions)
        if self.decay_kind == "linear":
            return 1.0 - progress
        return 0.5 * (1.0 + math.cos(math.pi * progress))

    def apply(
        self, learning: DampedPolicyLearning, *, learner_transitions: int
    ) -> DampedPolicyLearning:
        rem = self.remaining(learner_transitions)
        if rem <= 0.0:
            return learning
        tau_mult = 1.0 + (self.tau_boost - 1.0) * rem
        kl_mult = 1.0 - (1.0 - self.collection_kl_scale) * rem
        return learning.model_copy(
            update={
                "tau_scale": learning.tau_scale * tau_mult,
                "collection_kl": learning.collection_kl * kl_mult,
            }
        )


@dataclass(frozen=True, slots=True)
class DeckProfileRouting:
    """Family-constrained per-slot deck profile routing for a grouped `UniformDecks`."""

    group_families: tuple[int, ...]
    weight_profiles: tuple[tuple[float, ...], ...]
    same_family_prob: float = 1.0
    same_group_prob: float = 0.0
    swap_odd_slots: bool = True

    def __post_init__(self) -> None:
        if not self.weight_profiles:
            raise ValueError("weight_profiles must be nonempty")
        n_groups = len(self.group_families)
        if any(len(profile) != n_groups for profile in self.weight_profiles):
            raise ValueError("each weight profile must align with group_families")


@dataclass(frozen=True, slots=True)
class PoolOpponent:
    """One named opponent entry in a `PoolLeague`."""

    name: str
    deck_profile: int = 0
    checkpoint: Path | None = None  # None selects current live learner weights.
    fixed_share: float | None = None


@dataclass(frozen=True, slots=True)
class PoolLeague:
    """1-seat learning against current-self + PFSP frozen/lagged opponent pool."""

    self_play: SelfPlay
    routing: DeckProfileRouting
    learner_deck_profile: int
    opponents: tuple[PoolOpponent, ...]
    pfsp_power: float = 2.0
    uniform_floor: float = 0.20
    ema_alpha: float = 0.05
    lag_every: int = 0
    max_lagged: int = 0
    lag_deck_profile: int = 0
    entropy_pulse: EntropyPulse | None = None

    def __post_init__(self) -> None:
        if self.self_play.deck_source is None:
            raise ValueError("PoolLeague requires self_play.deck_source")
        if not isinstance(self.self_play.learning, DampedPolicyLearning):
            raise ValueError("PoolLeague requires DampedPolicyLearning")
        if self.self_play.streams % 2 != 0:
            raise ValueError(
                "PoolLeague requires an even stream count for play/draw balance"
            )
        if not self.opponents:
            raise ValueError("PoolLeague requires at least one opponent")
        fixed_total = sum(
            opp.fixed_share for opp in self.opponents if opp.fixed_share is not None
        )
        if fixed_total > 1.0 + 1e-6:
            raise ValueError(f"fixed opponent shares exceed 1.0 ({fixed_total})")


@dataclass(frozen=True, slots=True)
class CoevolutionAgent:
    """One live learning specialist in `CoevolutionLeague`."""

    name: str
    pretrained: Path | None
    deck_profile: int


@dataclass(frozen=True, slots=True)
class CoevolutionLeague:
    """Symmetric 1-seat-per-learner co-evolution among K live specialists."""

    self_play: SelfPlay
    routing: DeckProfileRouting
    agents: tuple[CoevolutionAgent, ...]
    self_mirror_prob: float = 0.20
    pfsp_power: float = 1.5
    uniform_floor: float = 0.25
    ema_alpha: float = 0.05
    entropy_pulse: EntropyPulse | None = None

    def __post_init__(self) -> None:
        if self.self_play.deck_source is None:
            raise ValueError("CoevolutionLeague requires self_play.deck_source")
        if not isinstance(self.self_play.learning, DampedPolicyLearning):
            raise ValueError("CoevolutionLeague requires DampedPolicyLearning")
        if self.self_play.streams % 2 != 0:
            raise ValueError("CoevolutionLeague requires an even stream count")
        if len(self.agents) < 2:
            raise ValueError("CoevolutionLeague requires at least 2 agents")
        if not 0.0 <= self.self_mirror_prob < 1.0:
            raise ValueError("self_mirror_prob must lie in [0, 1)")


def pfsp_weights(
    winrates: Sequence[float],
    *,
    power: float = 2.0,
    uniform_floor: float = 0.20,
) -> tuple[float, ...]:
    """AlphaStar-style PFSP hardness weights `(1 - wr)^p` mixed with a uniform floor."""
    count = len(winrates)
    if count == 0:
        return ()
    if count == 1:
        return (1.0,)
    raw = [max(0.0, min(1.0, 1.0 - float(wr))) ** power for wr in winrates]
    total = sum(raw)
    if total <= 0.0:
        return tuple(1.0 / count for _ in range(count))
    return tuple(
        (1.0 - uniform_floor) * (score / total) + uniform_floor / count for score in raw
    )


def allocate_paired_streams(num_envs: int, weights: Sequence[float]) -> tuple[int, ...]:
    """Assign `num_envs // 2` play/draw stream pairs proportionally to `weights`."""
    if num_envs <= 0 or num_envs % 2 != 0:
        raise ValueError("num_envs must be a positive even integer")
    if not weights:
        raise ValueError("weights must be nonempty")
    pairs = num_envs // 2
    positive = [max(0.0, float(w)) for w in weights]
    total = sum(positive)
    if total <= 0.0:
        raise ValueError("weights must have positive sum")
    norm = [w / total for w in positive]
    exact = [w * pairs for w in norm]
    counts = [int(math.floor(x)) for x in exact]
    # Guarantee every positive-weight item gets at least one play/draw pair if capacity allows.
    nonzero = [i for i, w in enumerate(positive) if w > 0.0]
    if len(nonzero) <= pairs:
        for i in nonzero:
            if counts[i] == 0:
                counts[i] = 1
    while sum(counts) > pairs:
        # Trim the item with the largest excess over its exact share (keeping >= 1 for nonzero).
        idx = max(
            range(len(counts)),
            key=lambda i: (
                (counts[i] - exact[i])
                if counts[i] > (1 if i in nonzero and len(nonzero) <= pairs else 0)
                else -1e9
            ),
        )
        counts[idx] -= 1
    while sum(counts) < pairs:
        idx = max(range(len(counts)), key=lambda i: exact[i] - counts[i])
        counts[idx] += 1
    owners: list[int] = []
    for idx, pair_count in enumerate(counts):
        for _ in range(pair_count):
            owners.extend((idx, idx))
    assert len(owners) == num_envs
    return tuple(owners)


# ---------------------------------------------------------------------------
# Shared rollout records and vector environment setup


@dataclass
class _PendingRow:
    obs_row: int
    action: int
    logprob: float
    value: float
    clocks: np.ndarray
    outcome_probabilities: np.ndarray | None = None


@dataclass
class _FinalizedRow:
    pending: _PendingRow
    reward: float
    done: bool
    bootstrap_index: int | None = None


def _open_profiled_env(
    settings: SelfPlay,
    routing: DeckProfileRouting,
    slot_profiles: Sequence[tuple[int, int]],
    *,
    seed: int,
) -> tuple[RecordedVectorEnv, dict[str, np.ndarray]]:
    assert settings.deck_source is not None
    space = settings.policy_space
    taps = space.settings.mana_floats
    payment = space.settings.mana_payment
    base_match = Match(
        root_match(settings).model_copy(
            update={"mana_floats": (taps, taps), "mana_payment": (payment, payment)}
        )
    )
    env = RecordedVectorEnv(
        num_envs=settings.streams,
        seed=seed,
        threads=settings.workers,
    )
    buffers = step_buffers(settings.streams)
    env.set_step_outcomes(buffers, space.settings)
    roster = settings.deck_source.players()
    env._set_training_decks_with_profiles(
        roster,
        settings.deck_source.digest,
        settings.deck_source.sampling,
        settings.deck_source.group_sizes,
        same_group_prob=routing.same_group_prob,
        group_families=routing.group_families,
        same_family_prob=routing.same_family_prob,
        weight_profiles=routing.weight_profiles,
        slot_profiles=slot_profiles,
        swap_odd_slots=routing.swap_odd_slots,
    )
    setup = GameSetup(base_match.to_rust(), decklists=settings.deck_source.decklists)
    env.reset_all_into_buffers(setup)
    return env, buffers


def _load_frozen_policy(
    path: Path, settings: SelfPlay, *, compiled: bool | None = None
) -> tuple[Policy, Inference]:
    with runtime.preserve_rng(settings.device):
        policy, space = load_policy(path)
    if space != settings.policy_space:
        raise ValueError(f"opponent checkpoint {path} has mismatched policy space")
    policy = policy.to(settings.device).requires_grad_(False).eval()
    inference = (
        Inference(policy, compiled=False)
        if compiled is False
        else fixed_inference(policy, torch.device(settings.device), settings.precision)
    )
    return policy, inference


def _read_active_rows(
    env: RecordedVectorEnv,
    space: PolicySpace,
    rows: np.ndarray,
    active: np.ndarray,
    needs_refill: set[int],
    game_errors: GameErrorPolicy | None,
) -> tuple[np.ndarray, PolicyRows]:
    if game_errors is None:
        return rows, vector_rows(space, env, rows)
    observation, failures = env.read_policy_rows(space, rows)
    if failures:
        for slot in failures:
            active[slot] = False
            needs_refill.add(slot)
        return rows[active[rows]], observation
    return rows, observation


def _sample_frozen_actions(
    inference: Inference,
    numerics: CollectionSession,
    observation: PolicyRows,
    *,
    execution_rows: int | None,
) -> np.ndarray:
    """Sample actions from a frozen opponent using `CollectionSession`'s RNG & precision."""
    with torch.no_grad():
        from manabot.backends.torch.collection import CollectionScope

        scope = CollectionScope(numerics, inference.policy, inference)
        return scope.sample(
            observation, Profiler(), execution_rows=execution_rows
        ).actions


def _build_packed_agent_batch(
    observations: list[PolicyRow],
    behavior_steps: list[PackedActions],
    slot_rows: Sequence[tuple[int, list[_FinalizedRow]]],
    frozen_obs: list[PolicyRow],
    capacity: int,
) -> RolloutBatch:
    rows: list[_FinalizedRow] = []
    spans: list[TrajectorySpan] = []
    for seat, stream in slot_rows:
        start = len(rows)
        for stop, item in enumerate(stream, start + 1):
            if item.done or item.bootstrap_index is not None:
                spans.append(TrajectorySpan(start, stop, seat, item.bootstrap_index))
                start = stop
        assert start == len(rows) + len(stream), (
            f"unclosed trajectory tail in seat {seat}: {start} != {len(rows) + len(stream)}"
        )
        rows.extend(stream)
    if not rows:
        raise RuntimeError("learning agent collected zero transitions")
    # Compact frozen bootstrap observations to only those referenced by this agent.
    used_indices = sorted(
        {s.bootstrap_index for s in spans if s.bootstrap_index is not None}
    )
    if used_indices:
        remap = {old: new for new, old in enumerate(used_indices)}
        next_obs = PolicyRows(tuple(frozen_obs[i] for i in used_indices), capacity)
        spans = [
            replace(s, bootstrap_index=remap[s.bootstrap_index])
            if s.bootstrap_index is not None
            else s
            for s in spans
        ]
    else:
        next_obs = PolicyRows((), capacity)
    next_done = np.zeros(len(used_indices), dtype=bool)
    pending = [r.pending for r in rows]
    shape = (len(rows), 1)
    indexes = np.asarray([p.obs_row for p in pending], dtype=np.int64)
    return RolloutBatch(
        observation_selection=PolicyRows(
            tuple(observations[p.obs_row] for p in pending), capacity
        ),
        clock_readings=np.asarray([p.clocks for p in pending], dtype=np.int64).reshape(
            *shape, len(ENGINE_CLOCKS)
        ),
        actions=np.asarray([p.action for p in pending], dtype=np.int64).reshape(shape),
        logprobs=np.asarray([p.logprob for p in pending], dtype=np.float32).reshape(
            shape
        ),
        rewards=np.asarray([r.reward for r in rows], dtype=np.float32).reshape(shape),
        dones=np.asarray([r.done for r in rows], dtype=bool).reshape(shape),
        values=np.asarray([p.value for p in pending], dtype=np.float32).reshape(shape),
        next_obs=next_obs,
        next_done=next_done,
        action_data=PackedActions._gather(behavior_steps, indexes),
        outcome_probabilities=(
            np.asarray(
                [p.outcome_probabilities for p in pending], dtype=np.float32
            ).reshape(*shape, 3)
            if pending[0].outcome_probabilities is not None
            else None
        ),
        trajectories=tuple(spans),
    )


# ---------------------------------------------------------------------------
# Loop 1: Pure 1-seat Pool League (Stage 1 Specialists & Stage 2A Generalist)


@dataclass
class _PoolEntry:
    name: str
    deck_profile: int
    is_self: bool
    fixed_share: float | None
    policy: Policy | None = None
    inference: Inference | None = None
    winrate_ema: float = 0.5
    games: int = 0
    wins: float = 0.0
    active: bool = True


def _compute_pool_shares(
    entries: Sequence[_PoolEntry],
    *,
    pfsp_power: float,
    uniform_floor: float,
) -> list[float]:
    shares = [0.0] * len(entries)
    fixed_total = 0.0
    dynamic_indices: list[int] = []
    for idx, entry in enumerate(entries):
        if not entry.active:
            continue
        if entry.fixed_share is not None:
            shares[idx] = entry.fixed_share
            fixed_total += entry.fixed_share
        else:
            dynamic_indices.append(idx)
    remaining = max(0.0, 1.0 - fixed_total)
    if dynamic_indices and remaining > 0.0:
        w = pfsp_weights(
            [entries[i].winrate_ema for i in dynamic_indices],
            power=pfsp_power,
            uniform_floor=uniform_floor,
        )
        for idx, weight in zip(dynamic_indices, w, strict=True):
            shares[idx] = remaining * weight
    elif remaining > 0.0 and fixed_total > 0.0:
        # No active dynamic opponents yet (e.g. before first lag snapshot): renormalize fixed.
        scale = 1.0 / fixed_total
        shares = [s * scale for s in shares]
    return shares


def pool_league(
    league: PoolLeague,
    run: TrainingRun,
    *,
    updates: int,
) -> Path:
    """Run durable 1-seat training against a PFSP-sampled opponent pool."""
    settings = league.self_play
    assert isinstance(settings.learning, DampedPolicyLearning)
    num_envs = settings.streams
    num_steps = settings.transitions
    space = settings.policy_space
    capacity = space.settings.max_actions
    learner_seat = np.arange(num_envs, dtype=np.int64) % 2

    with device_settings(settings), ExitStack() as stack:
        learner, ema = create(settings, seed=run.seed)
        counts = Counts()
        rng = np.random.default_rng(run.seed + MINIBATCH_SEED)
        numerics = CollectionSession(
            device=settings.device,
            seed=run.seed + COLLECTION_SEED,
            precision=settings.precision,
        )

        # Build static opponent pool entries + reusable lagged ring buffer slots.
        # Large multi-opponent pools on 22 GiB CUDA cards offload opponent policies and
        # EMA to CPU during the backward pass and skip per-opponent Inductor graphs.
        external_pool_size = (
            sum(1 for spec in league.opponents if spec.checkpoint is not None)
            + league.max_lagged
        )
        offload_opponents = settings.device == "cuda" and external_pool_size > 2
        entries: list[_PoolEntry] = []
        for spec in league.opponents:
            if spec.checkpoint is None:
                entries.append(
                    _PoolEntry(
                        name=spec.name,
                        deck_profile=spec.deck_profile,
                        is_self=True,
                        fixed_share=spec.fixed_share,
                    )
                )
            else:
                opp_policy, opp_inf = _load_frozen_policy(
                    spec.checkpoint, settings, compiled=not offload_opponents
                )
                stack.callback(opp_inf.close)
                entries.append(
                    _PoolEntry(
                        name=spec.name,
                        deck_profile=spec.deck_profile,
                        is_self=False,
                        fixed_share=spec.fixed_share,
                        policy=opp_policy,
                        inference=opp_inf,
                    )
                )
        lag_indices: list[int] = []
        lag_init_device = "cpu" if offload_opponents else settings.device
        for slot_i in range(league.max_lagged):
            lag_policy = deepcopy(ema if ema is not None else learner.agent)
            lag_policy = lag_policy.to(lag_init_device).requires_grad_(False).eval()
            lag_inf = (
                Inference(lag_policy, compiled=False)
                if offload_opponents
                else fixed_inference(
                    lag_policy, torch.device(settings.device), settings.precision
                )
            )
            stack.callback(lag_inf.close)
            lag_indices.append(len(entries))
            entries.append(
                _PoolEntry(
                    name=f"lag-{slot_i}",
                    deck_profile=league.lag_deck_profile,
                    is_self=False,
                    fixed_share=None,
                    policy=lag_policy,
                    inference=lag_inf,
                    active=False,
                )
            )
        next_lag_slot = 0

        # Register durable Etude state restore/export so Colab restarts resume cleanly.
        def restore_state(folder: Path) -> None:
            nonlocal next_lag_slot
            state_file = folder / "league_state.pt"
            if not state_file.exists():
                return
            payload = torch.load(
                state_file,
                map_location=settings.device,
                weights_only=False,
            )
            learner.agent.load_state_dict(payload["model"])
            learner.optimizer.load_state_dict(payload["optimizer"])
            if ema is not None and payload.get("ema") is not None:
                ema.load_state_dict(payload["ema"])
            restored_counts = Counts.model_validate(payload["counts"])
            for field_name in Counts.model_fields:
                setattr(counts, field_name, getattr(restored_counts, field_name))
            rng.bit_generator.state = payload["rng"]
            numerics.restore_rng(
                payload["numerics_rng"].to(device="cpu", dtype=torch.uint8)
            )
            next_lag_slot = int(payload.get("next_lag_slot", 0))
            for entry, saved_entry in zip(
                entries, payload.get("entries", ()), strict=False
            ):
                entry.winrate_ema = float(saved_entry["winrate_ema"])
                entry.games = int(saved_entry["games"])
                entry.wins = float(saved_entry["wins"])
                entry.active = bool(saved_entry["active"])
            for idx, state_dict in payload.get("lag_weights", {}).items():
                target = entries[int(idx)]
                assert target.policy is not None and target.inference is not None
                if target.active:
                    target.policy.to(settings.device)
                target.policy.load_state_dict(state_dict)
                target.inference.close()

        def export_state(folder: Path) -> None:
            lag_weights = {
                idx: {
                    k: v.detach().cpu()
                    for k, v in entries[idx].policy.state_dict().items()  # type: ignore[union-attr]
                }
                for idx in lag_indices
                if entries[idx].active
            }
            torch.save(
                {
                    "model": {
                        k: v.detach().cpu()
                        for k, v in learner.agent.state_dict().items()
                    },
                    "optimizer": learner.optimizer.state_dict(),
                    "ema": (
                        {k: v.detach().cpu() for k, v in ema.state_dict().items()}
                        if ema is not None
                        else None
                    ),
                    "counts": counts.model_dump(mode="json"),
                    "rng": rng.bit_generator.state,
                    "numerics_rng": numerics.snapshot_rng().cpu(),
                    "next_lag_slot": next_lag_slot,
                    "entries": [
                        {
                            "name": e.name,
                            "winrate_ema": e.winrate_ema,
                            "games": e.games,
                            "wins": e.wins,
                            "active": e.active,
                        }
                        for e in entries
                    ],
                    "lag_weights": lag_weights,
                },
                folder / "league_state.pt",
            )

        run.resume(export=export_state, restore=restore_state, extra=counts)

        # Allocate initial streams and open profiled VectorEnv.
        shares = _compute_pool_shares(
            entries, pfsp_power=league.pfsp_power, uniform_floor=league.uniform_floor
        )
        pending_opp = list(allocate_paired_streams(num_envs, shares))
        active_opp = list(pending_opp)
        slot_profiles = [
            (league.learner_deck_profile, entries[opp_idx].deck_profile)
            for opp_idx in active_opp
        ]
        env, buffers = _open_profiled_env(
            settings,
            league.routing,
            slot_profiles,
            seed=run.seed + COLLECTION_SEED + counts.updates,
        )
        stack.callback(env.close)

        def publish_milestone() -> Path:
            raw_path = run.out / policy_path(counts.updates, "raw")
            raw_path.parent.mkdir(parents=True, exist_ok=True)
            published = write_policy(
                learner.agent, settings, counts, raw_path, "raw", seed=run.seed
            )
            if ema is not None:
                ema_path = write_policy(
                    ema,
                    settings,
                    counts,
                    run.out / policy_path(counts.updates, "ema"),
                    "ema",
                    seed=run.seed,
                )
                if settings.checkpoint_weights == "ema":
                    published = ema_path
            run.checkpoint(published, updates=counts.updates, **clocks(counts))
            return published

        if counts.updates == 0:
            run.log(
                {
                    "model/parameters": learner.agent.parameter_count,
                    "model/feedforward_dim": settings.policy.feedforward_dim,
                },
                updates=0,
                **clocks(counts),
            )
            publish_milestone()

        run.save(export=export_state)

        streams: list[list[_FinalizedRow]] = [[] for _ in range(num_envs)]
        pending_rows: list[_PendingRow | None] = [None] * num_envs
        game_start_rows = [0] * num_envs
        game_actions = [0] * num_envs
        needs_refill: set[int] = set()
        last_published = run.out / policy_path(
            counts.updates, "ema" if ema is not None else "raw"
        )

        for update in run.steps("updates", to=updates):
            if run.should_stop:
                raise Stopped()
            started = perf_counter()
            step_transitions = counts.learner_transitions

            # Refresh PFSP stream assignments for newly dealt games.
            shares = _compute_pool_shares(
                entries,
                pfsp_power=league.pfsp_power,
                uniform_floor=league.uniform_floor,
            )
            pending_opp = list(allocate_paired_streams(num_envs, shares))
            env._set_slot_weight_profiles(
                [
                    (league.learner_deck_profile, entries[opp_idx].deck_profile)
                    for opp_idx in pending_opp
                ]
            )

            observations: list[PolicyRow] = []
            behavior_steps: list[PackedActions] = []
            update_games = 0
            update_env_decisions = 0
            update_errors = 0

            # 1-seat exact-quota collection under frozen behavior scope.
            with numerics.scope(learner.agent) as learner_scope:
                while True:
                    if run.should_stop:
                        raise Stopped()
                    acting = np.asarray(env.current_agent_indices(), dtype=np.int64)
                    active = np.array([len(s) < num_steps for s in streams], dtype=bool)
                    learning = active & (acting == learner_seat) & (acting >= 0)
                    for row in np.flatnonzero(learning):
                        r = int(row)
                        if pending_rows[r] is not None:
                            streams[r].append(
                                _FinalizedRow(pending_rows[r], 0.0, False)
                            )
                            pending_rows[r] = None
                    active = np.array([len(s) < num_steps for s in streams], dtype=bool)
                    if not active.any():
                        break
                    if needs_refill:
                        refill = sorted(r for r in needs_refill if active[r])
                        if refill:
                            env.load_slots_into_buffers(
                                [SlotLoad.fresh(r) for r in refill],
                                isolated=settings.game_errors is not None,
                            )
                            for r in refill:
                                needs_refill.discard(r)
                                active_opp[r] = pending_opp[r]
                                game_start_rows[r] = len(streams[r])
                                game_actions[r] = 0
                            acting = np.asarray(
                                env.current_agent_indices(), dtype=np.int64
                            )
                    actions = np.zeros(num_envs, dtype=np.int64)
                    learner_turn = acting == learner_seat
                    l_rows = np.flatnonzero(active & learner_turn)
                    o_rows = np.flatnonzero(active & ~learner_turn)

                    if len(l_rows):
                        l_rows, l_obs = _read_active_rows(
                            env,
                            space,
                            l_rows,
                            active,
                            needs_refill,
                            settings.game_errors,
                        )
                    if len(l_rows):
                        sampled = learner_scope.sample(
                            l_obs, Profiler(), execution_rows=settings.collection_rows
                        )
                        first = len(observations)
                        observations.extend(l_obs.inputs)
                        behavior_steps.append(
                            PackedActions.pack(
                                l_obs, sampled.log_probabilities, validator=numerics
                            )
                        )
                        clks = np.asarray(
                            env._acting_player_clocks(l_rows.tolist()), dtype=np.int64
                        )
                        acts = sampled.actions
                        for j, row in enumerate(l_rows):
                            r = int(row)
                            pending_rows[r] = _PendingRow(
                                obs_row=first + j,
                                action=int(acts[j]),
                                logprob=float(sampled.logprobs[j]),
                                value=float(sampled.values[j]),
                                clocks=clks[j],
                                outcome_probabilities=(
                                    None
                                    if sampled.outcomes is None
                                    else sampled.outcomes[j].copy()
                                ),
                            )
                        actions[l_rows] = acts

                    if len(o_rows):
                        # Group opponent rows by their active opponent policy.
                        by_opp: dict[int, list[int]] = {}
                        for row in o_rows:
                            r = int(row)
                            by_opp.setdefault(active_opp[r], []).append(r)
                        for opp_idx, slot_list in by_opp.items():
                            arr = np.asarray(slot_list, dtype=np.intp)
                            arr, o_obs = _read_active_rows(
                                env,
                                space,
                                arr,
                                active,
                                needs_refill,
                                settings.game_errors,
                            )
                            if not len(arr):
                                continue
                            entry = entries[opp_idx]
                            if entry.is_self:
                                opp_acts = learner_scope.opponent_actions(
                                    o_obs, execution_rows=settings.collection_rows
                                )
                            else:
                                assert entry.inference is not None
                                opp_acts = _sample_frozen_actions(
                                    entry.inference,
                                    numerics,
                                    o_obs,
                                    execution_rows=settings.collection_rows,
                                )
                            actions[arr] = opp_acts

                    if not active.any():
                        continue
                    update_env_decisions += int(active.sum())
                    if settings.game_errors is not None:
                        env.step_isolated_into_buffers(
                            actions.tolist(), active.tolist()
                        )
                    else:
                        env.step_into_buffers(actions.tolist(), active.tolist())

                    done = active & (
                        (buffers["terminated"] > 0) | (buffers["truncated"] > 0)
                    )
                    infos = (
                        env.get_last_info()
                        if settings.game_errors is not None or done.any()
                        else []
                    )
                    failed = np.zeros(num_envs, dtype=bool)
                    if settings.game_errors is not None:
                        for row in np.flatnonzero(active):
                            r = int(row)
                            game_actions[r] += 1
                            if (
                                "game_error" in infos[r]
                                or buffers["truncated"][r]
                                or (
                                    not done[r]
                                    and game_actions[r]
                                    >= settings.game_errors.max_game_actions
                                )
                            ):
                                failed[r] = True
                                done[r] = False
                                update_errors += 1
                                # Discard only the failed game's unlearned rows.
                                del streams[r][game_start_rows[r] :]
                                pending_rows[r] = None
                                needs_refill.add(r)
                    for row in np.flatnonzero(done):
                        r = int(row)
                        winner = infos[r].get("winner_index")
                        winner = int(winner) if winner is not None else None
                        if winner is None:
                            reward = 0.0
                            score = 0.5
                        elif winner == int(learner_seat[r]):
                            reward = 1.0
                            score = 1.0
                        else:
                            reward = -1.0
                            score = 0.0
                        if pending_rows[r] is not None:
                            streams[r].append(
                                _FinalizedRow(pending_rows[r], reward, True)
                            )
                            pending_rows[r] = None
                        update_games += 1
                        entry = entries[active_opp[r]]
                        entry.games += 1
                        entry.wins += score
                        entry.winrate_ema = (
                            1.0 - league.ema_alpha
                        ) * entry.winrate_ema + league.ema_alpha * score
                        needs_refill.add(r)

            # Build rectangular exact-quota batch [num_steps, num_envs] with live next_obs.
            assert all(len(s) == num_steps for s in streams)
            assert all(p is None for p in pending_rows)
            rect_rows = [row for t in zip(*streams, strict=True) for row in t]
            pending_flat = [r.pending for r in rect_rows]
            dones_arr = np.asarray([r.done for r in rect_rows], dtype=bool).reshape(
                num_steps, num_envs
            )
            next_done = dones_arr[-1].copy()
            tail = [observations[p.obs_row] for p in pending_flat[-num_envs:]]
            live_cols = np.flatnonzero(~next_done)
            if len(live_cols):
                if settings.game_errors is not None:
                    live_obs, cut_failures = env.read_policy_rows(space, live_cols)
                    surviving_cols = [
                        int(c) for c in live_cols if int(c) not in cut_failures
                    ]
                    for col, item in zip(surviving_cols, live_obs.inputs, strict=True):
                        tail[col] = item
                    for failed_col in cut_failures:
                        next_done[failed_col] = True
                        needs_refill.add(failed_col)
                else:
                    live_obs = vector_rows(space, env, live_cols)
                    for col, item in zip(live_cols, live_obs.inputs, strict=True):
                        tail[int(col)] = item
            indexes = np.asarray([p.obs_row for p in pending_flat], dtype=np.int64)
            batch = RolloutBatch(
                observation_selection=PolicyRows(
                    tuple(observations[p.obs_row] for p in pending_flat), capacity
                ),
                clock_readings=np.asarray(
                    [p.clocks for p in pending_flat], dtype=np.int64
                ).reshape(num_steps, num_envs, len(ENGINE_CLOCKS)),
                actions=np.asarray(
                    [p.action for p in pending_flat], dtype=np.int64
                ).reshape(num_steps, num_envs),
                logprobs=np.asarray(
                    [p.logprob for p in pending_flat], dtype=np.float32
                ).reshape(num_steps, num_envs),
                rewards=np.asarray(
                    [r.reward for r in rect_rows], dtype=np.float32
                ).reshape(num_steps, num_envs),
                dones=dones_arr,
                values=np.asarray(
                    [p.value for p in pending_flat], dtype=np.float32
                ).reshape(num_steps, num_envs),
                next_obs=PolicyRows(tuple(tail), capacity),
                next_done=next_done,
                action_data=PackedActions._gather(behavior_steps, indexes),
                outcome_probabilities=(
                    np.asarray(
                        [p.outcome_probabilities for p in pending_flat],
                        dtype=np.float32,
                    ).reshape(num_steps, num_envs, 3)
                    if pending_flat[0].outcome_probabilities is not None
                    else None
                ),
            )
            for s in streams:
                s.clear()
            for r in range(num_envs):
                game_start_rows[r] = 0
            del observations, behavior_steps

            collect_seconds = perf_counter() - started
            learn_started = perf_counter()

            effective_learning = (
                league.entropy_pulse.apply(
                    settings.learning, learner_transitions=step_transitions
                )
                if league.entropy_pulse is not None
                else settings.learning
            )
            if offload_opponents:
                for entry in entries:
                    if not entry.is_self and entry.active and entry.policy is not None:
                        entry.policy.to("cpu")
                if ema is not None:
                    ema.to("cpu")
            if settings.device == "cuda":
                torch.cuda.empty_cache()
            try:
                metrics = update_damped_iteration(
                    learner,
                    batch,
                    effective_learning,
                    update,
                    bootstrap_agent=learner.agent,
                    learner_transitions=step_transitions,
                )
            finally:
                del batch
                if settings.device == "cuda":
                    torch.cuda.empty_cache()
                if offload_opponents:
                    if ema is not None:
                        ema.to(settings.device)
                    for entry in entries:
                        if not entry.is_self and entry.active and entry.policy is not None:
                            entry.policy.to(settings.device)
            if ema is not None:
                update_ema(ema, learner.agent, ema_decay(settings.learning, update - 1))

            # Update lagged generalist ring buffer on cadence (reusing Policy slots!).
            if league.lag_every > 0 and lag_indices and update % league.lag_every == 0:
                slot_idx = lag_indices[next_lag_slot % len(lag_indices)]
                next_lag_slot += 1
                source_policy = ema if ema is not None else learner.agent
                target_entry = entries[slot_idx]
                assert (
                    target_entry.policy is not None
                    and target_entry.inference is not None
                )
                target_entry.policy.to(settings.device)
                target_entry.policy.load_state_dict(source_policy.state_dict())
                target_entry.inference.close()
                target_entry.active = True
                target_entry.winrate_ema = 0.5

            elapsed = perf_counter() - started
            learn_seconds = perf_counter() - learn_started
            batch_rows = num_steps * num_envs
            counts.updates = update
            counts.training_seconds += elapsed
            counts.games += update_games
            counts.environment_decisions += update_env_decisions
            counts.learner_transitions += batch_rows
            counts.optimizer_updates += int(
                metrics.get("numerical", {}).get("optimizer_steps", 0)
            )
            counts.optimizer_exposures += int(metrics.get("optimizer_exposures", 0))

            row_metrics: dict[str, object] = (
                metric_row(metrics)
                | {f"coordinates/{k}": v for k, v in counts.coordinates().items()}
                | resource_metrics(settings.device)
                | {
                    "time/collection_seconds": collect_seconds,
                    "time/learning_seconds": learn_seconds,
                    "time/update_seconds": elapsed,
                    "league/update_games": update_games,
                    "league/update_errors": update_errors,
                }
            )
            for idx, entry in enumerate(entries):
                row_metrics[f"league/opp/{entry.name}/share"] = shares[idx]
                row_metrics[f"league/opp/{entry.name}/winrate_ema"] = entry.winrate_ema
                row_metrics[f"league/opp/{entry.name}/games"] = entry.games
            run.log(row_metrics, updates=update, **clocks(counts))
            runtime.reset_peak_memory(settings.device)
            run.save()

            if is_checkpoint(settings, update):
                last_published = publish_milestone()

        if not is_checkpoint(settings, counts.updates):
            last_published = publish_milestone()
        return last_published


# ---------------------------------------------------------------------------
# Loop 2: Symmetric 1-Seat-Per-Learner Co-Evolution (Stage 2B)


@dataclass
class _PairSlot:
    a: int
    b: int
    winrate_a_ema: float = 0.5
    games: int = 0


def coevolution_league(
    league: CoevolutionLeague,
    run: TrainingRun,
    *,
    updates: int,
) -> dict[str, Path]:
    """Train K specialists simultaneously via symmetric 1-seat-per-learner games."""
    settings = league.self_play
    assert isinstance(settings.learning, DampedPolicyLearning)
    num_envs = settings.streams
    k_agents = len(league.agents)
    # Target transitions per specialist per update; total pool target = K * target_per_agent.
    # At streams=256, transitions=64, K=3 -> 16,384 transitions per specialist (49,152 total).
    target_per_agent = num_envs * settings.transitions
    pool_target = k_agents * target_per_agent
    space = settings.policy_space
    capacity = space.settings.max_actions

    pairs: list[_PairSlot] = []
    cross_indices: list[int] = []
    mirror_indices: list[int] = []
    for i in range(k_agents):
        for j in range(i, k_agents):
            idx = len(pairs)
            pairs.append(_PairSlot(a=i, b=j))
            if i == j:
                mirror_indices.append(idx)
            else:
                cross_indices.append(idx)

    def pair_shares() -> list[float]:
        shares = [0.0] * len(pairs)
        if mirror_indices and league.self_mirror_prob > 0.0:
            per_mirror = league.self_mirror_prob / len(mirror_indices)
            for idx in mirror_indices:
                shares[idx] = per_mirror
        cross_mass = 1.0 - sum(shares)
        if cross_indices:
            # Weight cross-pairs by worst-side loss pressure (hardness for the lagging specialist).
            hardness = [
                min(pairs[idx].winrate_a_ema, 1.0 - pairs[idx].winrate_a_ema)
                for idx in cross_indices
            ]
            weights = pfsp_weights(
                hardness,
                power=league.pfsp_power,
                uniform_floor=league.uniform_floor,
            )
            for idx, w in zip(cross_indices, weights, strict=True):
                shares[idx] = cross_mass * w
        return shares

    def stream_seat_agents(pair_owners: Sequence[int]) -> list[tuple[int, int]]:
        seat_agents: list[tuple[int, int]] = []
        for row, p_idx in enumerate(pair_owners):
            pair = pairs[p_idx]
            if row % 2 == 0:
                seat_agents.append((pair.a, pair.b))
            else:
                seat_agents.append((pair.b, pair.a))
        return seat_agents

    with device_settings(settings), ExitStack() as stack:
        learners: list[Learner[Policy]] = []
        emas: list[Policy | None] = []
        for idx, agent_spec in enumerate(league.agents):
            agent_settings = settings.model_copy(
                update={"pretrained": agent_spec.pretrained}
            )
            learner_i, ema_i = create(agent_settings, seed=run.seed + idx * 101)
            learners.append(learner_i)
            emas.append(ema_i)

        counts = Counts()
        rng = np.random.default_rng(run.seed + MINIBATCH_SEED)
        numerics = CollectionSession(
            device=settings.device,
            seed=run.seed + COLLECTION_SEED,
            precision=settings.precision,
        )

        def restore_state(folder: Path) -> None:
            state_file = folder / "coev_state.pt"
            if not state_file.exists():
                return
            payload = torch.load(
                state_file,
                map_location=settings.device,
                weights_only=False,
            )
            for i in range(k_agents):
                learners[i].agent.load_state_dict(payload["models"][i])
                learners[i].optimizer.load_state_dict(payload["optimizers"][i])
                if emas[i] is not None and payload["emas"][i] is not None:
                    emas[i].load_state_dict(payload["emas"][i])  # type: ignore[union-attr]
            restored_counts = Counts.model_validate(payload["counts"])
            for field_name in Counts.model_fields:
                setattr(counts, field_name, getattr(restored_counts, field_name))
            rng.bit_generator.state = payload["rng"]
            numerics.restore_rng(
                payload["numerics_rng"].to(device="cpu", dtype=torch.uint8)
            )
            for pair, saved_pair in zip(pairs, payload.get("pairs", ()), strict=False):
                pair.winrate_a_ema = float(saved_pair["winrate_a_ema"])
                pair.games = int(saved_pair["games"])

        def export_state(folder: Path) -> None:
            torch.save(
                {
                    "models": [
                        {
                            k: v.detach().cpu()
                            for k, v in learner_i.agent.state_dict().items()
                        }
                        for learner_i in learners
                    ],
                    "optimizers": [
                        learner_i.optimizer.state_dict() for learner_i in learners
                    ],
                    "emas": [
                        (
                            {k: v.detach().cpu() for k, v in e.state_dict().items()}
                            if e is not None
                            else None
                        )
                        for e in emas
                    ],
                    "counts": counts.model_dump(mode="json"),
                    "rng": rng.bit_generator.state,
                    "numerics_rng": numerics.snapshot_rng().cpu(),
                    "pairs": [
                        {"winrate_a_ema": p.winrate_a_ema, "games": p.games}
                        for p in pairs
                    ],
                },
                folder / "coev_state.pt",
            )

        run.resume(export=export_state, restore=restore_state, extra=counts)

        shares = pair_shares()
        pending_pairs = list(allocate_paired_streams(num_envs, shares))
        active_pairs = list(pending_pairs)
        active_seats = stream_seat_agents(active_pairs)
        slot_profiles = [
            (
                league.agents[pairs[p_idx].a].deck_profile,
                league.agents[pairs[p_idx].b].deck_profile,
            )
            for p_idx in active_pairs
        ]
        env, buffers = _open_profiled_env(
            settings,
            league.routing,
            slot_profiles,
            seed=run.seed + COLLECTION_SEED + counts.updates,
        )
        stack.callback(env.close)

        def publish_milestones() -> dict[str, Path]:
            published: dict[str, Path] = {}
            out_dir = run.out / "policies"
            out_dir.mkdir(parents=True, exist_ok=True)
            for idx, agent_spec in enumerate(league.agents):
                raw_path = (
                    out_dir / f"{counts.updates:08d}-{agent_spec.name}-raw.safetensors"
                )
                path = write_policy(
                    learners[idx].agent,
                    settings,
                    counts,
                    raw_path,
                    "raw",
                    seed=run.seed,
                )
                ema_i = emas[idx]
                if ema_i is not None:
                    ema_path = (
                        out_dir
                        / f"{counts.updates:08d}-{agent_spec.name}-ema.safetensors"
                    )
                    ema_path = write_policy(
                        ema_i, settings, counts, ema_path, "ema", seed=run.seed
                    )
                    if settings.checkpoint_weights == "ema":
                        path = ema_path
                role = f"policy-{agent_spec.name}"
                run.checkpoint(
                    path, role=role, updates=counts.updates, **clocks(counts)
                )
                if idx == 0:
                    run.checkpoint(
                        path, role="policy", updates=counts.updates, **clocks(counts)
                    )
                published[agent_spec.name] = path
            return published

        last_published: dict[str, Path] = {}
        if counts.updates == 0:
            run.log(
                {
                    "model/parameters": learners[0].agent.parameter_count,
                    "model/agents": k_agents,
                },
                updates=0,
                **clocks(counts),
            )
            last_published = publish_milestones()

        run.save(export=export_state)

        needs_refill: set[int] = set()
        game_actions = [0] * num_envs

        for update in run.steps("updates", to=updates):
            if run.should_stop:
                raise Stopped()
            started = perf_counter()
            step_transitions = counts.learner_transitions

            shares = pair_shares()
            pending_pairs = list(allocate_paired_streams(num_envs, shares))
            env._set_slot_weight_profiles(
                [
                    (
                        league.agents[pairs[p_idx].a].deck_profile,
                        league.agents[pairs[p_idx].b].deck_profile,
                    )
                    for p_idx in pending_pairs
                ]
            )

            # Per-agent trajectory buckets: each slot = (2*row + seat), owned by active_seats[row][seat].
            # A stream only switches pair on refill, so a game's owner is immutable for its lifetime.
            agent_obs: list[list[PolicyRow]] = [[] for _ in range(k_agents)]
            agent_behavior: list[list[PackedActions]] = [[] for _ in range(k_agents)]
            agent_slot_rows: list[list[tuple[int, list[_FinalizedRow]]]] = [
                [] for _ in range(k_agents)
            ]
            current_game_rows: list[list[_FinalizedRow]] = [
                [] for _ in range(2 * num_envs)
            ]
            pending_rows: list[_PendingRow | None] = [None] * (2 * num_envs)
            agent_row_counts = [0] * k_agents
            update_games = 0
            update_env_decisions = 0
            update_errors = 0

            with ExitStack() as scopes:
                agent_scopes = [
                    scopes.enter_context(numerics.scope(learner_i.agent))
                    for learner_i in learners
                ]
                while True:
                    if run.should_stop:
                        raise Stopped()
                    total_live = sum(agent_row_counts) + sum(
                        p is not None for p in pending_rows
                    )
                    remaining = pool_target - total_live
                    if remaining <= 0:
                        break
                    acting = np.asarray(env.current_agent_indices(), dtype=np.int64)
                    if remaining >= num_envs:
                        active = np.ones(num_envs, dtype=bool)
                    else:
                        active = np.zeros(num_envs, dtype=bool)
                        active[:remaining] = True

                    for row in np.flatnonzero(active & (acting >= 0)):
                        r = int(row)
                        seat = int(acting[r])
                        slot = 2 * r + seat
                        if pending_rows[slot] is not None:
                            owner = active_seats[r][seat]
                            current_game_rows[slot].append(
                                _FinalizedRow(pending_rows[slot], 0.0, False)
                            )
                            pending_rows[slot] = None
                            agent_row_counts[owner] += 1

                    if needs_refill:
                        refill = sorted(r for r in needs_refill if active[r])
                        if refill:
                            env.load_slots_into_buffers(
                                [SlotLoad.fresh(r) for r in refill],
                                isolated=settings.game_errors is not None,
                            )
                            for r in refill:
                                needs_refill.discard(r)
                                active_pairs[r] = pending_pairs[r]
                                pair = pairs[active_pairs[r]]
                                active_seats[r] = (
                                    (pair.a, pair.b) if r % 2 == 0 else (pair.b, pair.a)
                                )
                                game_actions[r] = 0
                            acting = np.asarray(
                                env.current_agent_indices(), dtype=np.int64
                            )

                    actions = np.zeros(num_envs, dtype=np.int64)
                    # Route each active stream to its acting seat's live learning agent.
                    by_agent: dict[int, list[int]] = {}
                    for row in np.flatnonzero(active & (acting >= 0)):
                        r = int(row)
                        owner = active_seats[r][int(acting[r])]
                        by_agent.setdefault(owner, []).append(r)

                    for owner, row_list in by_agent.items():
                        arr = np.asarray(row_list, dtype=np.intp)
                        arr, obs = _read_active_rows(
                            env, space, arr, active, needs_refill, settings.game_errors
                        )
                        if not len(arr):
                            continue
                        sampled = agent_scopes[owner].sample(
                            obs, Profiler(), execution_rows=settings.collection_rows
                        )
                        first = len(agent_obs[owner])
                        agent_obs[owner].extend(obs.inputs)
                        agent_behavior[owner].append(
                            PackedActions.pack(
                                obs, sampled.log_probabilities, validator=numerics
                            )
                        )
                        clks = np.asarray(
                            env._acting_player_clocks(arr.tolist()), dtype=np.int64
                        )
                        acts = sampled.actions
                        for j, row in enumerate(arr):
                            r = int(row)
                            slot = 2 * r + int(acting[r])
                            pending_rows[slot] = _PendingRow(
                                obs_row=first + j,
                                action=int(acts[j]),
                                logprob=float(sampled.logprobs[j]),
                                value=float(sampled.values[j]),
                                clocks=clks[j],
                                outcome_probabilities=(
                                    None
                                    if sampled.outcomes is None
                                    else sampled.outcomes[j].copy()
                                ),
                            )
                        actions[arr] = acts

                    if not active.any():
                        continue
                    update_env_decisions += int(active.sum())
                    if settings.game_errors is not None:
                        env.step_isolated_into_buffers(
                            actions.tolist(), active.tolist()
                        )
                    else:
                        env.step_into_buffers(actions.tolist(), active.tolist())

                    done = active & (
                        (buffers["terminated"] > 0) | (buffers["truncated"] > 0)
                    )
                    infos = (
                        env.get_last_info()
                        if settings.game_errors is not None or done.any()
                        else []
                    )
                    if settings.game_errors is not None:
                        for row in np.flatnonzero(active):
                            r = int(row)
                            game_actions[r] += 1
                            if (
                                "game_error" in infos[r]
                                or buffers["truncated"][r]
                                or (
                                    not done[r]
                                    and game_actions[r]
                                    >= settings.game_errors.max_game_actions
                                )
                            ):
                                done[r] = False
                                update_errors += 1
                                for seat in (0, 1):
                                    slot = 2 * r + seat
                                    owner = active_seats[r][seat]
                                    agent_row_counts[owner] -= len(
                                        current_game_rows[slot]
                                    )
                                    current_game_rows[slot].clear()
                                    pending_rows[slot] = None
                                needs_refill.add(r)

                    for row in np.flatnonzero(done):
                        r = int(row)
                        winner = infos[r].get("winner_index")
                        winner = int(winner) if winner is not None else None
                        for seat in (0, 1):
                            slot = 2 * r + seat
                            owner = active_seats[r][seat]
                            seat_reward = (
                                0.0
                                if winner is None
                                else 1.0
                                if winner == seat
                                else -1.0
                            )
                            if pending_rows[slot] is not None:
                                current_game_rows[slot].append(
                                    _FinalizedRow(pending_rows[slot], seat_reward, True)
                                )
                                pending_rows[slot] = None
                                agent_row_counts[owner] += 1
                            if current_game_rows[slot]:
                                agent_slot_rows[owner].append(
                                    (seat, list(current_game_rows[slot]))
                                )
                                current_game_rows[slot].clear()
                        update_games += 1
                        pair = pairs[active_pairs[r]]
                        pair.games += 1
                        if pair.a != pair.b:
                            seat_of_a = 0 if r % 2 == 0 else 1
                            score_a = (
                                0.5
                                if winner is None
                                else 1.0
                                if winner == seat_of_a
                                else 0.0
                            )
                            pair.winrate_a_ema = (
                                1.0 - league.ema_alpha
                            ) * pair.winrate_a_ema + league.ema_alpha * score_a
                        needs_refill.add(r)

            # Freeze cut bootstraps for any live games carrying pending decisions.
            frozen_obs: list[PolicyRow] = []
            for seat in (0, 1):
                open_rows = [
                    r for r in range(num_envs) if pending_rows[2 * r + seat] is not None
                ]
                if not open_rows:
                    continue
                players: list[int | None] = [None] * num_envs
                for r in open_rows:
                    players[r] = seat
                _, selected, failures = read_vector_for_players(space, env, players)
                surviving = [r for r in open_rows if r not in failures]
                for r in failures:
                    slot = 2 * r + seat
                    owner = active_seats[r][seat]
                    agent_row_counts[owner] -= len(current_game_rows[slot])
                    current_game_rows[slot].clear()
                    pending_rows[slot] = None
                    needs_refill.add(r)
                first_frozen = len(frozen_obs)
                frozen_obs.extend(selected.inputs)
                for offset, r in enumerate(surviving):
                    slot = 2 * r + seat
                    owner = active_seats[r][seat]
                    current_game_rows[slot].append(
                        _FinalizedRow(
                            pending_rows[slot],
                            0.0,
                            False,
                            bootstrap_index=first_frozen + offset,
                        )
                    )
                    pending_rows[slot] = None
                    agent_row_counts[owner] += 1
            # Flush remaining partial trajectories from open games into their owners.
            for r in range(num_envs):
                for seat in (0, 1):
                    slot = 2 * r + seat
                    if current_game_rows[slot]:
                        owner = active_seats[r][seat]
                        agent_slot_rows[owner].append(
                            (seat, list(current_game_rows[slot]))
                        )
                        current_game_rows[slot].clear()

            collect_seconds = perf_counter() - started
            learn_started = perf_counter()

            effective_learning = (
                league.entropy_pulse.apply(
                    settings.learning, learner_transitions=step_transitions
                )
                if league.entropy_pulse is not None
                else settings.learning
            )

            # Sequentially update each specialist on its own strictly on-policy batch.
            if settings.device == "cuda":
                torch.cuda.empty_cache()
            row_metrics: dict[str, object] = {}
            total_batch_rows = 0
            opt_steps = 0
            opt_exposures = 0
            for idx, agent_spec in enumerate(league.agents):
                if not agent_slot_rows[idx]:
                    continue
                batch = _build_packed_agent_batch(
                    agent_obs[idx],
                    agent_behavior[idx],
                    agent_slot_rows[idx],
                    frozen_obs,
                    capacity,
                )
                n_rows = int(batch.actions.size)
                total_batch_rows += n_rows
                metrics = update_damped_iteration(
                    learners[idx],
                    batch,
                    effective_learning,
                    update,
                    bootstrap_agent=learners[idx].agent,
                    learner_transitions=step_transitions // k_agents,
                )
                del batch
                if settings.device == "cuda":
                    torch.cuda.empty_cache()
                ema_i = emas[idx]
                if ema_i is not None:
                    update_ema(
                        ema_i,
                        learners[idx].agent,
                        ema_decay(settings.learning, update - 1),
                    )
                opt_steps += int(metrics.get("numerical", {}).get("optimizer_steps", 0))
                opt_exposures += int(metrics.get("optimizer_exposures", 0))
                flat = metric_row(metrics)
                if idx == 0:
                    row_metrics.update(flat)
                row_metrics[f"coev/{agent_spec.name}/rows"] = n_rows
                for key in ("entropy", "value_loss", "policy_loss"):
                    if key in flat:
                        row_metrics[f"coev/{agent_spec.name}/{key}"] = flat[key]

            del agent_obs, agent_behavior, agent_slot_rows, frozen_obs

            elapsed = perf_counter() - started
            learn_seconds = perf_counter() - learn_started
            counts.updates = update
            counts.training_seconds += elapsed
            counts.games += update_games
            counts.environment_decisions += update_env_decisions
            counts.learner_transitions += total_batch_rows
            counts.optimizer_updates += opt_steps
            counts.optimizer_exposures += opt_exposures

            row_metrics.update(
                {f"coordinates/{k}": v for k, v in counts.coordinates().items()}
            )
            row_metrics.update(resource_metrics(settings.device))
            row_metrics.update(
                {
                    "time/collection_seconds": collect_seconds,
                    "time/learning_seconds": learn_seconds,
                    "time/update_seconds": elapsed,
                    "league/update_games": update_games,
                    "league/update_errors": update_errors,
                }
            )
            for idx, pair in enumerate(pairs):
                label = f"{league.agents[pair.a].name}_vs_{league.agents[pair.b].name}"
                row_metrics[f"coev/pair/{label}/share"] = shares[idx]
                row_metrics[f"coev/pair/{label}/games"] = pair.games
                if pair.a != pair.b:
                    row_metrics[f"coev/pair/{label}/winrate_a_ema"] = pair.winrate_a_ema
            run.log(row_metrics, updates=update, **clocks(counts))
            runtime.reset_peak_memory(settings.device)
            run.save()

            if is_checkpoint(settings, update):
                last_published = publish_milestones()

        if not is_checkpoint(settings, counts.updates):
            last_published = publish_milestones()
        return last_published
