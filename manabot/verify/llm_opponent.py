"""Sample a frozen CPU policy and bind its native offer to the text capture."""

from dataclasses import dataclass
from pathlib import Path
import time
from typing import Protocol

from pydantic import BaseModel

from manabot.env.decision_settings import DecisionSettings
from manabot.infra.identity import file_sha256
from manabot.model.world import validate_agent_setup
from manabot.policy.protocol import PolicyLoader, SeededPolicyLoader, SimulationBackend
from manabot.semantic.text_observation import TextDecision
from manabot.sim.player import encode_decisions
import managym
from managym.decision import DecisionFrame


class GameBackend(SeededPolicyLoader, SimulationBackend, Protocol):
    """Seed a match stream or isolate an individual checkpoint draw."""


class CheckpointIdentity(BaseModel):
    path: str
    sha256: str
    size_bytes: int
    parameters: int
    settings: DecisionSettings
    card_frames: bool
    seed: int
    deterministic: bool = False
    device: str = "cpu"


@dataclass(frozen=True)
class PolicyChoice:
    reference: str
    encoding_seconds: float
    inference_seconds: float


class CheckpointOpponent:
    """Keep the loaded policy and its card vectors across decisions."""

    def __init__(
        self, path: Path, *, backend: PolicyLoader, verified_sha256: str | None = None
    ) -> None:
        self.path = path
        self.sha256 = verified_sha256 or file_sha256(path)
        self.policy, self.space = backend.load_policy(path)
        self.inference = self.policy.scene_inference()

    def identity(self, seed: int) -> CheckpointIdentity:
        return CheckpointIdentity(
            path=str(self.path.resolve()),
            sha256=self.sha256,
            size_bytes=self.path.stat().st_size,
            parameters=self.policy.parameter_count,
            settings=self.space.settings,
            card_frames=self.space.card_frames,
            seed=seed,
        )

    def admit(
        self, setup: managym.GameSetup, seat: int, *, allow_deck_repetition: bool
    ) -> managym.GameSetup:
        validate_agent_setup(
            self.policy, setup, allow_deck_repetition=allow_deck_repetition
        )
        settings = self.space.settings
        payments = list(setup.mana_payment)
        floats = list(setup.mana_floats)
        payments[seat] = settings.mana_payment
        floats[seat] = settings.mana_floats
        return managym.GameSetup(
            setup,
            mana_payment=(payments[0], payments[1]),
            mana_floats=(floats[0], floats[1]),
        )

    def choose(self, env: managym.Env, decision: TextDecision) -> PolicyChoice:
        started = time.monotonic()
        rows = encode_decisions(self.space, [env])
        count = rows.inputs[0].action_count
        frame = DecisionFrame.from_json(env.semantic_decision_frame_json())
        if count != len(frame.offers) or count != len(decision.actions):
            raise ValueError("policy action space differs from the captured decision")
        encoded = time.monotonic()
        index = int(self.inference.sample_rows(rows, deterministic=False)[0])
        sampled = time.monotonic()
        if not 0 <= index < count:
            raise ValueError("policy returned an invalid action index")
        offer_id = frame.offers[index]["id"]
        choices = [
            action.reference
            for action in decision.actions
            if action.command.expected_revision == frame.revision
            and action.command.offer_id == offer_id
        ]
        if len(choices) != 1:
            raise ValueError("policy action has no unique captured semantic reference")
        return PolicyChoice(choices[0], encoded - started, sampled - encoded)
