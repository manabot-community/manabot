"""Policy inputs cross the accelerator boundary once per nonempty dtype."""

import numpy as np
import pytest
import torch

from manabot.backends.torch.arrays import array_fields, transfer
from manabot.backends.torch.policy import Policy
from manabot.eval.agents import sample_action
from manabot.verify.text_observation import priority_root


def test_seeded_evaluation_ignores_padding_and_neighbors() -> None:
    scores = np.array([[1.0, 2.0, 100.0], [3.0, 4.0, 100.0]])
    legal = np.array([True, True, False])
    before = torch.random.get_rng_state()
    first = sample_action(scores[0], legal, 5)
    assert first in (0, 1)
    sample_action(scores[1], legal, 7)
    assert sample_action(scores[0], legal, 5) == first
    assert torch.equal(before, torch.random.get_rng_state())


@pytest.mark.parametrize("encoder", ["gru", "transformer"])
def test_packed_transfer_groups_policy_arrays_by_dtype(encoder: str) -> None:
    policy = Policy(16, 2, depth=1, encoder=encoder)
    env = priority_root(("Lightning Bolt",), ("Mountain",))
    host = policy.prepare(policy.observation_space.encode(env), inference=True)
    device, transferred, copies = transfer(host, "meta")
    arrays = array_fields(host, np.ndarray)
    moved = array_fields(device, torch.Tensor)
    assert transferred == sum(value.nbytes for value in arrays.values())
    assert copies == len({value.dtype for value in arrays.values() if value.size})
    assert moved.keys() == arrays.keys()
    for key, value in moved.items():
        assert value.device.type == "meta"
        assert value.shape == arrays[key].shape
        assert value.dtype == torch.from_numpy(arrays[key].copy()).dtype
