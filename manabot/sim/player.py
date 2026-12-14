"""Scalar simulation players; model players receive an admitted backend policy.

`Player` is the interface `manabot.sim.sim` plays: a name and one action per
live decision. `load_player` in that module picks the implementation.
"""

from collections.abc import Sequence
from threading import Lock
from typing import Protocol, Self, runtime_checkable

import numpy as np

from manabot.policy.rows import PolicyRows, PolicySpace
import managym


class ViewerPlayer(Protocol):
    name: str

    def get_action(self, obs: managym.Observation) -> int:
        """Choose an index from the viewer's legal actions."""
        ...


class DecisionInference(Protocol):
    def evaluate_rows(self, rows: PolicyRows) -> tuple[np.ndarray, np.ndarray]:
        """Offer logits (-inf past each row's offers) and signed values, float32."""
        ...

    def sample_rows(
        self,
        rows: PolicyRows,
        *,
        deterministic: bool,
        temperature: float = 1.0,
        execution_rows: int | None = None,
    ) -> np.ndarray: ...
    def close(self) -> None: ...


@runtime_checkable
class DecisionPolicy(Protocol):
    observation_space: PolicySpace
    value_semantic: str | None
    world_binding: dict | None

    @property
    def device_type(self) -> str: ...

    @property
    def parameter_count(self) -> int: ...

    def normalize_logits(
        self, logits: np.ndarray, *, double: bool = False
    ) -> np.ndarray: ...

    def eval(self) -> Self: ...

    def to(self, device: str) -> Self: ...

    def scene_inference(self) -> DecisionInference: ...


def encode_decisions(space: PolicySpace, engines: Sequence[managym.Env]) -> PolicyRows:
    """Read each live actor's decision for search, refusing a partial offer set."""
    rows = []
    for engine in engines:
        if not 0 < engine.action_count() <= space.settings.max_actions:
            raise ValueError("policy cannot represent the complete legal offers")
        rows.append(space.encode(engine))
    return space.concatenate(rows)


class ModelPlayer:
    """Player that uses a trained model for inference."""

    def __init__(
        self,
        name: str,
        agent: DecisionPolicy,
        deterministic: bool = False,
    ) -> None:
        self.name = name
        self.agent = agent
        self.deterministic = deterministic
        self.inference = agent.scene_inference()
        self._lock = Lock()

    def get_action(self, engine: managym.Env) -> int:
        rows = self.agent.observation_space.encode(engine)
        # Simulation workers share this player's cache across independent games.
        with self._lock:
            return int(
                self.inference.sample_rows(rows, deterministic=self.deterministic)[0]
            )


type Player = ViewerPlayer | ModelPlayer


class RandomPlayer:
    """Player that selects a uniformly random valid action from numpy's global RNG."""

    def __init__(self, name: str) -> None:
        self.name = name

    def get_action(self, obs: managym.Observation) -> int:
        valid_actions = np.arange(len(obs.action_space.actions))
        if len(valid_actions) == 0:
            raise ValueError("No valid actions available")
        return int(np.random.choice(valid_actions))


class DefaultPlayer:
    """Player that always plays action 0."""

    def __init__(self, name: str) -> None:
        self.name = name

    def get_action(self, obs: managym.Observation) -> int:
        return 0
