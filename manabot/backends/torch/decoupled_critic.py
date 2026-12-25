"""Torch decoupled long-horizon and asymmetric privileged critic heads.

Keeps Scene's standing GAE critic and actor updates intact while training a
decoupled long-horizon value head (`detached_mc`, `aux_mc_trunk`, or
`privileged_distill`) on uniform uncensored rollout rows. When exported as
`value.*` in portable policy milestones, Torch, MLX, Real-Game Value Lens, and
search read the decoupled long-horizon critic without any checkpoint schema
change.
"""

from __future__ import annotations

from collections.abc import Iterator
from contextlib import closing, contextmanager
from copy import deepcopy
from dataclasses import dataclass
import json
from pathlib import Path
from time import perf_counter

import numpy as np
import torch
from torch import Tensor, nn

from manabot.backends.torch import rl
from manabot.backends.torch.arrays import device_of, from_numpy, on_device, to_numpy
from manabot.backends.torch.checkpoint import policy_arrays
from manabot.backends.torch.policy import (
    CardRulesCache,
    EncodedBoard,
    Policy,
    layer_init,
)
from manabot.backends.torch.precision import forward_precision
from manabot.backends.torch.runtime import preserve_rng
from manabot.backends.torch.state import AdamState, capture_adam, restore_adam
from manabot.infra.files import atomic_json
from manabot.policy.checkpoint import read_safetensors, write_safetensors
from manabot.policy.input import InputBatch
from manabot.policy.prepare import Prepared
from manabot.policy.returns import TrajectoryBoundaries, transition_gae
from manabot.policy.rows import PolicyRows
from manabot.training.decoupled_critic import (
    DECOUPLED_STATE_FILE,
    DECOUPLED_WEIGHTS_FILE,
    DecoupledCriticConfig,
)
from manabot.training.learning import Precision
from manabot.training.rollout.collection import RolloutBatch, trajectory_boundaries


def build_value_mlp(width: int, *, uses_swiglu: bool) -> nn.Sequential:
    """Value MLP matching `Policy.value` parameter names and shapes exactly."""
    activation = nn.SiLU if uses_swiglu else nn.ReLU
    return nn.Sequential(
        layer_init(nn.Linear(3 * width, width)),
        activation(),
        layer_init(nn.Linear(width, 1), gain=0.01),
    )


class PrivilegedValueHead(nn.Module):
    """Asymmetric privileged value head over `(viewer_features, opponent_features)`.

    Initialized equal to the parent viewer value MLP via a zero-initialized
    opponent-hand residual branch so step 0 starts at parent calibration and
    smoothly learns the hidden-information correction from opponent hand cards.
    """

    def __init__(self, width: int, *, uses_swiglu: bool) -> None:
        super().__init__()
        activation = nn.SiLU if uses_swiglu else nn.ReLU
        self.base = build_value_mlp(width, uses_swiglu=uses_swiglu)
        self.residual = nn.Sequential(
            nn.LayerNorm(6 * width),
            layer_init(nn.Linear(6 * width, 2 * width)),
            activation(),
            layer_init(nn.Linear(2 * width, width)),
            activation(),
            nn.Linear(width, 1),
        )
        nn.init.zeros_(self.residual[-1].weight)
        nn.init.zeros_(self.residual[-1].bias)

    def forward(self, viewer_features: Tensor, opponent_features: Tensor) -> Tensor:
        joint = torch.cat((viewer_features, opponent_features), dim=-1)
        return self.base(viewer_features) + self.residual(joint)


def value_features(
    policy: Policy, graph: InputBatch[Tensor], encoded: EncodedBoard
) -> Tensor:
    """Scene critic readout input `[B, 3*W]` matching `Policy._readout`."""
    live = policy.value_node_activation(policy.value_node(encoded.nodes)).float()
    pooled = policy.pool_nodes(graph, live)
    return torch.cat(
        (
            pooled,
            encoded.nodes[graph.viewer_players],
            encoded.nodes[graph.turns],
        ),
        dim=1,
    )


