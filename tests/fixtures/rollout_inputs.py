"""Compare retained decisions independently of their native packing order."""

from dataclasses import asdict
from typing import Literal

import torch

from manabot.backends.torch.policy import Inference, Policy
from manabot.policy.config import PolicyConfig
from manabot.policy.prepare import Prepared
from manabot.policy.rows import PolicyRows, PolicySpace


def assert_same_inputs(actual: PolicyRows, expected: PolicyRows) -> None:
    assert actual.action_capacity == expected.action_capacity
    for left, right in zip(actual.inputs, expected.inputs, strict=True):
        expected_tables = right.table_segments()
        for key, parts in left.table_segments().items():
            assert b"".join(p.tobytes() for p in parts) == b"".join(
                p.tobytes() for p in expected_tables[key]
            ), key


class OutcomeConfig(PolicyConfig):
    value_kind = "categorical_wdl"


class OutcomePolicy(Policy):
    """Give the target estimators three outcome logits using the live board score."""

    def forward_distribution(
        self, obs: Prepared[torch.Tensor], *, inference: Inference | None = None
    ) -> tuple[torch.Tensor, torch.Tensor]:
        logits, value = super().forward_distribution(obs, inference=inference)
        return logits, torch.cat((-value, torch.zeros_like(value), value), dim=-1)


def small_agent(
    space: PolicySpace | None = None,
    *,
    kind: Literal["scalar", "categorical_wdl"] = "scalar",
) -> Policy:
    if kind == "scalar":
        return Policy(16, 2, depth=1, space=space)
    agent = OutcomePolicy(16, 2, depth=1, space=space)
    agent.config = OutcomeConfig(**asdict(agent.config))
    return agent
