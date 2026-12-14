"""Torch policy and Adam continuation, and bounded numerical incident evidence.

`capture_incident` bounds the evidence it keeps; the host owns the incident
directory and its metadata (`training/state/incidents.py`).
"""

from __future__ import annotations

from collections.abc import Mapping
from dataclasses import dataclass
import random
from typing import TYPE_CHECKING, Any

import numpy as np
import torch
from torch import Tensor

from manabot.backends.torch.checkpoint import (
    policy_arrays as policy_arrays,
    policy_buffers as policy_buffers,
)
from manabot.backends.torch.collection import CollectionError
from manabot.backends.torch.learner import Learner
from manabot.backends.torch.policy import ActorCritic
from manabot.backends.torch.rl import NumericalError
from manabot.policy.checkpoint import canonical_name
from manabot.training.rollout.collection import trajectory_boundaries
from manabot.training.state.optimizer import AdamState, admit_adam, admit_policy_arrays

if TYPE_CHECKING:
    from manabot.policy.rows import PolicyRows
    from manabot.training.rollout.collection import Collector, RolloutBatch
    from manabot.training.rollout.numerics import CollectionSession


@dataclass(frozen=True)
class IncidentCapture:
    evidence: dict[str, Tensor]
    state: dict[str, object]
    shapes: dict[str, object]
    state_tensor_bytes: int
    full_batch_captured: bool


def parameter_shapes(agent: torch.nn.Module) -> dict[str, tuple[int, ...]]:
    return {
        canonical_name(name): tuple(p.shape) for name, p in agent.named_parameters()
    }


def load_policy_arrays(
    agent: torch.nn.Module, arrays: Mapping[str, np.ndarray]
) -> None:
    """Copy into the live parameters so the optimizer keeps its references."""
    admit_policy_arrays(arrays, parameter_shapes(agent))
    with torch.no_grad():
        for name, parameter in agent.named_parameters():
            parameter.copy_(torch.from_numpy(arrays[canonical_name(name)]))
    if isinstance(agent, ActorCritic):
        agent.clear_cache()


def adam_state(learner: Learner, *, step: int) -> AdamState:
    parameters = {
        canonical_name(name): p for name, p in learner.agent.named_parameters()
    }
    return capture_adam(learner.optimizer, parameters, step=step)


def capture_adam(
    optimizer: torch.optim.Optimizer, parameters: Mapping[str, Tensor], *, step: int
) -> AdamState:
    """Capture Adam using the caller's canonical parameter names."""
    steps: dict[str, int] = {}
    first: dict[str, np.ndarray] = {}
    second: dict[str, np.ndarray] = {}
    for key, parameter in parameters.items():
        entry = optimizer.state.get(parameter)
        if entry:
            steps[key] = int(entry["step"].item())
            first[key] = entry["exp_avg"].detach().cpu().numpy()
            second[key] = entry["exp_avg_sq"].detach().cpu().numpy()
        elif step:
            steps[key] = 0
    adam = AdamState(step, steps, first, second)
    admit_adam(
        adam, {name: tuple(p.shape) for name, p in parameters.items()}, step=step
    )
    return adam


def load_adam(learner: Learner, adam: AdamState) -> None:
    """Replace live Adam history while preserving optimizer groups and rate."""
    parameters = {
        canonical_name(name): p for name, p in learner.agent.named_parameters()
    }
    restore_adam(learner.optimizer, parameters, adam)


def restore_adam(
    optimizer: torch.optim.Optimizer, parameters: Mapping[str, Tensor], adam: AdamState
) -> None:
    """Replace Adam moments by canonical name, keeping the live parameters."""
    admit_adam(
        adam, {name: tuple(p.shape) for name, p in parameters.items()}, step=adam.step
    )
    device_step_params = {
        parameter
        for group in optimizer.param_groups
        if group.get("fused") or group.get("capturable")
        for parameter in group["params"]
    }
    entries = {}
    for key, parameter in parameters.items():
        if count := adam.param_steps.get(key, 0):
            entries[parameter] = {
                "step": torch.tensor(
                    float(count),
                    dtype=torch.float32,
                    device=parameter.device
                    if parameter in device_step_params
                    else "cpu",
                ),
                "exp_avg": torch.tensor(adam.exp_avg[key], device=parameter.device),
                "exp_avg_sq": torch.tensor(
                    adam.exp_avg_sq[key], device=parameter.device
                ),
            }
    optimizer.state.clear()
    optimizer.state.update(entries)


def _tensor_bytes(value: object) -> int:
    if isinstance(value, Tensor):
        return value.numel() * value.element_size()
    if isinstance(value, Mapping):
        return sum(_tensor_bytes(v) for v in value.values())
    if isinstance(value, (tuple, list)):
        return sum(_tensor_bytes(v) for v in value)
    return 0


