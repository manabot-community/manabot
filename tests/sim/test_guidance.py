from __future__ import annotations

import numpy as np
import pytest

from manabot.env.match import Match
from manabot.policy.rows import PolicyRows, PolicySpace
from manabot.sim.guidance import PolicyPriorRandomLeafEvaluator
from manabot.sim.search.puct import LeafEvaluation
import managym


class _PolicyOnlyAgent:
    device_type = "cpu"

    def __init__(self, logits: list[float], value: float) -> None:
        self.logits = np.asarray(logits, dtype=np.float32)
        self.value = value

    def eval(self) -> "_PolicyOnlyAgent":
        return self

    def scene_inference(self) -> "_PolicyOnlyAgent":
        return self

    def evaluate_rows(self, rows: PolicyRows) -> tuple[np.ndarray, np.ndarray]:
        size = len(rows)
        return np.tile(self.logits, (size, 1)), np.full(size, self.value, np.float32)

    @staticmethod
    def normalize_logits(logits: np.ndarray, *, double: bool = False) -> np.ndarray:
        weights = np.exp(logits - logits.max())
        return weights / weights.sum()


def opening() -> tuple[managym.Env, managym.Observation]:
    engine = managym.Env(seed=1)
    raw, _ = engine.reset(Match().to_rust())
    assert engine.action_count() == 2
    return engine, raw


class _FixedRandomLeaf:
    def __init__(self, value: float):
        self.value = value

    def evaluate(self, *args: object, **kwargs: object) -> LeafEvaluation:
        return LeafEvaluation(
            priors=np.array([1.0]), root_value=self.value, cap_hit=True
        )


def test_policy_prior_evaluator_discards_checkpoint_value() -> None:
    engine, raw = opening()
    low_value = PolicyPriorRandomLeafEvaluator(
        _PolicyOnlyAgent([0.0, 1.0, -1.0], -100.0), PolicySpace()
    )
    high_value = PolicyPriorRandomLeafEvaluator(
        _PolicyOnlyAgent([0.0, 1.0, -1.0], 100.0), PolicySpace()
    )
    low_value.random_leaf = _FixedRandomLeaf(0.375)
    high_value.random_leaf = _FixedRandomLeaf(0.375)

    low = low_value.evaluate(
        engine,
        raw,
        root_player=0,
        node_player=0,
        seed=7,
        max_steps=10,
    )
    high = high_value.evaluate(
        engine,
        raw,
        root_player=0,
        node_player=1,
        seed=99,
        max_steps=10,
    )

    np.testing.assert_array_equal(low.priors, high.priors)
    assert low.root_value == high.root_value == 0.375
    assert low.cap_hit and high.cap_hit


def test_policy_prior_evaluator_normalizes_only_legal_logits() -> None:
    evaluator = PolicyPriorRandomLeafEvaluator(
        _PolicyOnlyAgent([0.0, 1.0, 50.0], 0.0), PolicySpace()
    )
    priors = evaluator.root_priors(*opening(), action_count=2)

    np.testing.assert_allclose(
        priors, np.array([0.26894143, 0.7310586]), rtol=0, atol=1e-7
    )
    np.testing.assert_array_equal(evaluator.last_root_priors, priors)


def test_policy_prior_evaluator_rejects_nonfinite_legal_logits() -> None:
    evaluator = PolicyPriorRandomLeafEvaluator(
        _PolicyOnlyAgent([0.0, float("nan")], 0.0), PolicySpace()
    )
    with pytest.raises(RuntimeError, match="nonfinite"):
        evaluator.root_priors(*opening(), action_count=2)
