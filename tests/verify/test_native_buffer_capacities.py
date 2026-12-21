"""Live and historical decisions at policy offer limits."""

import json
from pathlib import Path

import numpy as np
import pytest

from manabot.env.decision_settings import DecisionSettings
from manabot.env.failures import (
    CaptureScope,
    RecordedVectorEnv,
    ScalarCapture,
    capture_scope,
)
from manabot.policy.input import prepare_rows, program_vocabulary
from manabot.policy.rows import PolicyRows, PolicySpace, step_buffers
import managym
from managym._managym import _policy_input
from managym.experience_projection import definition_names
from managym.recording import GameInputs
from tests.current_capacity import capacity_position
from tests.fixtures.input_nodes import (
    amount_on,
    columns,
    focused_target,
    object_in,
    offer_edges,
    printing,
)


def _players() -> managym.GameSetup:
    return managym.GameSetup(
        [
            managym.PlayerConfig(name, {"Mountain": 10, "Gray Ogre": 20})
            for name in ("a", "b")
        ]
    )


def _assert_same_decision(
    scalar: managym.Env, vector: managym.VectorEnv, space: PolicySpace
) -> None:
    assert vector.semantic_decision_frames_json() == [
        scalar.semantic_decision_frame_json()
    ]
    actual = space.read(vector, [True], space.settings.action_overflow)
    assert actual.tables() == space.encode(scalar).tables()
    assert actual.action_counts.tolist() == [
        min(scalar.action_count(), space.settings.max_actions)
    ]


def test_land_growth_preserves_every_permanent() -> None:
    game = capacity_position("land")
    scalar = managym.Env(seed=game.seed)
    vector = managym.VectorEnv(num_envs=1, seed=game.seed)
    vector.set_step_outcomes(step_buffers(1))
    scalar.reset(game.setup())
    vector.reset_all_into_buffers(game.setup())
    for action in game.actions:
        scalar.step(action)
        vector.step_into_buffers([action])
    _assert_same_decision(scalar, vector, PolicySpace())
    graph = _policy_input(scalar)
    # Equal permanents share a node, so count their multiplicity on each side.
    for own, expected in ((True, 40), (False, 41)):
        assert (
            sum(
                node.count
                for i, node in enumerate(graph.nodes)
                if object_in(node, "permanent")
                and bool(columns(graph, i)["viewer_owns"]) == own
            )
            == expected
        )


@pytest.mark.parametrize("workers", [1, 2])
def test_strict_offer_overflow_leaves_other_slots_readable(workers: int) -> None:
    game = capacity_position("wan")
    vector = managym.VectorEnv(num_envs=2, seed=game.seed, threads=workers)
    vector.set_step_outcomes(step_buffers(2))
    vector.reset_each_into_buffers([game.setup(), _players()])
    for action in game.actions:
        vector.step_into_buffers([action, 0], [True, False])

    control = managym.Env(seed=game.seed + 1)
    control.reset(_players())
    space = PolicySpace(DecisionSettings(max_actions=2))
    before = vector.semantic_decision_frames_json()
    with pytest.raises(managym.ObservationCapacity, match="actions 4 > 2"):
        space.read(vector, [True, True], "error")
    rows = space.read(vector, [False, True], "error")
    assert rows.tables() == space.encode(control).tables()
    assert vector.semantic_decision_frames_json() == before
    vector.load_slots_into_buffers([managym.SlotLoad.fresh(0)])
    assert vector.current_game_seeds() == [game.seed + 2, game.seed + 1]
    assert space.read(vector, [False, True], "error").tables() == rows.tables()