def forward_with_value_features(
    policy: Policy, obs: Prepared[Tensor]
) -> tuple[Tensor, Tensor, Tensor]:
    """Differentiable policy forward also returning FP32 `value_features` `[B, 3*W]`."""
    programs = policy.encode_programs(obs.programs)
    graph = obs.graph
    encoded = policy.encode_batch(graph, programs, max(graph.node_lengths))
    offers = graph.offer_edges
    source = encoded.nodes[graph.edge_source[offers]]
    target = encoded.nodes[graph.edge_target[offers]]
    binding = encoded.bindings[offers]
    logits = policy.score(
        torch.cat((source, target, binding, source * binding), dim=1)
    ).squeeze(-1)
    features = value_features(policy, graph, encoded)
    with torch.autocast(features.device.type, enabled=False):
        value = policy.value(features).squeeze(-1)
    scores = logits.new_zeros(obs.legal.numel()).index_copy(0, obs.offer_slots, logits)
    return scores.view_as(obs.legal), value[:, None], features


@torch.no_grad()
def extract_value_features(
    policy: Policy,
    rows: PolicyRows,
    *,
    device: torch.device,
    precision: Precision,
    execution_rows: int,
    cache: CardRulesCache[Policy],
) -> Tensor:
    """Extract detached FP32 Scene `value_features` `[len(rows), 3*W]`."""
    width = 3 * policy.config.width
    if not len(rows):
        return torch.empty((0, width), dtype=torch.float32, device=device)
    parts: list[Tensor] = []
    step = max(1, execution_rows)
    for start in range(0, len(rows), step):
        chunk = rows.select(slice(start, min(len(rows), start + step)))
        prepared = on_device(
            policy.prepare(chunk, inference=True, allow_empty_actions=True), device
        )
        with forward_precision(precision, device):
            programs = policy.encode_programs(prepared.programs, cache)
            encoded = policy.encode_batch(
                prepared.graph, programs, max(prepared.graph.node_lengths)
            )
            features = value_features(policy, prepared.graph, encoded)
        parts.append(features.detach().to(dtype=torch.float32, copy=True))
        del prepared, programs, encoded, features
    return torch.cat(parts, dim=0) if len(parts) > 1 else parts[0]


@contextmanager
def frozen_parameters(module: nn.Module) -> Iterator[None]:
    """Disable parameter grads while preserving input-gradient propagation."""
    previous = [p.requires_grad for p in module.parameters()]
    for param in module.parameters():
        param.requires_grad_(False)
    try:
        yield
    finally:
        for param, flag in zip(module.parameters(), previous, strict=True):
            param.requires_grad_(flag)


@contextmanager
def temporary_value_head(model: Policy, replacement: nn.Sequential) -> Iterator[None]:
    """Temporarily replace `Policy.value` when serializing portable milestones."""
    original = model.value
    model.value = replacement
    try:
        yield
    finally:
        model.value = original


@dataclass
class DecoupledCriticTrainer:
    config: DecoupledCriticConfig
    aux_head: nn.Sequential
    ema_aux_head: nn.Sequential
    priv_head: PrivilegedValueHead | None
    optimizer: torch.optim.Adam
    rng: np.random.Generator
    steps: int = 0
    ema_updates: int = 0

    def export_module(self, weights: str) -> nn.Sequential:
        return self.ema_aux_head if weights == "ema" else self.aux_head


def _optimized_parameters(trainer: DecoupledCriticTrainer) -> dict[str, nn.Parameter]:
    params: dict[str, nn.Parameter] = {
        f"aux_head.{name}": param for name, param in trainer.aux_head.named_parameters()
    }
    if trainer.priv_head is not None:
        params.update(
            {
                f"priv_head.{name}": param
                for name, param in trainer.priv_head.named_parameters()
            }
        )
    return params


def create_decoupled_critic(
    config: DecoupledCriticConfig,
    policy: Policy,
    *,
    seed: int,
    device: str,
) -> DecoupledCriticTrainer:
    """Initialize decoupled critic heads from `policy.value` so warm starts begin calibrated."""
    width = policy.config.width
    uses_swiglu = policy.config.uses_swiglu
    with preserve_rng("cpu"):
        torch.manual_seed(seed + config.seed_offset)
        aux_head = build_value_mlp(width, uses_swiglu=uses_swiglu).to(device)
        aux_head.load_state_dict(
            {
                k: v.detach().to(device=device, dtype=torch.float32, copy=True)
                for k, v in policy.value.state_dict().items()
            }
        )
        ema_aux_head = deepcopy(aux_head).eval()
        for param in ema_aux_head.parameters():
            param.requires_grad_(False)
        priv_head: PrivilegedValueHead | None = None
        if config.mode == "privileged_distill":
            priv_head = PrivilegedValueHead(width, uses_swiglu=uses_swiglu).to(device)
            priv_head.base.load_state_dict(aux_head.state_dict())
    params = list(aux_head.parameters()) + (
        list(priv_head.parameters()) if priv_head is not None else []
    )
    optimizer = torch.optim.Adam(params, lr=config.learning_rate)
    rng = np.random.default_rng(seed + config.seed_offset + 1)
    return DecoupledCriticTrainer(
        config=config,
        aux_head=aux_head,
        ema_aux_head=ema_aux_head,
        priv_head=priv_head,
        optimizer=optimizer,
        rng=rng,
    )