def _failed_rows(
    failed: Tensor | None, shape: tuple[int, ...], max_rows: int
) -> np.ndarray:
    """Reduce action or critic components only after the row dimensions."""
    if failed is not None and shape and failed.shape[: len(shape)] == shape:
        mask = failed.reshape(int(np.prod(shape)), -1).any(-1)
        indexes = mask.nonzero().flatten()[:max_rows]
        if indexes.numel():
            return indexes.cpu().numpy()
    return np.arange(min(max_rows, int(np.prod(shape))), dtype=np.int64)


def _rollout_rows(
    batch: RolloutBatch, error: NumericalError, indexes: np.ndarray, max_rows: int
) -> tuple[np.ndarray, np.ndarray]:
    """Join local failure coordinates to decisions and their frozen viewer cuts."""
    minibatch = error.tensors.get("minibatch_indexes")
    boundaries = trajectory_boundaries(batch)
    if error.invariant == "nonfinite_bootstrap":
        cuts = boundaries.bootstrap_indexes.ravel()
        selected = np.flatnonzero(np.isin(cuts, indexes))[:max_rows]
        return selected, indexes
    selected = indexes if minibatch is None else minibatch.cpu().numpy()[indexes]
    if ((selected < 0) | (selected >= batch.actions.size)).any():
        raise ValueError("invalid incident rollout indexes")
    if len(selected) == batch.actions.size and np.array_equal(
        selected, np.arange(len(selected))
    ):
        return selected, np.arange(min(len(batch.next_done), max_rows))
    steps, columns = np.unravel_index(selected, batch.actions.shape)
    ends = boundaries.last_step[steps, columns]
    bootstrap = boundaries.bootstrap_indexes[ends, columns]
    return selected, np.unique(bootstrap[bootstrap >= 0])


def _batch_tensors(
    batch: RolloutBatch, selected: np.ndarray, bootstrap: np.ndarray
) -> dict[str, Tensor]:
    packed = batch.action_data.select(selected)
    tensors = {
        "batch_row_indexes": torch.as_tensor(selected),
        "next_row_indexes": torch.as_tensor(bootstrap),
        "batch/next_done": torch.as_tensor(batch.next_done[bootstrap]),
        "packed_actions/capacity": torch.tensor(packed.capacity),
    }
    for name in ("actions", "logprobs", "values", "rewards", "dones"):
        tensors[f"batch/{name}"] = torch.as_tensor(
            getattr(batch, name).reshape(-1)[selected]
        )
    for name in ("offsets", "slots", "log_probabilities"):
        tensors[f"packed_actions/{name}"] = torch.as_tensor(getattr(packed, name))
    return tensors


