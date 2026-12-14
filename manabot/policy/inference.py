"""Device layouts and host inputs for fixed-weight policy inference."""

from collections.abc import Callable
from dataclasses import dataclass
from time import perf_counter
from typing import Literal, Protocol

import numpy as np

from manabot.infra.profiler import ForwardMetrics, Profiler
from manabot.policy.prepare import Prepared
from manabot.policy.protocol import BackendName
from manabot.policy.rows import PolicyRows, PolicySpace
from manabot.sim.registration import EvalPrecision

EvalTarget = Literal["cuda", "mlx", "mps", "cpu"]
type HostForward = Callable[
    [Prepared[np.ndarray], bool], tuple[np.ndarray, np.ndarray | None]
]


@dataclass(frozen=True)
class InferenceExecution:
    backend: BackendName
    device: EvalTarget
    precision: EvalPrecision
    compiled: bool = False


class Evaluator(Protocol):
    """A fixed policy that projects its own rows and serves host predictions."""

    @property
    def execution(self) -> InferenceExecution: ...

    def prepare(self, batch: PolicyRows) -> Prepared[np.ndarray]: ...

    def __call__(self, batch: Prepared[np.ndarray]) -> np.ndarray: ...

    def forward(self, batch: Prepared[np.ndarray]) -> tuple[np.ndarray, np.ndarray]: ...


class EvaluatedPolicy(Protocol):
    @property
    def observation_space(self) -> PolicySpace: ...

    def prepare(
        self, rows: PolicyRows, /, *, inference: bool
    ) -> Prepared[np.ndarray]: ...


@dataclass(frozen=True)
class PolicyEvaluator:
    """A resident policy, its input preparation and synchronous host forward."""

    policy: EvaluatedPolicy
    execution: InferenceExecution
    run: HostForward
    profiler: Profiler
    metrics: ForwardMetrics | None

    def prepare(self, batch: PolicyRows) -> Prepared[np.ndarray]:
        with self.profiler.track("prepare"):
            return self.policy.prepare(batch, inference=True)

    def _forward(
        self, batch: Prepared[np.ndarray], *, values: bool
    ) -> tuple[np.ndarray, np.ndarray | None]:
        start = perf_counter() if self.metrics is not None else 0.0
        with self.profiler.track("forward"):
            logits, critic = self.run(batch, values)
            with self.profiler.track("mask"):
                logits = np.where(batch.legal, logits, -np.inf)
        if self.metrics is not None:
            self.metrics.calls += 1
            self.metrics.rows += batch.batch
            self.metrics.forward_seconds += perf_counter() - start
        return logits, critic

    def __call__(self, batch: Prepared[np.ndarray]) -> np.ndarray:
        return self._forward(batch, values=False)[0]

    def forward(self, batch: Prepared[np.ndarray]) -> tuple[np.ndarray, np.ndarray]:
        logits, critic = self._forward(batch, values=True)
        assert critic is not None
        if not np.isfinite(critic).all():
            raise ValueError("Policy returned a nonfinite value estimate.")
        # Regression can overshoot the signed outcome targets.
        return logits, critic.clip(-1, 1)