def _update_ema(trainer: DecoupledCriticTrainer) -> None:
    trainer.ema_updates += 1
    decay = min(
        trainer.config.ema, (1.0 + trainer.ema_updates) / (10.0 + trainer.ema_updates)
    )
    with torch.no_grad():
        for ema_p, raw_p in zip(
            trainer.ema_aux_head.parameters(),
            trainer.aux_head.parameters(),
            strict=True,
        ):
            ema_p.mul_(decay).add_(raw_p, alpha=1.0 - decay)


@torch.no_grad()
def compute_mc_targets(
    trainer: DecoupledCriticTrainer,
    policy: Policy,
    batch: RolloutBatch,
    *,
    precision: Precision,
    execution_rows: int,
    opponent_next_obs: PolicyRows | None = None,
) -> tuple[np.ndarray, TrajectoryBoundaries]:
    """Compute long-horizon `mc_lambda` returns with self-bootstrapping at cuts.

    Terminal trajectories receive exact signed game outcomes `{-1, 0, +1}`.
    Exact-quota cuts bootstrap from the decoupled critic's own frozen prediction
    (or privileged critic when `privileged_distill`), clamped to `[-1, 1]`, so
    long grindy games are never dropped or length-biased.
    """
    boundaries = trajectory_boundaries(batch)
    device = device_of(policy)
    if boundaries.cuts.any():
        with closing(CardRulesCache(policy, compiled=False)) as cache:
            next_viewer = extract_value_features(
                policy,
                batch.next_obs,
                device=device,
                precision=precision,
                execution_rows=execution_rows,
                cache=cache,
            )
            if trainer.priv_head is not None:
                if opponent_next_obs is None or len(opponent_next_obs) != len(
                    batch.next_obs
                ):
                    raise ValueError(
                        "privileged_distill requires opponent_next_obs aligned with batch.next_obs"
                    )
                next_opp = extract_value_features(
                    policy,
                    opponent_next_obs,
                    device=device,
                    precision=precision,
                    execution_rows=execution_rows,
                    cache=cache,
                )
                bootstrap = trainer.priv_head(next_viewer, next_opp).squeeze(-1)
            else:
                bootstrap = trainer.aux_head(next_viewer).squeeze(-1)
        next_value = to_numpy(bootstrap.clamp(-1.0, 1.0).float())
    else:
        next_value = np.empty(0, dtype=np.float32)

    if trainer.config.mc_lambda == 1.0:
        # With gamma=1 and lambda=1, intermediate values cancel identically.
        baseline = np.zeros_like(batch.values)
    else:
        baseline = batch.values
    _, returns = transition_gae(
        batch.rewards,
        baseline,
        boundaries,
        next_value,
        gamma=1.0,
        lam=trainer.config.mc_lambda,
    )
    return returns.astype(np.float32, copy=False), boundaries


def _explained_variance(pred: np.ndarray, target: np.ndarray) -> float:
    var = float(np.var(target))
    if var <= 1e-12:
        return 0.0
    return float(1.0 - np.var(target - pred) / var)


