"""Internal in-loop neural Action-Effect Play-Dynamics JEPA auxiliary learner.

Trains a lightweight residual predictor alongside damped-policy self-play:
given live same-viewer transition `(board_t, chosen_action_t)` from the
on-policy rollout batch, predict `stop_grad(EMA_BoardEncoder(board_{t+1}))`
under per-slot LayerNorm Smooth-L1 loss (no VICReg — RL actor/critic losses
prevent representation collapse).

The predictor lives outside `Policy.state_dict`, so published checkpoints stay
byte-schema identical to standard scalar Scene policies with zero inference cost.
"""

from __future__ import annotations

from dataclasses import dataclass
import json
from pathlib import Path
from typing import TYPE_CHECKING

import numpy as np
from pydantic import Field
import torch
from torch import Tensor, nn
from torch.nn import functional as F

from manabot.backends.torch import rl, state
from manabot.backends.torch.arrays import from_numpy
from manabot.backends.torch.policy import (
    BoardEncoder,
    CardRulesCache,
    EncodedBoard,
    Policy,
    layer_init,
)
from manabot.backends.torch.precision import forward_precision
from manabot.infra.files import atomic_output
from manabot.infra.identity import canonical_json
from manabot.infra.schema import Strict
from manabot.policy.checkpoint import read_safetensors, safetensor_parts
from manabot.policy.input import InputBatch
from manabot.policy.prepare import Prepared
from manabot.policy.returns import TrajectoryBoundaries
from manabot.training.state.optimizer import AdamState, admit_adam, admit_policy_arrays

if TYPE_CHECKING:
    from manabot.backends.torch.rollout import AdmittedRollout
    from manabot.training.learning import Precision

JEPA_CONTINUATION_FILE = "jepa.safetensors"


class ActionEffectJepaConfig(Strict):
    """Hyperparameters for the in-loop Action-Effect Play-Dynamics JEPA head."""

    loss_weight: float = Field(default=0.25, gt=0, allow_inf_nan=False)
    predictor_lr_mult: float = Field(default=10.0, gt=0, allow_inf_nan=False)
    predictor_max_grad_norm: float = Field(default=1.0, gt=0, allow_inf_nan=False)
    smooth_l1_beta: float = Field(default=1.0, gt=0, allow_inf_nan=False)


class ActionEffectJepaPredictor(nn.Module):
    """Residual dynamics predictor `(z_t, a_t) -> z_{t+1}` over `[B, 3*W]` board latents."""

    def __init__(self, width: int) -> None:
        super().__init__()
        self.width = width
        self.state_norm = nn.RMSNorm(3 * width, eps=1e-5)
        self.state_proj = layer_init(nn.Linear(3 * width, width))
        self.action_norm = nn.RMSNorm(4 * width, eps=1e-5)
        self.action_proj = layer_init(nn.Linear(4 * width, width))
        self.delta_mlp = nn.Sequential(
            nn.SiLU(),
            layer_init(nn.Linear(2 * width, 2 * width)),
            nn.SiLU(),
            layer_init(nn.Linear(2 * width, 3 * width), gain=0.01),
        )

    def forward(self, state_latent: Tensor, action_emb: Tensor) -> Tensor:
        state_fp32 = state_latent.float()
        action_fp32 = action_emb.float()
        with torch.autocast(state_fp32.device.type, enabled=False):
            s = self.state_proj(self.state_norm(state_fp32))
            a = self.action_proj(self.action_norm(action_fp32))
            return state_fp32 + self.delta_mlp(torch.cat((s, a), dim=-1))


def board_latent(graph: InputBatch[Tensor], encoded: EncodedBoard) -> Tensor:
    """Extract `[B, 3*W]` FP32 latent: `[pooled_board_nodes, viewer_node, turn_node]`."""
    nodes = encoded.nodes.float()
    pooled = BoardEncoder.pool_nodes(graph, nodes)
    viewer = nodes[graph.viewer_players]
    turn = nodes[graph.turns]
    return torch.cat((pooled, viewer, turn), dim=-1)


