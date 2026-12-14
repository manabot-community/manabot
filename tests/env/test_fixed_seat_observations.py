"""Fixed-seat batch reads match scalar viewer encodings without advancing games."""

import numpy as np
import pytest

from manabot.env.failures import RecordedVectorEnv
from manabot.policy.rows import PackedInputs, step_buffers
import managym
from managym._managym import _ObservationRead, _PackedInputs, _policy_input
from managym.disclosure import DecklistDisclosure


def _players(
    disclosure: DecklistDisclosure = "closed",
) -> managym.GameSetup:
    return managym.GameSetup(
        [
            managym.PlayerConfig("a", {"Mountain": 8, "Gray Ogre": 4}),
            managym.PlayerConfig("b", {"Island": 8, "Wind Drake": 4}),
        ],
        decklists=disclosure,
    )


def _read(
    vector: managym.VectorEnv | RecordedVectorEnv,
    seats: list[int],
    capacity: int = 512,
    overflow: str = "error",
):
    native = vector.native if isinstance(vector, RecordedVectorEnv) else vector
    reads, packed, errors = native._policy_inputs_for_players(seats, capacity, overflow)
    assert not errors
    return reads, packed


def _assert_rows(
    batch: _PackedInputs,
    scalars: list[managym.Env],
    players: list[int],
    capacity: int = 512,
) -> None:
    expected = PackedInputs.from_inputs(
        [
            _policy_input(
                scalar,
                capacity if scalar.current_agent_index() == player else 0,
                viewer=player,
            )
            for scalar, player in zip(scalars, players, strict=True)
        ]
    )
    assert batch.tables() == expected.handle.tables()


def _identity(read: _ObservationRead) -> tuple[int, int, int]:
    return read.game_id, read.seed, read.revision


@pytest.mark.parametrize("disclosure", ["open", "closed"])
@pytest.mark.parametrize("captured", [False, True])
def test_fixed_seat_scalar_parity_and_unchanged_execution(
    disclosure: DecklistDisclosure, captured: bool
) -> None:
    vector = (
        RecordedVectorEnv(num_envs=2, seed=42)
        if captured
        else managym.VectorEnv(2, seed=42)
    )
    players = _players(disclosure)
    outcomes = step_buffers(2)
    vector.set_step_outcomes(outcomes)
    vector.reset_all_into_buffers(players)
    scalars = [managym.Env(seed=42 + slot) for slot in range(2)]
    for scalar in scalars:
        observation, _ = scalar.reset(players)
        assert observation.decklists_closed is (disclosure == "closed")
    try:
        for _ in range(6):
            before = {key: value.copy() for key, value in outcomes.items()}
            frames = vector.semantic_decision_frames_json()
            info = vector.get_last_info()
            prefixes = (
                [game.model_dump() for game in vector.games] if captured else None
            )
            for seats in ([0, 1], [1, 0]):
                reads, batch = _read(vector, seats)
                _assert_rows(batch, scalars, seats)
                for slot, (read, hand) in enumerate(
                    zip(reads, vector.hand_snapshots(seats), strict=True)
                ):
                    assert isinstance(read, _ObservationRead)
                    assert (read.slot, read.player) == (slot, seats[slot])
                    assert _identity(read) == (hand.game_id, hand.seed, hand.revision)
                    with pytest.raises(AttributeError):
                        read.player = 1 - read.player
            assert vector.semantic_decision_frames_json() == frames
            assert vector.get_last_info() == info
            if captured:
                assert [game.model_dump() for game in vector.games] == prefixes
            for key in before:
                np.testing.assert_array_equal(outcomes[key], before[key], err_msg=key)
            vector.step_into_buffers([0, -999], [True, False])
            scalars[0].step(0)
        vector.reset_seeds_into_buffers([42, 43])
        for scalar in scalars:
            scalar.reset(players)
        _, batch = _read(vector, [1, 0])
        _assert_rows(batch, scalars, [1, 0])
    finally:
        if captured:
            vector.close()


def test_fixed_seat_invalid_requests_change_nothing() -> None:
    vector = managym.VectorEnv(2, seed=42)
    with pytest.raises(managym.AgentError, match="must be reset"):
        _read(vector, [0, 1])
    vector.reset_all(_players())
    frames = vector.semantic_decision_frames_json()
    for seats in ([], [0], [0, 1, 0], [0, 2], [0, -1]):
        with pytest.raises((managym.AgentError, OverflowError)):
            _read(vector, seats)
    with pytest.raises(ValueError):
        _read(vector, [0, 1], overflow="truncate")
    assert vector.semantic_decision_frames_json() == frames


def test_fixed_seat_registered_capacities_and_action_overflow() -> None:
    vector = managym.VectorEnv(1, seed=42)
    scalar = managym.Env(seed=42)
    players = _players()
    vector.reset_all(players)
    scalar.reset(players)
    assert scalar.action_count() > 1
    before = vector.state_digests()
    with pytest.raises(managym.ObservationCapacity, match="actions"):
        _read(vector, [0], 1)
    _, batch = _read(vector, [1], 1)
    _assert_rows(batch, [scalar], [1])
    _, batch = _read(vector, [0], 1, "first-legal")
    _assert_rows(batch, [scalar], [0], 1)
    assert vector.state_digests() == before


def test_fixed_seat_reset_reassign_and_replacement_identities() -> None:
    vector = RecordedVectorEnv(num_envs=2, seed=42)
    vector.set_step_outcomes(step_buffers(2))
    players = _players()
    vector.reset_all_into_buffers(players)
    try:
        first, _ = _read(vector, [1, 0])
        vector.reset_seeds_into_buffers([42, 43])
        reset, _ = _read(vector, [1, 0])
        assert all(a.game_id != b.game_id for a, b in zip(first, reset, strict=True))
        vector.load_slots_into_buffers(
            [managym.SlotLoad.fresh(0, list(reversed(players)))]
        )
        reassigned, _ = _read(vector, [1, 0])
        assert reassigned[0].game_id != reset[0].game_id
        assert _identity(reassigned[1]) == _identity(reset[1])
        vector.step_isolated_into_buffers([-1, 0], [True, False])
        vector.load_slots_into_buffers([managym.SlotLoad.fresh(0)])
        replaced, batch = _read(vector, [1, 0])
        assert replaced[0].game_id != reassigned[0].game_id
        assert replaced[0].seed == 46
        assert _identity(replaced[1]) == _identity(reassigned[1])
        scalars = [managym.Env(seed=46), managym.Env(seed=43)]
        scalars[0].reset(list(reversed(players)))
        scalars[1].reset(players)
        _assert_rows(batch, scalars, [1, 0])
    finally:
        vector.close()


def test_fixed_seat_done_reads_terminal_including_maximum_seed() -> None:
    players = [managym.PlayerConfig(name, {"Mountain": 8}) for name in ("a", "b")]
    vector = managym.VectorEnv(1, seed=2**64 - 1)
    vector.reset_all(players)
    before = _read(vector, [1])[0][0]
    for _ in range(120):
        [(_, _, terminated, truncated, _)] = vector.step([0])
        if terminated or truncated:
            break
    else:
        pytest.fail("bounded tiny-deck fixture did not terminate")
    [after], batch = _read(vector, [1])
    assert after.game_id == before.game_id
    assert after.seed == 2**64 - 1
    scalar = managym.Env(seed=after.seed)
    scalar.reset(players)
    while not scalar.is_game_over():
        scalar.step(0)
    _assert_rows(batch, [scalar], [1])