def step_decoupled_critic(
    trainer: DecoupledCriticTrainer,
    policy: Policy,
    batch: RolloutBatch,
    *,
    mc_targets: np.ndarray,
    boundaries: TrajectoryBoundaries,
    precision: Precision,
    execution_rows: int,
    opponent_obs: PolicyRows | None = None,
) -> dict[str, float]:
    """Run one uncensored detached update step and return scalar diagnostics."""
    started = perf_counter()
    cfg = trainer.config
    device = device_of(policy)
    total_rows = batch.actions.size
    if total_rows == 0:
        return {}

    if cfg.rows_per_update >= total_rows:
        selected = np.arange(total_rows, dtype=np.intp)
        trainer.rng.shuffle(selected)
    else:
        selected = trainer.rng.choice(
            total_rows, size=cfg.rows_per_update, replace=False
        )

    obs_rows = batch.observation_selection.select(selected)
    flat_targets = mc_targets.reshape(-1)[selected]
    flat_terminal_dist = boundaries.terminal_distances().reshape(-1)[selected]
    terminal_mask = flat_terminal_dist >= 0

    opp_rows: PolicyRows | None = None
    if trainer.priv_head is not None:
        if opponent_obs is None or len(opponent_obs) != total_rows:
            raise ValueError(
                "privileged_distill requires opponent_obs aligned with batch.observation_selection"
            )
        opp_rows = opponent_obs.select(selected)

    # Extract detached trunk features with a temporary CardRulesCache so each
    # unique card definition is encoded at most once per update.
    was_training = policy.training
    policy.eval()
    try:
        with closing(CardRulesCache(policy, compiled=False)) as cache:
            h_viewer = extract_value_features(
                policy,
                obs_rows,
                device=device,
                precision=precision,
                execution_rows=execution_rows,
                cache=cache,
            )
            h_opp = (
                extract_value_features(
                    policy,
                    opp_rows,
                    device=device,
                    precision=precision,
                    execution_rows=execution_rows,
                    cache=cache,
                )
                if opp_rows is not None
                else None
            )
    finally:
        policy.train(was_training)

    targets_t = from_numpy(flat_targets, device).float()
    all_params = list(trainer.aux_head.parameters()) + (
        list(trainer.priv_head.parameters()) if trainer.priv_head is not None else []
    )
    mb = min(cfg.minibatch_rows, len(selected))

    trainer.aux_head.train()
    if trainer.priv_head is not None:
        trainer.priv_head.train()

    aux_preds: list[np.ndarray] = []
    priv_preds: list[np.ndarray] = []
    aux_losses: list[float] = []
    priv_losses: list[float] = []
    distill_losses: list[float] = []
    grad_norms: list[float] = []

    for start in range(0, len(selected), mb):
        stop = min(len(selected), start + mb)
        hv = h_viewer[start:stop]
        y = targets_t[start:stop]
        trainer.optimizer.zero_grad(set_to_none=True)

        if trainer.priv_head is not None:
            assert h_opp is not None
            ho = h_opp[start:stop]
            priv_out = trainer.priv_head(hv, ho)
            priv_loss = rl.squared_value_loss(priv_out, y).mean()
            priv_target = priv_out.squeeze(-1).detach().clamp(-1.0, 1.0)
            pub_target = (
                1.0 - cfg.distill_outcome_blend
            ) * priv_target + cfg.distill_outcome_blend * y
            aux_out = trainer.aux_head(hv)
            aux_loss = rl.squared_value_loss(aux_out, pub_target).mean()
            loss = priv_loss + aux_loss
            priv_preds.append(to_numpy(priv_out.squeeze(-1).detach()))
            priv_losses.append(float(priv_loss.detach()))
            distill_losses.append(
                float(rl.squared_value_loss(aux_out.detach(), priv_target).mean())
            )
        else:
            aux_out = trainer.aux_head(hv)
            aux_loss = rl.squared_value_loss(aux_out, y).mean()
            loss = aux_loss

        loss.backward()
        norm = torch.nn.utils.clip_grad_norm_(all_params, cfg.max_grad_norm)
        if torch.isfinite(norm):
            trainer.optimizer.step()
            trainer.steps += 1
            grad_norms.append(float(norm))
        aux_preds.append(to_numpy(aux_out.squeeze(-1).detach()))
        aux_losses.append(float(aux_loss.detach()))

    _update_ema(trainer)
    trainer.aux_head.eval()
    if trainer.priv_head is not None:
        trainer.priv_head.eval()

    pred_np = np.concatenate(aux_preds)
    metrics: dict[str, float] = {
        "decoupled_critic/aux_loss": float(np.mean(aux_losses)),
        "decoupled_critic/aux_mc_mse": float(np.mean((pred_np - flat_targets) ** 2)),
        "decoupled_critic/aux_explained_variance": _explained_variance(
            pred_np, flat_targets
        ),
        "decoupled_critic/aux_pred_std": float(np.std(pred_np)),
        "decoupled_critic/target_std": float(np.std(flat_targets)),
        "decoupled_critic/grad_norm": float(np.mean(grad_norms)) if grad_norms else 0.0,
        "decoupled_critic/rows": float(len(selected)),
        "decoupled_critic/step_seconds": perf_counter() - started,
    }
    if terminal_mask.any():
        p_win = np.clip(0.5 * (pred_np[terminal_mask] + 1.0), 0.0, 1.0)
        y_win = 0.5 * (flat_targets[terminal_mask] + 1.0)
        metrics["decoupled_critic/aux_mc_brier"] = float(np.mean((p_win - y_win) ** 2))
    if priv_preds:
        priv_np = np.concatenate(priv_preds)
        metrics["decoupled_critic/priv_loss"] = float(np.mean(priv_losses))
        metrics["decoupled_critic/priv_explained_variance"] = _explained_variance(
            priv_np, flat_targets
        )
        metrics["decoupled_critic/distill_mse"] = float(np.mean(distill_losses))
        metrics["decoupled_critic/priv_minus_pub_delta_abs"] = float(
            np.mean(np.abs(priv_np - pred_np))
        )
        if terminal_mask.any():
            p_priv = np.clip(0.5 * (priv_np[terminal_mask] + 1.0), 0.0, 1.0)
            y_win = 0.5 * (flat_targets[terminal_mask] + 1.0)
            metrics["decoupled_critic/priv_mc_brier"] = float(
                np.mean((p_priv - y_win) ** 2)
            )
    return metrics