@pytest.mark.parametrize("capacity", [64, 255, 256, 777])
def test_historical_256_offer_capture_respects_configured_capacity(
    capacity: int,
) -> None:
    # These offers were an X-cost rules defect. Preserve their transport bytes;
    # do not require the repaired game to offer them or execute one of them.
    capture = json.loads(
        (
            Path(__file__).parents[1] / "fixtures/tla-pilot-action-observation.json"
        ).read_bytes()
    )
    obs = managym.Observation.from_json(json.dumps(capture["observation"]))
    assert len(obs.action_space.actions) == 256
    count = len(obs.action_space.actions)
    if capacity < count:
        with pytest.raises(
            managym.ObservationCapacity, match=f"actions 256 > {capacity}"
        ):
            managym.policy_action_count(count, capacity, "error")
    else:
        assert managym.policy_action_count(count, capacity, "error") == count
    assert managym.policy_action_count(count, capacity, "first-legal") == min(
        count, capacity
    )


def test_affordable_x_modes_reach_scalar_and_vector_rows() -> None:
    game = capacity_position("wan")
    scalar = managym.Env(seed=game.seed)
    vector = managym.VectorEnv(num_envs=1, seed=game.seed)
    buffers = step_buffers(1)
    vector.set_step_outcomes(buffers)
    scalar.reset(game.setup())
    vector.reset_all_into_buffers(game.setup())
    for action in game.actions:
        scalar.step(action)
        vector.step_into_buffers([action])

    space = PolicySpace(DecisionSettings(max_actions=4))
    _assert_same_decision(scalar, vector, space)
    modes = [
        action.mode_index
        for action in scalar.decision_observation().action_space.actions
    ]
    assert modes == [0, 1, 2, 3]
    assert [amount_on(edge) for edge in offer_edges(_policy_input(scalar))] == modes

    # Reject the historical X=255 without consuming a decision or publishing outcomes.
    digest = scalar.state_digest()
    untouched = {key: value.copy() for key, value in buffers.items()}
    for submit in (
        lambda: scalar.step(255),
        lambda: vector.step([255]),
        lambda: vector.step_into_buffers([255]),
    ):
        with pytest.raises(Exception, match="out of bounds"):
            submit()
        assert scalar.state_digest() == digest
        _assert_same_decision(scalar, vector, space)
        for key, expected in untouched.items():
            np.testing.assert_array_equal(buffers[key], expected, err_msg=key)
    scalar.step(0)
    vector.step_into_buffers([0])
    _assert_same_decision(scalar, vector, PolicySpace())


@pytest.mark.parametrize("capacity", [2, 64])
def test_explicit_legal_prefix_keeps_first_actions_in_scalar_and_vector_rows(
    capacity: int,
) -> None:
    space = PolicySpace(
        DecisionSettings(max_actions=capacity, action_overflow="first-legal")
    )
    scalar = managym.Env(seed=213)
    vector = managym.VectorEnv(num_envs=1, seed=213)
    vector.set_step_outcomes(step_buffers(1))
    scalar.reset(_players())
    vector.reset_all_into_buffers(_players())
    for _ in range(12):
        _assert_same_decision(scalar, vector, space)
        scalar.step(0)
        vector.step_into_buffers([0])