def capture_incident(
    error: NumericalError,
    learner: Learner,
    collector: Collector,
    batch: RolloutBatch | None,
    ema: torch.nn.Module | None,
    rng: np.random.Generator,
    *,
    evidence_bytes: int,
    max_rows: int,
) -> IncidentCapture:
    tensors = error.tensors
    valid = tensors.get("valid")
    minibatch = tensors.get("minibatch_indexes")
    if minibatch is not None:
        row_shape = tuple(minibatch.shape)
    elif batch is not None:
        row_shape = (
            batch.next_done.shape
            if error.invariant == "nonfinite_bootstrap"
            else batch.actions.shape
        )
    elif valid is not None:
        row_shape = tuple(valid.shape[:-1])
    else:
        row_shape = ()

    shapes: dict[str, object] = {}
    evidence: dict[str, Tensor] = {}
    batch_tensors: dict[str, Tensor] = {}
    inputs: dict[str, PolicyRows] = {}
    remaining = evidence_bytes
    complete = False
    if row_shape:
        indexes = _failed_rows(tensors.get("failed"), row_shape, max_rows)
        local = torch.as_tensor(indexes)
        if _tensor_bytes(local) <= remaining:
            evidence["row_indexes"] = local.clone()
            remaining -= _tensor_bytes(local)
        if batch is not None:
            selected, bootstrap = _rollout_rows(batch, error, indexes, max_rows)
            shapes["batch_layout"] = {
                "trajectory_shape": list(batch.actions.shape),
                "selected_flat_indexes": selected.tolist(),
                "next_indexes": bootstrap.tolist(),
            }
            batch_tensors = _batch_tensors(batch, selected, bootstrap)
            inputs["observation"] = batch.observation_selection.select(selected)
            inputs["next_observation"] = batch.next_obs.select(bootstrap)
            complete = (
                len(selected) == batch.actions.size
                and np.array_equal(selected, np.arange(len(selected)))
                and len(bootstrap) == len(batch.next_done)
            )
        elif isinstance(error, CollectionError):
            inputs["observation"] = error.rows.select(indexes)

    for name, tensor in (batch_tensors | tensors).items():
        finite = torch.isfinite(tensor)
        finite_values = tensor[finite]
        summary = {
            "shape": list(tensor.shape),
            "dtype": str(tensor.dtype),
            "device": str(tensor.device),
            "nonfinite_count": int((~finite).sum()),
            "zero_count": int((tensor == 0).sum()),
            "finite_min": float(finite_values.min()) if finite_values.numel() else None,
            "finite_max": float(finite_values.max()) if finite_values.numel() else None,
        }
        shapes[name] = summary
        if name in batch_tensors:
            sample = tensor
        elif (
            row_shape
            and tensor.shape[: len(row_shape)] == row_shape
            and not name.startswith(("parameter/", "gradient/"))
        ):
            sample = tensor.reshape(-1, *tensor.shape[len(row_shape) :])[
                local.to(tensor.device)
            ]
        else:
            sample = tensor.flatten()[:2048]
        needed = _tensor_bytes(sample)
        if needed <= remaining:
            evidence[name] = sample.detach().cpu().clone()
            remaining -= needed
        else:
            summary["omitted"] = "evidence byte budget"
            if name in batch_tensors:
                complete = False

    if inputs:
        # Native owners can span unrelated games. Budget whole decisions, then
        # copy just their table bytes into independent Torch storages.
        tables = {
            f"{group}/{i}/{name}": parts
            for group, rows in inputs.items()
            for i, row in enumerate(rows.inputs)
            for name, parts in row.table_segments().items()
        }
        required = sum(part.nbytes for parts in tables.values() for part in parts)
        shapes["policy_inputs"] = {
            "required_bytes": required,
            "complete": required <= remaining,
            "action_capacity": {
                key: rows.action_capacity for key, rows in inputs.items()
            },
            "rows": {key: len(rows) for key, rows in inputs.items()},
        }
        if required <= remaining:
            for key, parts in tables.items():
                evidence[key] = torch.from_numpy(
                    np.frombuffer(b"".join(parts), np.uint8).copy()
                )
        else:
            complete = False

    # torch optimizer/RNG state is a heterogeneous library boundary. Nothing
    # from process locals, credentials or arbitrary objects enters this payload.
    state: dict[str, Any] = {
        "model": learner.agent.state_dict(),
        "gradients": {
            name: p.grad
            for name, p in learner.agent.named_parameters()
            if p.grad is not None
        },
        "optimizer": learner.optimizer.state_dict(),
        "ema": ema.state_dict() if ema is not None else None,
        "torch_rng": torch.get_rng_state(),
        "cuda_rng": {
            str(device): torch.cuda.get_rng_state(device)
            for device in {p.device for p in learner.agent.parameters() if p.is_cuda}
        },
        "collector_rng": collector.numerics.snapshot_rng(),
        "numpy_rng": rng.bit_generator.state,
        "python_rng": random.getstate(),
    }
    if any(p.device.type == "mps" for p in learner.agent.parameters()):
        state["mps_rng"] = torch.mps.get_rng_state()
    size = _tensor_bytes(state)
    return IncidentCapture(evidence, state, shapes, size, complete)


def sampling_domain(device: str) -> str:
    return f"torch:{torch.device(device).type}"


def sampling_state(session: CollectionSession) -> dict[str, np.ndarray]:
    device = torch.device(session.device_name)
    keys = {
        "rng.collector": np.asarray(session.snapshot_rng()),
        "rng.torch.cpu": torch.get_rng_state().numpy(),
    }
    if device.type == "cuda":
        keys["rng.torch.cuda"] = torch.cuda.get_rng_state(device).numpy()
    elif device.type == "mps":
        keys["rng.torch.mps"] = torch.mps.get_rng_state().numpy()
    return keys


def validate_sampling(device: str, arrays: Mapping[str, np.ndarray]) -> None:
    kind = torch.device(device).type
    devices = {
        "rng.collector": device,
        "rng.torch.cpu": "cpu",
        f"rng.torch.{kind}": device,
    }
    if differing := devices.keys() ^ arrays.keys():
        raise ValueError(f"sampling.safetensors: incompatible keys {sorted(differing)}")
    for name, target in devices.items():
        value = arrays[name]
        if value.ndim != 1 or value.dtype != np.uint8:
            raise ValueError(f"sampling.safetensors: {name} needs a byte vector")
        # The framework checks the device-specific size and internal RNG fields.
        try:
            torch.Generator(device=target).set_state(torch.from_numpy(value))
        except RuntimeError as error:
            raise ValueError(
                f"sampling.safetensors: invalid {name}: {error}"
            ) from error


def restore_sampling(
    session: CollectionSession, arrays: Mapping[str, np.ndarray]
) -> None:
    session.restore_rng(torch.from_numpy(arrays["rng.collector"]))
    torch.set_rng_state(torch.from_numpy(arrays["rng.torch.cpu"]))
    if "rng.torch.cuda" in arrays:
        torch.cuda.set_rng_state(
            torch.from_numpy(arrays["rng.torch.cuda"]), session.device_name
        )
    elif "rng.torch.mps" in arrays:
        torch.mps.set_rng_state(torch.from_numpy(arrays["rng.torch.mps"]))


def framework() -> dict[str, str | None]:
    return {"torch": str(torch.__version__), "cuda": torch.version.cuda}
