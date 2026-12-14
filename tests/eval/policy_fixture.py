"""Build a resident evaluator with controlled outputs for game runner tests."""

from collections.abc import Callable
from dataclasses import dataclass

from etude.checkpoints import CheckpointRef
import numpy as np

from manabot.policy.inference import Evaluator, InferenceExecution
from manabot.policy.input import prepare_rows, program_vocabulary
from manabot.policy.prepare import Prepared
from manabot.policy.rows import PolicyRows
from manabot.scene.checkpoint import read_policy_checkpoint
from manabot.sim.registration import EvalPrecision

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