def chosen_action_embedding(
    obs: Prepared[Tensor], encoded: EncodedBoard, actions: Tensor
) -> Tensor:
    """Extract `[B, 4*W]` FP32 embedding `[src, dst, bnd, src*bnd]` for each chosen offer."""
    graph = obs.graph
    action_width = obs.legal.shape[1]
    row_ids = torch.arange(
        obs.legal.shape[0], device=actions.device, dtype=obs.offer_slots.dtype
    )
    chosen_slots = row_ids * action_width + actions.to(obs.offer_slots.dtype)
    positions = torch.searchsorted(obs.offer_slots, chosen_slots)
    if (positions >= obs.offer_slots.numel()).any() or not (
        obs.offer_slots[positions] == chosen_slots
    ).all():
        raise rl.NumericalError(
            "jepa_chosen_offer_missing",
            {
                "actions": actions,
                "chosen_slots": chosen_slots,
                "offer_slots": obs.offer_slots,
            },
        )
    edges = graph.offer_edges[positions]
    source = encoded.nodes[graph.edge_source[edges]].float()
    target = encoded.nodes[graph.edge_target[edges]].float()
    binding = encoded.bindings[edges].float()
    return torch.cat((source, target, binding, source * binding), dim=-1)


def _slot_cosines(left: Tensor, right: Tensor, width: int) -> tuple[Tensor, Tensor, Tensor]:
    l_board, l_viewer, l_turn = left.split(width, dim=-1)
    r_board, r_viewer, r_turn = right.split(width, dim=-1)
    return (
        F.cosine_similarity(l_board, r_board, dim=-1),
        F.cosine_similarity(l_viewer, r_viewer, dim=-1),
        F.cosine_similarity(l_turn, r_turn, dim=-1),
    )


def action_effect_jepa_loss(
    pred: Tensor,
    target: Tensor,
    *,
    width: int,
    beta: float = 1.0,
) -> tuple[Tensor, dict[str, Tensor]]:
    """Per-row Smooth-L1 loss over LayerNormed `(board, viewer, turn)` slots plus cosines."""
    target_detached = target.detach().float()
    pred_fp32 = pred.float()
    slot_losses = []
    for p_slot, t_slot in zip(
        pred_fp32.split(width, dim=-1),
        target_detached.split(width, dim=-1),
        strict=True,
    ):
        p_norm = F.layer_norm(p_slot, (width,))
        t_norm = F.layer_norm(t_slot, (width,))
        slot_losses.append(
            F.smooth_l1_loss(p_norm, t_norm, beta=beta, reduction="none").mean(dim=-1)
        )
    per_row = (slot_losses[0] + slot_losses[1] + slot_losses[2]) / 3.0
    with torch.no_grad():
        c_board, c_viewer, c_turn = _slot_cosines(pred_fp32, target_detached, width)
        c_mean = (c_board + c_viewer + c_turn) / 3.0
    return per_row, {
        "jepa_cosine_sim": c_mean.mean(),
        "jepa_board_cosine": c_board.mean(),
        "jepa_viewer_cosine": c_viewer.mean(),
        "jepa_turn_cosine": c_turn.mean(),
    }


@dataclass(frozen=True)
class JepaBatchTargets:
    """Frozen EMA next-state latents indexed by original flat rollout row."""

    row_to_slot: np.ndarray  # int64 [total_rollout_rows], -1 if no same-game next row
    targets: Tensor  # float32 [N_valid, 3*W] on learner device
    valid_fraction: float


