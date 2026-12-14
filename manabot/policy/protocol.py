"""Framework capabilities for loading and running policies."""

from contextlib import AbstractContextManager
from pathlib import Path
from typing import TYPE_CHECKING, Literal, Protocol

if TYPE_CHECKING:
    from manabot.policy.checkpoint import PolicyCheckpoint
    from manabot.policy.rows import PolicySpace
    from manabot.sim.player import DecisionPolicy

BackendName = Literal["torch", "mlx"]
Precision = Literal["float32", "bfloat16"]


class PolicyLoader(Protocol):
    """Load an admitted inference policy in the selected framework."""

    def load_policy(
        self,
        path: "str | Path | PolicyCheckpoint",
    ) -> tuple["DecisionPolicy", "PolicySpace"]:
        """Read a portable policy and validate its world and input contract."""
        ...


class SimulationBackend(PolicyLoader, Protocol):
    def seed(self, seed: int, *, deterministic: bool | None = None) -> None:
        """Seed the backend's global action RNG; optionally set determinism."""
        ...


class SeededPolicyLoader(PolicyLoader, Protocol):
    def seeded_inference(
        self, seed: int, *, cpu_only: bool = False
    ) -> AbstractContextManager[object]: ...
