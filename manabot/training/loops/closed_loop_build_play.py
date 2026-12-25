"""Unified matched-compute Build<->Play training loop for Stage 2 Test 1.

Supports four arms on the exact same wall-clock active-seconds budget:
1. `sequential`: frozen 9-set RL pilot + trainable `CatalogTokens` deckbuilder
   (`CardSetModel` + `V_deck` + builder-owned `CardRulesEncoder` initialized
   from the frozen pilot) trained on whole-deck game outcomes + masked-deck
   auxiliary loss with `5!` WUBRG color-permutation symmetry.
2. `closed-loop-warm`: warm-started from the same 9-set RL pilot, co-training
   pilot, builder, `V_deck`, and the **shared** `BoardEncoder` `CatalogTokens`
   weights jointly while mixing agent-built decks (`BuiltDecks`, `eps=0.25`)
   back into RL self-play.
3. `cold-global-loop`: identical closed loop starting both pilot and builder
   from random weights (`u0`).
4. `yardstick-21d`: diagnostic control (frozen pilot + `CardSetModel` over 21D
   `deck_stats + colored_sources`, strictly isolated from the three
   purely-learned `CatalogTokens` arms).

Internal module (off `PUBLIC_MODULES`, zero changes to published `SelfPlay`).
"""

from __future__ import annotations

from collections.abc import Mapping, Sequence
from contextlib import ExitStack, nullcontext
from dataclasses import dataclass
import json
from pathlib import Path
from time import perf_counter
from typing import Any, Literal

from etude.stopping import Stopped
from etude.train.tracking import TrainingRun
import numpy as np
from pydantic import Field
import torch
from torch import Tensor

from manabot.backends.torch import runtime
from manabot.backends.torch.arrays import from_numpy, on_device, to_numpy
from manabot.backends.torch.checkpoint import (
    load_policy,
    save_policy,
    seed as seed_torch,
)
from manabot.backends.torch.deck_builder import (
    CardRulesEncoder,
    CardSetModel,
    DeckBuilderConfig,
    WubrgCardBatch,
    build_yardstick_21d_vectors,
    deck_builder_rl_loss,
    masked_deck_aux_loss,
    rollout_deck_builds,
    save_deck_builder,
)
from manabot.backends.torch.learner import Learner, update_ema
from manabot.backends.torch.policy import Inference, Policy
from manabot.backends.torch.precision import forward_precision
from manabot.belief.deck_belief import FormatCards, format_cards
from manabot.env.decision_settings import DecisionSettings
from manabot.infra.files import atomic_json
from manabot.infra.identity import StrictModel
from manabot.policy.config import PolicyConfig
from manabot.policy.rows import PolicySpace, step_buffers
from manabot.pools import Pool, Population
from manabot.recipes.limited_pools import deck as pool_human_deck, limited_format
from manabot.training.built_decks import (
    NUM_WUBRG_PERMS,
    BuiltDecksBuffer,
    LimitedBuildBatch,
    deck_diagnostics,
    install_mixed_training_decks,
)
from manabot.training.decks import UniformDecks
from manabot.training.learning import (
    DampedPolicyLearning,
    LearnerDecisionSchedule,
    Precision,
    WsdSchedule,
    ema_decay,
    recommended_training_precision,
)
from manabot.training.loops.self_play import (
    Counts,
    SelfPlay,
    clocks,
    game_attempts,
    resource_metrics,
    self_play_collector,
    step as self_play_step,
)
from manabot.training.rollout.collection import close_collector
from manabot.training.state.game_errors import GameErrorPolicy
import managym

ArmKind = Literal[
    "sequential",
    "closed-loop-warm",
    "cold-global-loop",
    "yardstick-21d",
]


class ClosedLoopConfig(StrictModel):
    """Complete settings for one matched-compute Build<->Play training run."""

    arm: ArmKind
    policy: PolicyConfig
    builder: DeckBuilderConfig = Field(default_factory=DeckBuilderConfig)
    device: Literal["cpu", "mps", "cuda"] = "cuda"
    precision: Precision | None = None
    active_seconds: float = Field(default=14_400.0, gt=0.0)
    max_cycles: int = Field(default=10_000, ge=1)
    checkpoint_every_seconds: float = Field(default=3600.0, gt=0.0)

    # Builder cycle parameters
    pools_per_cycle: int = Field(default=16, ge=1)
    builds_per_pool: int = Field(default=2, ge=1)
    human_opponents_per_pool: int = Field(default=2, ge=1)
    arena_max_steps: int = Field(default=4000, ge=50)
    build_temperature: float = Field(default=1.0, gt=0.0)
    builder_epochs: int = Field(default=2, ge=1)
    builder_step_subsample: int = Field(default=16, ge=1)
    builder_lr: float = Field(default=3e-4, gt=0.0)
    encoder_lr: float = Field(default=3e-5, gt=0.0)
    aux_steps_per_cycle: int = Field(default=4, ge=0)
    aux_batch_size: int = Field(default=64, ge=2)

    # Play RL self-play parameters (used by closed-loop-warm and cold-global-loop)
    play_updates_per_cycle: int = Field(default=1, ge=0)
    built_decks_eps: float = Field(default=0.25, ge=0.0, lt=1.0)
    built_decks_capacity_per_set: int = Field(default=64, ge=1)
    streams: int = Field(default=128, ge=2)
    transitions_per_stream: int = Field(default=64, ge=1)
    workers: int = Field(default=2, ge=1)
    threads: int = Field(default=2, ge=1)
    rows: int = Field(default=512, ge=1)
    pilot_lr: float = Field(default=3e-5, gt=0.0)
    pilot_tau_scale: float = Field(default=0.00786271, gt=0.0)
    pilot_tau_power: float = Field(default=0.0, ge=0.0)
    schedule_transitions: int = Field(default=160_000_000, ge=1)
    max_grad_norm: float = Field(default=1.0, gt=0.0)

    @property
    def resolved_precision(self) -> Precision:
        if self.precision is not None:
            return self.precision
        return recommended_training_precision(self.device, self.policy)

    @property
    def updates_pilot(self) -> bool:
        return self.arm in ("closed-loop-warm", "cold-global-loop")