def save_trainer_state(trainer: DecoupledCriticTrainer, folder: Path) -> None:
    """Persist decoupled critic weights, EMA, Adam moments, and RNG for resume."""
    arrays: dict[str, np.ndarray] = {}
    for prefix, module in (
        ("aux_head.", trainer.aux_head),
        ("ema_aux_head.", trainer.ema_aux_head),
    ):
        for name, value in policy_arrays(module).items():
            arrays[prefix + name] = value
    if trainer.priv_head is not None:
        for name, value in policy_arrays(trainer.priv_head).items():
            arrays["priv_head." + name] = value
    adam = capture_adam(
        trainer.optimizer, _optimized_parameters(trainer), step=trainer.steps
    )
    for name, value in adam.exp_avg.items():
        arrays["adam_m." + name] = value
    for name, value in adam.exp_avg_sq.items():
        arrays["adam_v." + name] = value
    write_safetensors(
        folder / DECOUPLED_WEIGHTS_FILE,
        arrays,
        {"mode": json.dumps(trainer.config.mode)},
    )
    atomic_json(
        folder / DECOUPLED_STATE_FILE,
        {
            "config": trainer.config.model_dump(mode="json"),
            "steps": trainer.steps,
            "ema_updates": trainer.ema_updates,
            "adam_step": adam.step,
            "adam_param_steps": adam.param_steps,
            "rng": trainer.rng.bit_generator.state,
        },
    )


def restore_trainer_state(trainer: DecoupledCriticTrainer, folder: Path) -> None:
    """Restore decoupled critic weights, EMA, Adam moments, and RNG on resume."""
    state = json.loads((folder / DECOUPLED_STATE_FILE).read_text())
    saved_cfg = DecoupledCriticConfig.model_validate(state["config"])
    if saved_cfg != trainer.config:
        raise ValueError("saved decoupled_critic config differs from this run")
    arrays, _ = read_safetensors(folder / DECOUPLED_WEIGHTS_FILE)
    device = device_of(trainer.aux_head)

    def load_prefixed(module: nn.Module, prefix: str) -> None:
        sub = {
            name.removeprefix(prefix): torch.from_numpy(value.copy()).to(device)
            for name, value in arrays.items()
            if name.startswith(prefix)
        }
        module.load_state_dict(sub, strict=True)

    load_prefixed(trainer.aux_head, "aux_head.")
    load_prefixed(trainer.ema_aux_head, "ema_aux_head.")
    if trainer.priv_head is not None:
        load_prefixed(trainer.priv_head, "priv_head.")

    exp_avg = {
        name.removeprefix("adam_m."): value
        for name, value in arrays.items()
        if name.startswith("adam_m.")
    }
    exp_avg_sq = {
        name.removeprefix("adam_v."): value
        for name, value in arrays.items()
        if name.startswith("adam_v.")
    }
    param_steps = {k: int(v) for k, v in state["adam_param_steps"].items()}
    restore_adam(
        trainer.optimizer,
        _optimized_parameters(trainer),
        AdamState(
            step=int(state["adam_step"]),
            param_steps=param_steps,
            exp_avg=exp_avg,
            exp_avg_sq=exp_avg_sq,
        ),
    )
    trainer.steps = int(state["steps"])
    trainer.ema_updates = int(state["ema_updates"])
    trainer.rng.bit_generator.state = state["rng"]
