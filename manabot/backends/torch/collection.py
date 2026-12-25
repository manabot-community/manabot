"""Torch collection numerics: frozen forwards and the collector's private RNG.

The same generator samples both learning rows and current-self opponents.
Scopes retain the established inference preparation and forward modes.
"""

from collections.abc import Iterator
from contextlib import closing, contextmanager
from dataclasses import dataclass

import numpy as np
import torch

from manabot.backends.torch import policy
from manabot.backends.torch.arrays import (
    device_of,
    on_device,
    readback,
)
from manabot.backends.torch.policy import (
    Inference,
    Policy,
    fixed_inference,
)
from manabot.backends.torch.rl import (
    NumericalError,
    action_logs,
    expected_outcome,
    expected_value,
    outcome_probabilities,
    policy_logs,
    require,
)
from manabot.backends.torch.rollout import check_packed, packing_mask
from manabot.infra.profiler import Profiler
from manabot.policy.prepare import Prepared
from manabot.policy.rows import PolicyRows
from manabot.policy.value_head import value_head_of
from manabot.training.learning import Precision
from manabot.training.rollout.numerics import (
    SampledRows,
    prepared_chunks,
)

__all__ = [
    "CollectionSession",
]


class CollectionError(NumericalError):
    """A rejected sampling chunk has no rollout to recover its decisions from."""

    def __init__(self, error: NumericalError, rows: PolicyRows) -> None:
        super().__init__(error.invariant, error.tensors)
        self.health = error.health
        self.rows = rows


class CollectionSession:
    packing_mask = staticmethod(packing_mask)
    check_packed = staticmethod(check_packed)

    def __init__(
        self,
        *,
        device: str,
        seed: int,
        precision: Precision = "float32",
    ) -> None:
        self.device = torch.device(device)
        self.precision = precision
        self.rng = torch.Generator(device=self.device).manual_seed(seed + 1)

    @property
    def device_name(self) -> str:
        return str(self.device)

    def snapshot_rng(self) -> torch.Tensor:
        return self.rng.get_state().clone()

    def restore_rng(self, state: object) -> None:
        if not isinstance(state, torch.Tensor):
            raise ValueError("expected Torch generator state")
        self.rng.set_state(state)

    @contextmanager
    def scope(self, agent: Policy) -> Iterator["CollectionScope"]:
        policy = agent
        device = device_of(policy)
        if device.type != self.device.type or (
            self.device.index is not None and device.index != self.device.index
        ):
            raise ValueError("collector and inference policy devices differ")
        with closing(fixed_inference(policy, device, self.precision)) as inference:
            yield CollectionScope(self, policy, inference)


@dataclass(frozen=True)
class ForwardRows:
    logs: torch.Tensor
    values: torch.Tensor
    outcomes: torch.Tensor | None
    health: torch.Tensor


@dataclass
class CollectionScope:
    session: CollectionSession
    agent: Policy
    inference: Inference

    def opponent_actions(
        self,
        observation: PolicyRows,
        *,
        execution_rows: int | None = None,
    ) -> np.ndarray:
        return self.sample(
            observation, Profiler(), execution_rows=execution_rows
        ).actions

    def _prepare(self, observation: PolicyRows) -> Prepared[torch.Tensor]:
        return on_device(
            self.agent.prepare(observation, inference=True), self.session.device
        )

    def _predictions(
        self, obs: Prepared[torch.Tensor], profiler: Profiler
    ) -> tuple[torch.Tensor, torch.Tensor, torch.Tensor | None]:
        logits, value = policy.forward_inference(
            self.inference.forward_distribution,
            obs,
            self.session.precision,
            self.session.device,
            profiler,
        )
        logits, value = logits.float(), value.float()
        value_head = value_head_of(self.agent)
        if value_head.kind == "categorical_wdl":
            outcomes = outcome_probabilities(value)
            return logits, expected_outcome(outcomes), outcomes
        if value_head.kind == "hl_gauss":
            centers = getattr(self.agent, "_hl_gauss_centers", None)
            if centers is None:
                centers = torch.from_numpy(value_head.hl_gauss_centers()).to(
                    value.device
                )
            return logits, expected_value(value, value_head.kind, centers=centers), None
        return logits, value, None

    @torch.no_grad()
    def sample(
        self,
        observation: PolicyRows,
        profiler: Profiler,
        *,
        execution_rows: int | None = None,
    ) -> SampledRows:
        parts: list[ForwardRows] = []
        for obs in prepared_chunks(
            observation, execution_rows, self._prepare, profiler
        ):
            with profiler.track("Policy inference and action selection"):
                parts.append(self._forward_rows(obs, profiler))
            del obs
        with profiler.track("Policy inference and action selection"):
            return self._sample_rows(observation, parts, profiler)

    def _forward_rows(
        self, obs: Prepared[torch.Tensor], profiler: Profiler
    ) -> ForwardRows:
        logits, values, outcomes = self._predictions(obs, profiler)
        logs = policy_logs(logits, obs.legal, check_numerics=False)
        # An empty offer set produces NaN even in the padding slots.
        valid_logs = torch.where(obs.legal, torch.isfinite(logs), torch.isneginf(logs))
        health = valid_logs.all() & torch.isfinite(values).all()
        return ForwardRows(logs, values.reshape(-1), outcomes, health)

    def _sample_rows(
        self,
        observation: PolicyRows,
        parts: list[ForwardRows],
        profiler: Profiler,
    ) -> SampledRows:
        logs = torch.cat([part.logs for part in parts])
        values = torch.cat([part.values for part in parts])
        health = torch.stack([part.health for part in parts])
        outcomes = [part.outcomes for part in parts if part.outcomes is not None]
        # Safe weights keep a failed forward out of multinomial's device assertions.
        weights = torch.where(health.all(), logs.exp(), 1.0)
        rng_state = self.session.rng.get_state()
        # One draw per row group, regardless of its forward's execution chunking.
        actions = torch.multinomial(weights, 1, generator=self.session.rng).squeeze(-1)
        selected = action_logs(logs, actions)
        actions_host, selected_host, values_host, logs_host, valid_chunks, *wdl = (
            readback(
                actions,
                selected,
                values,
                logs,
                health,
                *((torch.cat(outcomes),) if outcomes else ()),
            )
        )
        if not valid_chunks.all():
            self.session.rng.set_state(rng_state)
            chunk = int(np.argmin(valid_chunks))
            start = chunk * len(parts[0].logs)
            stop = start + len(parts[chunk].logs)
            rows = (
                observation
                if len(parts) == 1
                else observation.select(slice(start, stop))
            )
            obs = self._prepare(rows)
            logits, value, _ = self._predictions(obs, profiler)
            try:
                policy_logs(logits, obs.legal)
                require(
                    torch.isfinite(value),
                    "nonfinite_collection_values",
                    values=value,
                    valid=obs.legal,
                )
                raise NumericalError(
                    "nonfinite_collection_outputs",
                    {
                        "logs": parts[chunk].logs,
                        "values": values[start:stop],
                        "valid": obs.legal,
                    },
                )
            except NumericalError as error:
                raise CollectionError(error, rows) from error
        return SampledRows(
            actions_host,
            selected_host,
            values_host,
            logs_host,
            wdl[0] if wdl else None,
        )