# ---------------------------------------------------------------------------
# Fast batched arena for scoring built decks under a live/frozen pilot


def _eval_precision_for(
    precision: Precision, device: str
) -> Literal["float32", "bf16"]:
    if precision == "bf16" and device in ("cuda", "mps"):
        return "bf16"
    return "float32"


# ---------------------------------------------------------------------------
# Deterministic deck building helper (used by eval referees & smoke)


@torch.no_grad()
def build_decks_for_pools(
    builder: CardSetModel,
    card_encoder: CardRulesEncoder | None,
    pools: Sequence[Pool | managym.CardPool | Mapping[str, int]],
    *,
    device: str | torch.device = "cpu",
    batch_size: int = 32,
    greedy: bool = True,
    temperature: float = 0.2,
    seed: int = 0,
) -> list[managym.Deck]:
    """Build complete legal Limited decks for `pools` using `Limited.available`/`can_stop`."""
    dev = torch.device(device)
    was_builder_train = builder.training
    builder.eval()
    was_enc_train = card_encoder.training if card_encoder is not None else False
    if card_encoder is not None:
        card_encoder.eval()
    gen = torch.Generator(device=dev)
    gen.manual_seed(seed)

    built: list[managym.Deck] = []
    try:
        for start in range(0, len(pools), batch_size):
            chunk = pools[start : start + batch_size]
            batch = LimitedBuildBatch.from_pools(
                chunk, max_cards=builder.config.max_cards
            )
            if builder.config.card_encoder_mode == "yardstick_21d":
                unique_vecs = build_yardstick_21d_vectors(batch.unique_def_ids, dev)
            else:
                assert card_encoder is not None
                unique_vecs = card_encoder.encode_definitions(
                    batch.unique_def_ids, perm_id=0
                )
            traj = rollout_deck_builds(
                builder,
                unique_vecs,
                batch,
                temperature=temperature,
                greedy=greedy,
                generator=gen,
                verify=True,
            )
            built.extend(traj.decks)
    finally:
        if was_builder_train:
            builder.train()
        if card_encoder is not None and was_enc_train:
            card_encoder.train()
    return built


# ---------------------------------------------------------------------------
# Auxiliary masked-deck dataset cache per set


@dataclass(frozen=True)
class _SetAuxData:
    population: Population
    cards: FormatCards
    wubrg_file: WubrgCardBatch | None
    yardstick_file: Tensor | None
    deck_matrix: np.ndarray  # int32 [N_decks, F]


def _prepare_set_aux_data(
    train_pools_by_set: Mapping[Population, Sequence[Pool]],
    *,
    catalog_encoder_mode: bool,
    device: torch.device,
) -> dict[Population, _SetAuxData]:
    out: dict[Population, _SetAuxData] = {}
    for pop, pools in train_pools_by_set.items():
        if not pools:
            continue
        cards = format_cards(limited_format(pop))
        name_to_col = {name: i for i, name in enumerate(cards.names)}
        rows: list[np.ndarray] = []
        for pool in pools:
            vec = np.zeros(len(cards.names), dtype=np.int32)
            valid = True
            for name, cnt in pool.human_build.items():
                col = name_to_col.get(name)
                if col is None:
                    valid = False
                    break
                vec[col] += int(cnt)
            if valid and vec.sum() >= 10:
                rows.append(vec)
        if not rows:
            continue
        defs = tuple(int(c) for c in cards.columns)
        if catalog_encoder_mode:
            from manabot.policy.input import program_catalog

            wubrg_file = WubrgCardBatch.prepare(defs, program_catalog(), device)
            yardstick_file = None
        else:
            wubrg_file = None
            yardstick_file = build_yardstick_21d_vectors(defs, device)
        out[pop] = _SetAuxData(
            population=pop,
            cards=cards,
            wubrg_file=wubrg_file,
            yardstick_file=yardstick_file,
            deck_matrix=np.stack(rows, axis=0),
        )
    return out


# ---------------------------------------------------------------------------
# Main matched-compute training loop