class ActionEffectJepaRunner:
    """Owns the auxiliary predictor, its Adam optimizer, and batch EMA target cache."""

    def __init__(
        self,
        config: ActionEffectJepaConfig,
        width: int,
        device: torch.device | str,
        *,
        fused_adam: bool = True,
    ) -> None:
        self.config = config
        self.width = width
        self.device = torch.device(device)
        self.predictor = ActionEffectJepaPredictor(width).to(self.device).train()
        params = list(self.predictor.parameters())
        use_fused = (
            fused_adam
            and self.device.type in {"cuda", "mps"}
            and bool(params)
            and all(
                p.device.type == self.device.type and p.is_floating_point()
                for p in params
            )
        )
        self.optimizer = torch.optim.Adam(
            params,
            lr=2.5e-4,
            eps=1e-5,
            fused=use_fused,
        )
        self.step_count = 0

    @torch.no_grad()
    def prepare_batch_targets(
        self,
        target_encoder: Policy,
        admitted: AdmittedRollout,
        boundaries: TrajectoryBoundaries,
        training_rows: np.ndarray,
        *,
        precision: Precision,
        execution_rows: int | None,
    ) -> JepaBatchTargets:
        """Compute stop-grad `EMA_BoardEncoder(board_{t+1})` for valid training rows."""
        total_rows = admitted.batch.actions.size
        cols = admitted.batch.actions.shape[1]
        row_to_slot = np.full(total_rows, -1, dtype=np.int64)
        if not training_rows.size:
            return JepaBatchTargets(
                row_to_slot=row_to_slot,
                targets=torch.empty((0, 3 * self.width), device=self.device),
                valid_fraction=0.0,
            )
        has_next = ~boundaries.last.ravel()[training_rows]
        valid_rows = training_rows[has_next]
        valid_fraction = float(len(valid_rows) / len(training_rows))
        if not valid_rows.size:
            return JepaBatchTargets(
                row_to_slot=row_to_slot,
                targets=torch.empty((0, 3 * self.width), device=self.device),
                valid_fraction=0.0,
            )
        next_rows = valid_rows + cols
        chunk_rows = execution_rows or len(next_rows)
        admitted.admit_rows(next_rows, chunk_rows)
        row_to_slot[valid_rows] = np.arange(len(valid_rows), dtype=np.int64)

        compiled = (
            self.device.type == "cuda"
            and precision == "bf16"
            and bool(getattr(target_encoder, "_compile_programs", False))
        )
        cache = CardRulesCache(target_encoder, compiled=compiled)
        parts: list[Tensor] = []
        try:
            with forward_precision(precision, self.device):
                for start in range(0, len(next_rows), chunk_rows):
                    chunk = next_rows[start : start + chunk_rows]
                    obs, _ = admitted.rows(chunk, self.device)
                    programs = target_encoder.encode_programs(obs.programs, cache)
                    encoded = target_encoder.encode_batch(
                        obs.graph, programs, max(obs.graph.node_lengths)
                    )
                    parts.append(board_latent(obs.graph, encoded).detach())
                    del obs, programs, encoded
        finally:
            cache.close()
        targets = torch.cat(parts, dim=0)
        rl.require_finite("nonfinite_jepa_targets", jepa_targets=targets)
        return JepaBatchTargets(
            row_to_slot=row_to_slot,
            targets=targets,
            valid_fraction=valid_fraction,
        )

    def chunk_loss(
        self,
        rows_host: np.ndarray,
        obs: Prepared[Tensor],
        encoded: EncodedBoard,
        actions: Tensor,
        batch_targets: JepaBatchTargets,
        *,
        logical_valid_count: int,
    ) -> tuple[Tensor | None, dict[str, Tensor]]:
        """Weighted JEPA auxiliary loss and diagnostics for one execution chunk."""
        slots = batch_targets.row_to_slot[rows_host]
        keep = slots >= 0
        if not keep.any() or logical_valid_count <= 0:
            return None, {}
        keep_idx = from_numpy(np.flatnonzero(keep), self.device)
        slot_idx = from_numpy(slots[keep], self.device)
        z_t = board_latent(obs.graph, encoded)[keep_idx]
        a_t = chosen_action_embedding(obs, encoded, actions)[keep_idx]
        target = batch_targets.targets[slot_idx]
        pred = self.predictor(z_t, a_t)
        per_row, diag = action_effect_jepa_loss(
            pred,
            target,
            width=self.width,
            beta=self.config.smooth_l1_beta,
        )
        with torch.no_grad():
            id_b, id_v, id_t = _slot_cosines(z_t.detach().float(), target, self.width)
            id_mean = ((id_b + id_v + id_t) / 3.0).mean()
            diag["jepa_identity_cosine"] = id_mean
            diag["jepa_delta_gain"] = diag["jepa_cosine_sim"] - id_mean
        raw_loss = per_row.sum() / float(logical_valid_count)
        diag["jepa_loss"] = raw_loss.detach()
        return self.config.loss_weight * raw_loss, diag

    def zero_grad(self) -> None:
        self.optimizer.zero_grad(set_to_none=True)

    def step_predictor(self, policy_lr: float) -> float:
        """Clip and step the predictor independently so it never consumes policy clip budget."""
        params = list(self.predictor.parameters())
        grads = [p.grad for p in params if p.grad is not None]
        if not grads:
            return 0.0
        try:
            norm = torch.nn.utils.get_total_norm(grads, error_if_nonfinite=True)
        except RuntimeError as error:
            self.zero_grad()
            raise rl.NumericalError(
                "nonfinite_jepa_predictor_gradients",
                {
                    f"jepa_grad/{name}": p.grad
                    for name, p in self.predictor.named_parameters()
                    if p.grad is not None
                },
            ) from error
        torch.nn.utils.clip_grads_with_norm_(
            params, self.config.predictor_max_grad_norm, norm
        )
        lr = policy_lr * self.config.predictor_lr_mult
        for group in self.optimizer.param_groups:
            group["lr"] = lr
        self.optimizer.step()
        if not torch.isfinite(torch.cat([p.detach().flatten() for p in params])).all():
            raise rl.NumericalError(
                "nonfinite_jepa_predictor_parameters",
                {f"jepa_param/{name}": p for name, p in self.predictor.named_parameters()},
            )
        self.step_count += 1
        return float(norm)

    def save_state(self, folder: Path) -> None:
        parameters = dict(self.predictor.named_parameters())
        adam = state.capture_adam(self.optimizer, parameters, step=self.step_count)
        arrays: dict[str, np.ndarray] = {
            "adam/step": np.array(adam.step, dtype=np.int64),
        }
        for prefix, values in (
            ("predictor", state.policy_arrays(self.predictor)),
            ("adam/exp_avg", adam.exp_avg),
            ("adam/exp_avg_sq", adam.exp_avg_sq),
        ):
            arrays.update({f"{prefix}/{name}": value for name, value in values.items()})
        metadata = {
            "schema": "jepa-v1",
            "config": canonical_json(self.config.model_dump(mode="json")).decode(),
            "param_steps": canonical_json(adam.param_steps).decode(),
        }
        with atomic_output(folder / JEPA_CONTINUATION_FILE) as output:
            output.writelines(safetensor_parts(arrays, metadata))

    def restore_state(self, folder: Path) -> None:
        path = folder / JEPA_CONTINUATION_FILE
        arrays, header = read_safetensors(path)
        if header.get("schema") != "jepa-v1":
            raise ValueError(f"{JEPA_CONTINUATION_FILE}: unsupported schema")
        saved_cfg = json.loads(header["config"])
        if saved_cfg != self.config.model_dump(mode="json"):
            raise ValueError(f"{JEPA_CONTINUATION_FILE}: saved config differs")
        step = int(arrays.pop("adam/step"))
        param_steps = json.loads(header["param_steps"])

        def take(prefix: str) -> dict[str, np.ndarray]:
            return {
                key.removeprefix(prefix): arrays.pop(key)
                for key in list(arrays)
                if key.startswith(prefix)
            }

        pred_arrays = take("predictor/")
        adam = AdamState(
            step, param_steps, take("adam/exp_avg/"), take("adam/exp_avg_sq/")
        )
        if arrays:
            raise ValueError(
                f"{JEPA_CONTINUATION_FILE}: unexpected tensor keys {sorted(arrays)}"
            )
        shapes = state.parameter_shapes(self.predictor)
        admit_policy_arrays(pred_arrays, shapes)
        admit_adam(adam, shapes, step=step)
        state.load_policy_arrays(self.predictor, pred_arrays)
        state.restore_adam(
            self.optimizer, dict(self.predictor.named_parameters()), adam
        )
        self.step_count = step
