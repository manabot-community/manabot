"""Buffered gameplay does not expose the retired observation transports."""

import importlib.util

import pytest

from manabot.training.rollout.snapshot_vector import SnapshotVector
import managym
from managym.recording import RecordedVectorEnv

REMOVED = {
    managym: (
        "ObservationRead",
        "ObservationBatch",
        "ObservationLayout",
        "ObservationLimits",
        "observation_layout",
        "encode_observation_batch",
        "decision_memory_names",
        "record_vocabulary",
        "unrepresentable_state",
        "encode_observation_into",
        "encode_observations_into",
        "input_v10_state",
        "legacy_card_lists",
    ),
    managym._managym: ("_relation_count", "_restore_observation_batch"),
    managym.Env: ("encode_observation", "encode_observation_into"),
    managym.VectorEnv: (
        "set_buffers",
        "write_observations_for_players",
        "observations_for_players",
        "set_observation_layout",
        "observation_rows",
        "_active_observation_rows",
        "step_observation_batch",
        "decision_memory_cursors",
        "decision_memory_counts",
    ),
    managym.RolloutPool: (
        "set_buffers",
        "encode_active",
        "step_active",
        "set_observation_layout",
        "encode_active_batch",
        "step_active_batch",
    ),
    RecordedVectorEnv: (
        "set_buffers",
        "write_observations_for_players",
        "observations_for_players",
        "set_observation_layout",
    ),
    SnapshotVector: ("write_observations_for_players",),
}


@pytest.mark.parametrize(
    ("owner", "name"),
    [(owner, name) for owner, names in REMOVED.items() for name in names],
    ids=lambda value: getattr(value, "__name__", value),
)
def test_removed_dense_transport_name_is_absent(owner: object, name: str) -> None:
    assert not hasattr(owner, name)


@pytest.mark.parametrize(
    "module",
    [
        "manabot.env.legacy_input",
        "manabot.env.vector_env",
        "tests.fixtures.dense_collector",
    ],
)
def test_removed_dense_module_is_absent(module: str) -> None:
    assert importlib.util.find_spec(module) is None