def _make_play_settings(
    config: ClosedLoopConfig,
    human_by_set: Mapping[Population, Sequence[tuple[str, managym.Deck]]],
) -> SelfPlay:
    """Build `SelfPlay` settings for the Play RL phase of Arms 2 and 3."""
    decks: list[managym.Deck] = []
    entry_ids: list[str] = []
    group_sizes: list[int] = []
    for pop in human_by_set:
        items = human_by_set[pop]
        if not items:
            continue
        for eid, d in items:
            decks.append(d)
            entry_ids.append(eid)
        group_sizes.append(len(items))

    deck_source = UniformDecks(
        decks=tuple(decks),
        entry_ids=tuple(entry_ids),
        sampling="uniform-independent-v1",
        decklists="closed",
        group_sizes=tuple(group_sizes),
    )

    if config.arm == "closed-loop-warm":
        # Low plateau LR with 5-minibatch warmup matching post_plateau_exit.
        learning = DampedPolicyLearning(
            gradient="damped_policy",
            decision_schedule=LearnerDecisionSchedule(
                transitions=config.schedule_transitions
            ),
            warmup_transitions=5 * 256,
            wsd_schedule=WsdSchedule(
                peak_lr=config.pilot_lr,
                final_lr=config.pilot_lr,
            ),
            tau_scale=config.pilot_tau_scale,
            tau_power=config.pilot_tau_power,
            advantage_quantile=0.75,
            min_advantage=0.01,
            minibatch_rows=256,
            epochs=1,
            logit_z_loss=1e-4,
            ema=0.99,
            ema_warmup=True,
        )
    else:
        # Cold Global Loop uses standing tla-v4 decision-indexed schedule from u0.
        learning = DampedPolicyLearning(
            gradient="damped_policy",
            decision_schedule=LearnerDecisionSchedule(
                transitions=config.schedule_transitions
            ),
            tau_scale=0.1,
            advantage_quantile=0.75,
            min_advantage=0.01,
            minibatch_rows=256,
            epochs=1,
            logit_z_loss=1e-4,
            ema=0.99,
            ema_warmup=True,
        )

    return SelfPlay(
        deck_source=deck_source,
        decisions=DecisionSettings(max_actions=64, action_overflow="first-legal"),
        policy=config.policy,
        learning=learning,
        device=config.device,
        streams=config.streams,
        threads=config.threads,
        transitions=config.transitions_per_stream,
        batch_closure="exact-quota",
        workers=config.workers,
        precision=config.resolved_precision,
        collection_rows=config.rows,
        bootstrap_rows=config.rows,
        learner_rows=config.rows,
        checkpoint_every=None,
        checkpoint_weights="ema",
        checkpoint_learner=False,
        game_errors=GameErrorPolicy(
            threshold=0.25,
            window=100,
            warmup=100,
            max_game_actions=40_000,
            recover_capacity=True,
            unreadable_threshold=0.01,
        ),
    )


def _export_checkpoints(
    run: TrainingRun,
    cycle: int,
    counts: Counts,
    pilot: Policy,
    space: PolicySpace,
    builder: CardSetModel,
    card_encoder: CardRulesEncoder | None,
    config: ClosedLoopConfig,
    sample_players: Sequence[managym.PlayerConfig],
) -> tuple[Path, Path]:
    policy_file = run.out / "policies" / f"{cycle:08d}-ema.safetensors"
    builder_file = run.out / "builders" / f"{cycle:08d}-builder.safetensors"
    latest_builder = run.out / "builders" / "latest-builder.safetensors"

    save_policy(
        pilot,
        space,
        policy_file,
        player_configs=None,
        extra={
            "arm": config.arm,
            "cycle": cycle,
            "training_seconds": counts.training_seconds,
            "learner_transitions": counts.learner_transitions,
        },
    )
    save_deck_builder(
        builder_file,
        builder,
        card_encoder=card_encoder,
        policy_config=config.policy,
        extra_meta={
            "arm": config.arm,
            "cycle": str(cycle),
            "training_seconds": f"{counts.training_seconds:.2f}",
        },
    )
    save_deck_builder(
        latest_builder,
        builder,
        card_encoder=card_encoder,
        policy_config=config.policy,
        extra_meta={
            "arm": config.arm,
            "cycle": str(cycle),
            "training_seconds": f"{counts.training_seconds:.2f}",
        },
    )
    run.checkpoint(policy_file, updates=cycle, **clocks(counts))
    return policy_file, builder_file


