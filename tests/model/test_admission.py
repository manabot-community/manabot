"""Policy row admission at the live decision boundary."""

import numpy as np
import pytest

from manabot.env.decision_settings import DecisionSettings
from manabot.policy.prepare import reference_distribution
from manabot.policy.rows import ACTION_TYPE_DIM, PolicySpace, step_buffers
from manabot.verify.modal_spells import choices, choose
from manabot.verify.text_observation import priority_root
import managym
from managym.enums import ActionEnum


def test_combat_declaration_follows_every_action_type() -> None:
    env = priority_root((), ("Armasaur Guide",), opponent=("Youthful Knight",))
    while "Pass priority" in choices(env):
        choose(env, "Pass priority")
    rows = PolicySpace().encode(env)
    assert ACTION_TYPE_DIM == len(ActionEnum)
    assert rows.action_counts.tolist() == [2]
    columns = rows.action_columns(
        np.array([0, 0]), np.array([0, 1]), range(ACTION_TYPE_DIM + 1)
    )
    assert columns[:, ActionEnum.DECLARE_ATTACKER].tolist() == [1, 1]
    assert sorted(columns[:, -1]) == [0, 1]
    assert columns[:, :-1].sum(axis=1).tolist() == [1, 1]


def test_complete_offers_keep_native_slots_and_weight_each_kind_equally() -> None:
    env = priority_root(("Opt", "Unsummon"), ("Island", "Hill Giant"))
    settings = DecisionSettings(max_actions=1)
    with pytest.raises(managym.ObservationCapacity):
        PolicySpace(settings).encode(env)
    rows = PolicySpace(settings, complete_offers=True).encode(env)
    assert rows.action_capacity == env.action_count() > 1
    (metadata,) = rows.action_metadata
    (weights,) = reference_distribution(rows, "action_type_uniform")
    kinds = metadata[:, 0]
    unique = np.unique(kinds)
    assert 1 < len(unique) < len(kinds)
    for kind in unique:
        assert weights[kinds == kind].sum() == pytest.approx(1 / len(unique))


def test_buffered_vector_requires_outcome_arrays_before_reset() -> None:
    setup = managym.GameSetup(
        [managym.PlayerConfig(seat, {"Island": 24}) for seat in ("p0", "p1")]
    )
    vector = managym.VectorEnv(1, seed=609)
    with pytest.raises(RuntimeError, match="set_step_outcomes"):
        vector.reset_all_into_buffers(setup)
    state = step_buffers(1)
    state["terminated"].fill(1)
    vector.set_step_outcomes(state)
    vector.reset_all_into_buffers(setup)
    assert state["terminated"].tolist() == [0]
    rows = PolicySpace().read(vector, [True], "error")
    assert rows.seats == tuple(vector.current_agent_indices())
