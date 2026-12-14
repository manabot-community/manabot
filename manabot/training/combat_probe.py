"""Measure declare versus decline log-odds on collected two-offer decisions."""

from __future__ import annotations

from typing import TYPE_CHECKING

import numpy as np

from manabot.training.rollout.collection import RolloutBatch
import managym

if TYPE_CHECKING:
    from manabot.backends.torch.scene_policy import ScenePolicy


def combat_probe(
    policy: ScenePolicy,
    batch: RolloutBatch,
    *,
    limit: int = 256,
    execution_rows: int | None = None,
) -> dict[str, float | int]:
    """Score evenly spaced decisions per kind, preserving the original offer order."""
    if limit < 1:
        raise ValueError("combat probe row limit must be positive")
    if execution_rows is not None and execution_rows < 1:
        raise ValueError("execution_rows must be positive")
    width = execution_rows or limit
    rows = batch.observation_selection
    two = np.flatnonzero(batch.action_data.legal_counts == 2)
    if not len(two):
        return {}
    offers = np.stack([rows.inputs[i].action_metadata for i in two])
    declared = offers[:, :, 1] > 0
    binary = declared[:, 0] != declared[:, 1]
    metrics: dict[str, float | int] = {}
    for kind, action in (
        ("attack", managym.ActionEnum.DECLARE_ATTACKER),
        ("block", managym.ActionEnum.DECLARE_BLOCKER),
    ):
        indexes = np.flatnonzero(binary & (offers[:, :, 0] == int(action)).all(axis=1))
        if not len(indexes):
            continue
        if len(indexes) > limit:
            indexes = indexes[np.linspace(0, len(indexes) - 1, limit, dtype=np.intp)]
        gaps = np.empty(len(indexes), np.float64)
        for start in range(0, len(indexes), width):
            chunk = indexes[start : start + width]
            inputs = rows.select(two[chunk])
            logits, _ = policy.evaluate(policy.prepare(inputs, inference=True))
            yes = declared[chunk, 1].astype(np.intp)
            i = np.arange(len(chunk))
            gaps[start : start + width] = (
                logits[i, yes].astype(np.float64) - logits[i, 1 - yes]
            )
        metrics[f"combat/{kind}/decisions"] = len(gaps)
        metrics[f"combat/{kind}/gap"] = float(gaps.mean())
        # The rarer offer is selected about once in 10,000 at |gap| = 9.2.
        metrics[f"combat/{kind}/saturated"] = float((np.abs(gaps) > 9.2).mean())
    return metrics