def run_closed_loop(
    config: ClosedLoopConfig,
    run: TrainingRun,
    train_pools_by_set: Mapping[Population, Sequence[Pool]],
    *,
    pretrained_pilot: Path | None = None,
) -> dict[str, Any]:
    """Run one matched-compute arm (`sequential`, `closed-loop-warm`, `cold-global-loop`, `yardstick-21d`)."""
    runtime.admit_execution(config.device)
    dev = torch.device(config.device)
    seed_torch(run.seed)
    rng = np.random.default_rng(run.seed)
    torch_gen = torch.Generator(device=dev)
    torch_gen.manual_seed(run.seed + 77)

    populations = tuple(pop for pop, pools in train_pools_by_set.items() if pools)
    if not populations:
        raise ValueError("train_pools_by_set must contain at least one playable set")

    human_by_set: dict[Population, list[tuple[str, managym.Deck]]] = {
        pop: [
            (f"human:{pop.lower()}:{pool.id}", pool_human_deck(pool))
            for pool in train_pools_by_set[pop]
        ]
        for pop in populations
    }
    sample_players = [
        human_by_set[populations[0]][0][1].player(),
        human_by_set[populations[0]][min(1, len(human_by_set[populations[0]]) - 1)][
            1
        ].player(),
    ]

    space = PolicySpace(
        DecisionSettings(max_actions=64, action_overflow="first-legal"),
        card_frames=config.policy.card_frames,
    )

    # 1. Initialize Pilot Policy (frozen for sequential/yardstick, trainable for closed-loop/cold).
    if (
        config.arm in ("sequential", "closed-loop-warm", "yardstick-21d")
        and pretrained_pilot is not None
    ):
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

    ema_pilot: Policy | None = None
    pilot_learner: Learner[Policy] | None = None
    play_settings: SelfPlay | None = None

    if config.updates_pilot:
        play_settings = _make_play_settings(config, human_by_set)
        ema_pilot = Policy.from_config(config.policy, space=space).to(dev)
        ema_pilot.load_state_dict(pilot.state_dict())
        ema_pilot.requires_grad_(False).eval()
        pilot_learner = Learner(
            pilot,
            config.device,
            minibatch_rows=play_settings.learning.minibatch_rows or 256,
            precision=config.resolved_precision,
            execution_rows=config.rows,
            bootstrap_rows=config.rows,
        )
    else:
        pilot.requires_grad_(False).eval()

    # 2. Initialize CardRulesEncoder & CardSetModel.
    is_yardstick = (
        config.arm == "yardstick-21d"
        or config.builder.card_encoder_mode == "yardstick_21d"
    )
    card_encoder: CardRulesEncoder | None = None
    if is_yardstick:
        builder_cfg = config.builder.model_copy(
            update={"card_encoder_mode": "yardstick_21d", "wubrg_symmetry": False}
        )
        card_input_dim = 21
    else:
        builder_cfg = config.builder.model_copy(
            update={"card_encoder_mode": "shared_catalog_tokens"}
        )
        card_input_dim = config.policy.width
        if config.updates_pilot:
            # Arm 2 & Arm 3: share the exact live BoardEncoder card-rules parameters with the pilot!
            card_encoder = CardRulesEncoder(config.policy, shared_board=pilot)
        else:
            # Arm 1 (Sequential): independent trainable copy initialized from frozen pilot!
            card_encoder = CardRulesEncoder.copy_from_board(pilot).to(dev)

    builder = CardSetModel(builder_cfg, card_input_dim=card_input_dim).to(dev)

    opt_groups: list[dict[str, Any]] = [
        {"params": list(builder.parameters()), "lr": config.builder_lr}
    ]
    if card_encoder is not None:
        opt_groups.append(
            {"params": list(card_encoder.parameters()), "lr": config.encoder_lr}
        )
    builder_optimizer = torch.optim.AdamW(opt_groups, weight_decay=1e-2)

    built_buffer = BuiltDecksBuffer(
        populations=populations,
        capacity_per_set=config.built_decks_capacity_per_set,
    )
    aux_data = _prepare_set_aux_data(
        train_pools_by_set,
        catalog_encoder_mode=not is_yardstick,
        device=dev,
    )

    counts = Counts()
    cycle = 0
    next_checkpoint_sec = config.checkpoint_every_seconds
    resume_every_sec = min(900.0, config.checkpoint_every_seconds)
    next_resume_sec = resume_every_sec

    # Resume from saved state if present.
    resume_path = run.out / "resume_state.pt"
    buffer_path = run.out / "built_decks.json"
    if resume_path.is_file():
        saved = torch.load(resume_path, map_location=dev, weights_only=False)
        cycle = int(saved["cycle"])
        counts = Counts.model_validate(saved["counts"])
        next_checkpoint_sec = float(saved["next_checkpoint_sec"])
        next_resume_sec = counts.training_seconds + resume_every_sec
        builder.load_state_dict(saved["builder"])
        if card_encoder is not None and "card_encoder" in saved:
            card_encoder.load_state_dict(saved["card_encoder"])
        if config.updates_pilot and "pilot" in saved:
            pilot.load_state_dict(saved["pilot"])
            if ema_pilot is not None and "ema_pilot" in saved:
                ema_pilot.load_state_dict(saved["ema_pilot"])
            if pilot_learner is not None and "pilot_opt" in saved:
                pilot_learner.optimizer.load_state_dict(saved["pilot_opt"])
        builder_optimizer.load_state_dict(saved["builder_opt"])
        if buffer_path.is_file():
            built_buffer = BuiltDecksBuffer.from_state(
                json.loads(buffer_path.read_text(encoding="utf-8"))
            )

    if cycle == 0:
        export_pilot = ema_pilot if ema_pilot is not None else pilot
        _export_checkpoints(
            run,
            0,
            counts,
            export_pilot,
            space,
            builder,
            card_encoder,
            config,
            sample_players,
        )

    collector = None
    stack = ExitStack()
    try:
        if config.updates_pilot and play_settings is not None:
            failures, record_attempt, errors = stack.enter_context(
                game_attempts(play_settings, run, counts)
            )
            collector = self_play_collector(
                play_settings,
                seed=run.seed,
                start=cycle,
                learner_transitions=counts.learner_transitions,
                record_attempt=record_attempt,
                operation=failures.operation,
            )
            collector.game_error_state = errors
            install_mixed_training_decks(
                collector, human_by_set, built_buffer, built_eps=config.built_decks_eps
            )

        use_bf16 = config.resolved_precision == "bf16" and config.device in (
            "cuda",
            "mps",
        )
        amp_ctx = (
            (lambda: torch.autocast(device_type=config.device, dtype=torch.bfloat16))
            if use_bf16
            else nullcontext
        )

        last_metrics: dict[str, Any] = {}
        while (
            cycle < config.max_cycles
            and counts.training_seconds < config.active_seconds
        ):
            cycle_start = perf_counter()
            cycle += 1

            # --- Phase A: Sample balanced pools across sets & roll out complete 40-card decks ---
            selected_pools: list[Pool] = []
            selected_pops: list[Population] = []
            for i in range(config.pools_per_cycle):
                pop = populations[
                    (cycle * config.pools_per_cycle + i) % len(populations)
                ]
                pop_pools = train_pools_by_set[pop]
                chosen_pool = pop_pools[int(rng.integers(0, len(pop_pools)))]
                for _ in range(config.builds_per_pool):
                    selected_pools.append(chosen_pool)
                    selected_pops.append(pop)

            build_batch = LimitedBuildBatch.from_pools(
                selected_pools, max_cards=builder_cfg.max_cards
            )
            wubrg_build = (
                None
                if is_yardstick
                else WubrgCardBatch.prepare(
                    build_batch.unique_def_ids,
                    card_encoder.catalog,
                    dev,  # type: ignore[union-attr]
                )
            )
            build_perm_id = (
                int(rng.integers(0, NUM_WUBRG_PERMS))
                if (builder_cfg.wubrg_symmetry and not is_yardstick)
                else 0
            )

            build_t0 = perf_counter()
            builder.eval()
            if card_encoder is not None:
                card_encoder.eval()
            with torch.no_grad(), amp_ctx():
                if is_yardstick:
                    unique_vecs = build_yardstick_21d_vectors(
                        build_batch.unique_def_ids, dev
                    )
                else:
                    assert card_encoder is not None and wubrg_build is not None
                    unique_vecs = card_encoder.encode_wubrg(
                        wubrg_build, perm_id=build_perm_id
                    )
                traj = rollout_deck_builds(
                    builder,
                    unique_vecs,
                    build_batch,
                    temperature=config.build_temperature,
                    greedy=False,
                    generator=torch_gen,
                    verify=True,
                )
            build_rollout_s = perf_counter() - build_t0

            # Admit newly built decks into BuiltDecksBuffer for closed-loop Play RL.
            for pop in populations:
                pop_decks = [
                    d
                    for d, p in zip(traj.decks, selected_pops, strict=True)
                    if p == pop
                ]
                if pop_decks:
                    built_buffer.add(pop, pop_decks, tag_prefix=f"c{cycle}")

            # --- Phase B: Score built decks in real CRN-paired games under the pilot ---
            arena_t0 = perf_counter()
            k_builds = config.builds_per_pool
            sibling_scores, human_scores, arena_stats = _play_paired_arena(
                pilot,
                traj.decks,
                selected_pops,
                human_by_set,
                builds_per_pool=k_builds,
                human_opponents_per_pool=config.human_opponents_per_pool,
                space=space,
                device=config.device,
                precision=config.resolved_precision,
                num_slots=config.streams,
                threads=config.workers,
                max_steps=config.arena_max_steps,
                rng=rng,
            )
            arena_s = perf_counter() - arena_t0

            combined_outcomes = (
                0.5 * sibling_scores + 0.5 * human_scores
                if k_builds >= 2
                else human_scores
            )
            outcomes_t = from_numpy(combined_outcomes, dev)

            # --- Phase C: Update CardSetModel + V_deck + (shared/builder) CatalogTokens encoder ---
            learn_t0 = perf_counter()
            builder.train()
            if card_encoder is not None:
                card_encoder.train()

            rl_stats: dict[str, float] = {}
            aux_losses: list[float] = []
            for _ in range(config.builder_epochs):
                builder_optimizer.zero_grad(set_to_none=True)
                with amp_ctx():
                    if is_yardstick:
                        u_vecs = build_yardstick_21d_vectors(
                            build_batch.unique_def_ids, dev
                        )
                    else:
                        assert card_encoder is not None and wubrg_build is not None
                        u_vecs = card_encoder.encode_wubrg(
                            wubrg_build, perm_id=build_perm_id
                        )
                    rl_loss, rl_stats = deck_builder_rl_loss(
                        builder,
                        u_vecs,
                        traj,
                        outcomes_t,
                        builds_per_pool=k_builds,
                        step_subsample=config.builder_step_subsample,
                        rng=rng,
                    )
                    total_loss = rl_loss
                total_loss.backward()
                torch.nn.utils.clip_grad_norm_(
                    [p for g in opt_groups for p in g["params"]], config.max_grad_norm
                )
                builder_optimizer.step()

            # Auxiliary masked-deck / opponent-deck loss over legal card file with 5! WUBRG symmetry.
            aux_pops = tuple(aux_data.keys())
            if (
                aux_pops
                and config.aux_steps_per_cycle > 0
                and builder_cfg.aux_weight > 0.0
            ):
                for _ in range(config.aux_steps_per_cycle):
                    pop = aux_pops[int(rng.integers(0, len(aux_pops)))]
                    ds = aux_data[pop]
                    n_rows = len(ds.deck_matrix)
                    idx = rng.integers(
                        0, n_rows, size=min(config.aux_batch_size, n_rows)
                    )
                    aux_perm = (
                        int(rng.integers(0, NUM_WUBRG_PERMS))
                        if (builder_cfg.wubrg_symmetry and not is_yardstick)
                        else 0
                    )
                    builder_optimizer.zero_grad(set_to_none=True)
                    with amp_ctx():
                        if is_yardstick:
                            assert ds.yardstick_file is not None
                            file_vecs = ds.yardstick_file
                        else:
                            assert (
                                card_encoder is not None and ds.wubrg_file is not None
                            )
                            file_vecs = card_encoder.encode_wubrg(
                                ds.wubrg_file, perm_id=aux_perm
                            )
                        a_loss, a_val = masked_deck_aux_loss(
                            builder, file_vecs, ds.deck_matrix[idx], rng=rng
                        )
                        (builder_cfg.aux_weight * a_loss).backward()
                    torch.nn.utils.clip_grad_norm_(
                        [p for g in opt_groups for p in g["params"]],
                        config.max_grad_norm,
                    )
                    builder_optimizer.step()
                    aux_losses.append(a_val)

            build_learn_s = perf_counter() - learn_t0
            if config.device == "cuda":
                torch.cuda.empty_cache()

            # --- Phase D (Arms 2 & 3 only): Closed-loop Play RL with BuiltDecks (eps=0.25) ---
            play_row: dict[str, Any] = {}
            roster_metrics: dict[str, float] = {}
            play_s = 0.0
            if (
                config.updates_pilot
                and config.play_updates_per_cycle > 0
                and collector is not None
                and pilot_learner is not None
                and play_settings is not None
            ):
                roster_metrics = install_mixed_training_decks(
                    collector,
                    human_by_set,
                    built_buffer,
                    built_eps=config.built_decks_eps,
                )
                play_t0 = perf_counter()
                for _ in range(config.play_updates_per_cycle):
                    play_row = self_play_step(
                        play_settings,
                        pilot_learner,
                        ema_pilot,
                        collector,
                        counts,
                        rng,
                        out=run.out,
                    )
                play_s = perf_counter() - play_t0
                if config.device == "cuda":
                    torch.cuda.empty_cache()
            else:
                # For sequential / yardstick, advance shared clocks cleanly.
                counts.updates += 1
                counts.learner_transitions += int(traj.active.sum().item())
                counts.games += int(arena_stats.get("arena/games", 0.0))

            # Add build phase active seconds (play_row already added Play RL active seconds).
            build_active_s = build_rollout_s + arena_s + build_learn_s
            counts.training_seconds += build_active_s
            # Also update EMA after builder updates to shared CatalogTokens encoder.
            if ema_pilot is not None and play_settings is not None:
                update_ema(
                    ema_pilot,
                    pilot,
                    ema_decay(play_settings.learning, counts.ema_updates()),
                )

            # Compute V_deck correlation with realized outcomes.
            with torch.no_grad():
                init_v = to_numpy(traj.values[-1])
            v_corr = 0.0
            if (
                len(init_v) >= 2
                and np.std(init_v) > 1e-6
                and np.std(combined_outcomes) > 1e-6
            ):
                v_corr = float(np.corrcoef(init_v, combined_outcomes)[0, 1])

            row: dict[str, Any] = {
                "arm/cycle": float(cycle),
                "build/win_vs_human": float(0.5 * (human_scores.mean() + 1.0)),
                "build/win_vs_sibling": float(0.5 * (sibling_scores.mean() + 1.0)),
                "build/v_deck_corr": v_corr,
                "aux/masked_deck_loss": float(np.mean(aux_losses))
                if aux_losses
                else 0.0,
                "time/build_rollout": build_rollout_s,
                "time/build_arena": arena_s,
                "time/build_learn": build_learn_s,
                "time/play_rl": play_s,
                "time/cycle_total": perf_counter() - cycle_start,
                "coordinates/training_seconds": counts.training_seconds,
                "coordinates/learner_transitions": float(counts.learner_transitions),
                "coordinates/games": float(counts.games),
                **rl_stats,
                **deck_diagnostics(traj.decks),
                **arena_stats,
                **roster_metrics,
                **resource_metrics(config.device),
            }
            if play_row:
                for key in (
                    "loss/value",
                    "loss/policy",
                    "policy/entropy",
                    "policy/clip_fraction",
                ):
                    if key in play_row:
                        row[f"play/{key}"] = play_row[key]
            runtime.reset_peak_memory(config.device)

            run.log(row, updates=cycle, **clocks(counts))
            last_metrics = row

            # Periodic milestone checkpoints & durable resume state.
            stopping = bool(run.should_stop)
            should_ckpt = (
                counts.training_seconds >= next_checkpoint_sec
                or counts.training_seconds >= config.active_seconds
                or cycle >= config.max_cycles
                or stopping
            )
            if should_ckpt:
                export_pilot = ema_pilot if ema_pilot is not None else pilot
                _export_checkpoints(
                    run,
                    cycle,
                    counts,
                    export_pilot,
                    space,
                    builder,
                    card_encoder,
                    config,
                    sample_players,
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
                    counts=counts,
                    next_checkpoint_sec=next_checkpoint_sec,
                    builder=builder,
                    card_encoder=card_encoder,
                    pilot=pilot if config.updates_pilot else None,
                    ema_pilot=ema_pilot,
                    pilot_learner=pilot_learner,
                    builder_optimizer=builder_optimizer,
                    built_buffer=built_buffer,
                )
            if stopping:
                raise Stopped("etude requested stop")
    finally:
        if collector is not None:
            close_collector(collector)
        stack.close()
    return last_metrics


