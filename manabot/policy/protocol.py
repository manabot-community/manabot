"""Framework-independent reads for policy inference and checkpoint admission.

Simulation loads a host-facing policy over Prepared batches. Inspection can
read checkpoint metadata and tensors without constructing a policy.
"""

from contextlib import AbstractContextManager
from pathlib import Path
from typing import TYPE_CHECKING, Any, Literal, Protocol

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


class CheckpointReader(Protocol):
    """Inspect the saved metadata and tensors without creating a policy."""

    def metadata(self, path: str) -> dict[str, Any]:
        """Decode checkpoint metadata without constructing a policy."""
        ...


class Backend(PolicyLoader, CheckpointReader, Protocol):
    """Checkpoint admission needs the saved input contract and the loaded policy."""


class SimulationBackend(PolicyLoader, Protocol):
    def seed(self, seed: int, *, deterministic: bool | None = None) -> None:
        """Seed the backend's global action RNG; optionally set determinism."""
        ...


class SeededPolicyLoader(PolicyLoader, Protocol):
    def seeded_inference(
        self, seed: int, *, cpu_only: bool = False
    ) -> AbstractContextManager[object]: ...