def test_first_64_legal_actions_preserve_membership_mapping_and_masks() -> None:
    defs = json.loads(managym.card_definitions_json())
    back_faces = {card["back_face"] for card in defs if card.get("back_face")}
    distinct_lands = [
        card["name"]
        for card in defs
        if not card["is_token"]
        and "Land" in card["types"]["types"]
        and not card.get("back_face")
        and card["name"] not in back_faces
    ][:70]
    assert len(distinct_lands) == 70
    deck = {name: 1 for name in distinct_lands}
    scalar = managym.Env(seed=213, skip_trivial=True)
    players = [managym.PlayerConfig(name, deck) for name in ("a", "b")]
    scalar.reset(players)
    scalar.step(0)
    scalar.step(0)
    scalar.scenario_clear_hand(0)
    for name in distinct_lands:
        scalar.scenario_force_card_in_hand(0, name)
    obs = scalar.scenario_refresh()
    assert len(obs.action_space.actions) == 71  # 70 distinct legal lands + pass.
    before = scalar.state_digest()
    frame = json.loads(scalar.semantic_decision_frame_json())
    space = PolicySpace(DecisionSettings(max_actions=64, action_overflow="first-legal"))
    rows = space.encode(scalar)
    prepared = prepare_rows(rows, program_vocabulary(), encoder="transformer")
    assert prepared.legal.shape == (1, 64) and prepared.legal.all()
    full = _policy_input(scalar)
    prefix = _policy_input(scalar, 64)
    assert rows.tables() == PolicyRows.from_input(prefix, 64).tables()
    names = definition_names(scalar)
    expected = [
        printing(names, full, focused_target(edge)) for edge in offer_edges(full)[:64]
    ]
    assert len(set(expected)) == 64
    assert [
        printing(names, prefix, focused_target(edge)) for edge in offer_edges(prefix)
    ] == expected
    assert scalar.state_digest() == before
    assert len(json.loads(scalar.semantic_decision_frame_json())["offers"]) == 71
    # The retained final row is still the same native offer, not a page index.
    native = scalar.snapshot().restore()
    native.step(63)
    command = {
        "command_id": "prefix-last",
        "expected_revision": frame["revision"],
        "offer_id": frame["offers"][63]["id"],
        "answers": [],
    }
    scalar.step_semantic_command(json.dumps(command))
    assert scalar.state_digest() == native.state_digest()


def test_cutoff_diagnostics_keep_exact_counts_and_bounded_replay_samples(
    tmp_path: Path,
) -> None:
    with capture_scope(CaptureScope(tmp_path)):
        capture = ScalarCapture(213)
        game = GameInputs(seed=213, players=[], actions=[0, 1])
        for count in (4, 64, *([71] * 9)):
            capture.record_policy_actions(count, "Priority", 64, game)
        capture.flush_policy_actions()
    (path,) = tmp_path.glob("action-cutoff-*.json")
    report = json.loads(path.read_bytes())
    assert report["counts_by_kind"]["Priority"] == {
        "decisions": 11,
        "overflows": 9,
        "dropped_actions": 63,
    }
    assert len(report["samples"]) == 4
    assert report["samples"][0] == {
        "original_count": 71,
        "retained_count": 64,
        "dropped_count": 7,
        "decision_kind": "Priority",
        "game": game.model_dump(mode="json"),
    }


def test_captured_vector_records_native_support_before_policy_step(
    tmp_path: Path,
) -> None:
    settings = DecisionSettings(max_actions=2, action_overflow="first-legal")
    with capture_scope(CaptureScope(tmp_path)):
        vector = RecordedVectorEnv(num_envs=1, seed=213)
        vector.set_step_outcomes(step_buffers(1), settings)
        distinct_lands = {
            "Mountain": 6,
            "Forest": 6,
            "Plains": 6,
            "Island": 6,
            "Swamp": 6,
        }
        vector.reset_all_into_buffers(
            [managym.PlayerConfig(name, distinct_lands) for name in ("a", "b")]
        )
        vector.step_into_buffers([0])
        vector.step_into_buffers([0])
        count, kind = vector.native.current_action_summaries()[0]
        assert count > 2
        vector.step_into_buffers([0])
        vector.close()
    (path,) = tmp_path.glob("action-cutoff-*.json")
    report = json.loads(path.read_bytes())
    sample = report["samples"][0]
    assert (
        sample["original_count"],
        sample["retained_count"],
        sample["decision_kind"],
    ) == (count, 2, kind)
    assert sample["game"]["seed"] == 213 and sample["game"]["actions"] == [0, 0]
    assert sample["game"]["frame"] and sample["game"]["players"]


def test_default_and_saved_decision_settings_keep_overflow_errors() -> None:
    saved = DecisionSettings().model_dump()
    assert saved.pop("action_overflow") == "error"
    assert DecisionSettings.model_validate(saved).action_overflow == "error"