@torch.no_grad()
def _play_paired_arena(
    pilot: Policy,
    built_decks: Sequence[managym.Deck],
    selected_pops: Sequence[Population],
    human_by_set: Mapping[Population, Sequence[tuple[str, managym.Deck]]],
    *,
    builds_per_pool: int,
    human_opponents_per_pool: int,
    space: PolicySpace,
    device: str,
    precision: Precision,
    num_slots: int,
    threads: int,
    max_steps: int,
    rng: np.random.Generator,
) -> tuple[np.ndarray, np.ndarray, dict[str, float]]:
    """Play seat-balanced sibling mirrors + CRN human-opponent games for every built deck."""
    num_builds = len(built_decks)
    num_pools = num_builds // builds_per_pool

    # Each game tuple: (seat0_deck, seat1_deck, seed, seat0_build_idx|None, seat1_build_idx|None)
    games: list[tuple[managym.Deck, managym.Deck, int, int | None, int | None]] = []
    for p_idx in range(num_pools):
        base = p_idx * builds_per_pool
        pop = selected_pops[base]
        pop_humans = human_by_set[pop]
        if builds_per_pool >= 2:
            mir_seed = int(rng.integers(1, 2**31 - 1))
            games.append(
                (built_decks[base], built_decks[base + 1], mir_seed, base, base + 1)
            )
            games.append(
                (built_decks[base + 1], built_decks[base], mir_seed, base + 1, base)
            )
        for _ in range(human_opponents_per_pool):
            _, h_deck = pop_humans[int(rng.integers(0, len(pop_humans)))]
            h_seed = int(rng.integers(1, 2**31 - 1))
            for b_off in range(builds_per_pool):
                b_idx = base + b_off
                games.append((built_decks[b_idx], h_deck, h_seed, b_idx, None))
                games.append((h_deck, built_decks[b_idx], h_seed, None, b_idx))

    sib_sum = np.zeros(num_builds, dtype=np.float64)
    sib_cnt = np.zeros(num_builds, dtype=np.int64)
    hum_sum = np.zeros(num_builds, dtype=np.float64)
    hum_cnt = np.zeros(num_builds, dtype=np.int64)

    was_training = pilot.training
    pilot.eval()
    eval_prec = _eval_precision_for(precision, device)
    dev = torch.device(device)
    torch_gen = torch.Generator(device=dev)
    torch_gen.manual_seed(int(rng.integers(1, 2**31 - 1)))

    slots = min(max(1, num_slots), len(games))
    vec = managym.VectorEnv(
        num_envs=slots,
        seed=int(rng.integers(1, 2**31 - 1)),
        skip_trivial=True,
        threads=threads,
    )
    buffers = step_buffers(slots)
    vec.set_step_outcomes(buffers)

    next_game = 0
    slot_game: list[
        tuple[managym.Deck, managym.Deck, int, int | None, int | None] | None
    ] = [None] * slots
    slot_steps = np.zeros(slots, dtype=np.int32)
    completed = 0
    decisions = 0
    capped = 0
    errored = 0

    def _game_setup(d0: managym.Deck, d1: managym.Deck) -> managym.GameSetup:
        return managym.GameSetup([d0.player(), d1.player()], decklists="closed")

    def _record(
        item: tuple[managym.Deck, managym.Deck, int, int | None, int | None],
        winner: int,
    ) -> None:
        nonlocal completed
        completed += 1
        _, _, _, b0, b1 = item
        s0_outcome = 1.0 if winner == 0 else (-1.0 if winner == 1 else 0.0)
        if b0 is not None and b1 is not None:
            sib_sum[b0] += s0_outcome
            sib_cnt[b0] += 1
            sib_sum[b1] -= s0_outcome
            sib_cnt[b1] += 1
        elif b0 is not None:
            hum_sum[b0] += s0_outcome
            hum_cnt[b0] += 1
        elif b1 is not None:
            hum_sum[b1] -= s0_outcome
            hum_cnt[b1] += 1

    init_setups: list[managym.GameSetup] = []
    init_seeds: list[int] = []
    for s in range(slots):
        item = games[next_game]
        next_game += 1
        slot_game[s] = item
        init_setups.append(_game_setup(item[0], item[1]))
        init_seeds.append(item[2])
    vec.reset_each_into_buffers(init_setups, seeds=init_seeds, isolated=True)

    inference = Inference(pilot, compiled=False)
    try:
        while any(g is not None for g in slot_game):
            while True:
                refills: list[managym.SlotLoad] = []
                winners = vec.winner_indices()
                infos = vec.get_last_info()
                for s in range(slots):
                    item = slot_game[s]
                    if item is None:
                        continue
                    err = bool(infos[s].get("game_error"))
                    term = bool(buffers["terminated"][s]) or bool(
                        buffers["truncated"][s]
                    )
                    over = slot_steps[s] >= max_steps
                    if err or term or over:
                        if err:
                            errored += 1
                            winner = -1
                        elif over and not term:
                            capped += 1
                            winner = -1
                        else:
                            winner = int(winners[s])
                        _record(item, winner)
                        slot_steps[s] = 0
                        if next_game < len(games):
                            nxt = games[next_game]
                            next_game += 1
                            slot_game[s] = nxt
                            refills.append(
                                managym.SlotLoad.fresh(
                                    s, _game_setup(nxt[0], nxt[1]), seed=nxt[2]
                                )
                            )
                        else:
                            slot_game[s] = None
                if not refills:
                    break
                vec.load_slots_into_buffers(refills, isolated=True)

            live = [s for s, g in enumerate(slot_game) if g is not None]
            if not live:
                break
            mask = [g is not None for g in slot_game]
            rows, failures = space.read_slots(vec, mask, space.settings.action_overflow)
            if failures:
                for bad_s in failures:
                    item = slot_game[bad_s]
                    if item is not None:
                        _record(item, -1)
                        slot_game[bad_s] = None
                        slot_steps[bad_s] = 0
                live = [s for s in live if s not in failures]
                if not live:
                    continue
                live_set = set(live)
                mask = [s in live_set for s in range(slots)]
                rows, _ = space.read_slots(vec, mask, space.settings.action_overflow)

            decisions += len(live)
            prepared = on_device(pilot.prepare(rows, inference=True), dev)
            with forward_precision(eval_prec, dev):
                logits, _ = inference.forward_distribution(prepared)
            logits = logits.float().masked_fill(~prepared.legal, -torch.inf)
            probs = torch.softmax(logits, dim=-1)
            sampled = torch.multinomial(
                probs, num_samples=1, generator=torch_gen
            ).squeeze(-1)
            chosen = to_numpy(sampled)

            actions = [0] * slots
            active_step = [False] * slots
            for idx, s in enumerate(live):
                actions[s] = int(chosen[idx])
                active_step[s] = True
                slot_steps[s] += 1
            vec.step_isolated_into_buffers(actions, active_step)
    finally:
        inference.close()
        if was_training:
            pilot.train()

    sibling_scores = np.divide(
        sib_sum, np.maximum(sib_cnt, 1), dtype=np.float64
    ).astype(np.float32)
    human_scores = np.divide(hum_sum, np.maximum(hum_cnt, 1), dtype=np.float64).astype(
        np.float32
    )
    return (
        sibling_scores,
        human_scores,
        {
            "arena/games": float(completed),
            "arena/decisions": float(decisions),
            "arena/capped": float(capped),
            "arena/errored": float(errored),
        },
    )


