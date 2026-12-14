"""Build a resident evaluator with controlled outputs for game runner tests."""

from collections.abc import Callable
from dataclasses import dataclass
from pathlib import Path

from etude.checkpoints import CheckpointRef
from etude.records import ArtifactRef
import numpy as np
import torch

from manabot.env.decision_settings import DecisionSettings
from manabot.infra.identity import file_sha256
from manabot.policy.inference import Evaluator, InferenceExecution
from manabot.policy.input import prepare_rows, program_vocabulary
from manabot.policy.prepare import Prepared
from manabot.policy.rows import PolicyRows
from manabot.scene.checkpoint import read_policy_checkpoint
from manabot.sim.registration import EvalPrecision
import managym
from tests.fixtures.scene_checkpoint import save_scene_checkpoint

type Logits = Callable[[Prepared[np.ndarray]], np.ndarray]


@dataclass(frozen=True)
class StubEvaluator:
    project: Callable[[PolicyRows], Prepared[np.ndarray]]
    logits: Logits
    execution: InferenceExecution
    supports_search: bool = False

    def prepare(self, batch: PolicyRows) -> Prepared[np.ndarray]:
        return self.project(batch)

    def __call__(self, batch: Prepared[np.ndarray]) -> np.ndarray:
        return self.logits(batch)

    def forward(self, batch: Prepared[np.ndarray]) -> tuple[np.ndarray, np.ndarray]:
        raise AssertionError("This fixture only supplies logits")


def stub_evaluator(
    ref: CheckpointRef, precision: EvalPrecision, logits: Logits
) -> Evaluator:
    model = read_policy_checkpoint(ref.path).model
    vocabulary = program_vocabulary(model.card_frames)

    def project(rows: PolicyRows) -> Prepared[np.ndarray]:
        return prepare_rows(
            rows, vocabulary, encoder=model.encoder, prepare_cards=False
        )

    return StubEvaluator(
        project, logits, InferenceExecution("torch", "cpu", precision, None)
    )


def fixture_checkpoint(
    directory: Path,
    seed: int,
    settings: DecisionSettings = DecisionSettings(),
    *,
    card_frames: bool = False,
    setup: managym.GameSetup | None = None,
) -> CheckpointRef:
    torch.manual_seed(seed)
    path = directory / f"{seed}.safetensors"
    save_scene_checkpoint(path, settings, player_configs=setup, card_frames=card_frames)
    return checkpoint_ref(path, seed)


def checkpoint_ref(path: Path, seed: int) -> CheckpointRef:
    return CheckpointRef(
        experiment="fixture",
        job="vector",
        seed=seed,
        name=f"fixture-{seed}",
        at={"updates": 0},
        artifact=ArtifactRef(
            uri=path.as_uri(),
            sha256=file_sha256(path),
            size_bytes=path.stat().st_size,
        ),
    )