def _save_resume_state(
    resume_path: Path,
    buffer_path: Path,
    *,
    cycle: int,
    counts: Counts,
    next_checkpoint_sec: float,
    builder: CardSetModel,
    card_encoder: CardRulesEncoder | None,
    pilot: Policy | None,
    ema_pilot: Policy | None,
    pilot_learner: Learner[Policy] | None,
    builder_optimizer: torch.optim.Optimizer,
    built_buffer: BuiltDecksBuffer,
) -> None:
    payload: dict[str, Any] = {
        "cycle": cycle,
        "counts": counts.model_dump(mode="json"),
        "next_checkpoint_sec": next_checkpoint_sec,
        "builder": builder.state_dict(),
        "builder_opt": builder_optimizer.state_dict(),
    }
    if card_encoder is not None:
        payload["card_encoder"] = card_encoder.state_dict()
    if pilot is not None:
        payload["pilot"] = pilot.state_dict()
    if ema_pilot is not None:
        payload["ema_pilot"] = ema_pilot.state_dict()
    if pilot_learner is not None:
        payload["pilot_opt"] = pilot_learner.optimizer.state_dict()
    resume_path.parent.mkdir(parents=True, exist_ok=True)
    tmp = resume_path.with_suffix(".tmp")
    torch.save(payload, tmp)
    tmp.replace(resume_path)
    atomic_json(buffer_path, built_buffer.to_state())
