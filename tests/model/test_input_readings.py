"""Native graph column readings and diagnostic projections."""

import numpy as np
import pytest

from manabot.policy.readings import (
    ColumnKind,
    Reading,
    Sized,
    kind_reading,
    read_numeric,
    signed_log,
)


def test_a_kind_without_a_rule_has_no_reading() -> None:
    with pytest.raises(ValueError, match="no reading for column x of kind 'magnitude'"):
        kind_reading(ColumnKind("x", "magnitude", None))
    with pytest.raises(ValueError, match="size None"):
        kind_reading(ColumnKind("x", "category", None))


def test_subunit_codes_leave_the_whole_one_hot_empty() -> None:
    rows = np.array([[0.25, 0.5], [0.25, -1]], dtype=np.float32)
    actual = read_numeric(rows, (Reading.AS_IS, Sized(Reading.ONE_HOT, 2)))
    np.testing.assert_array_equal(actual, [[0.25, 0, 0, 0]] * 2)


def test_one_hot_and_steps_read_as_documented() -> None:
    """`steps:8` is the stored tenths, then flags for at least 1..8; a 2/2 and
    a 3/3 differ by a whole flag. `one_hot` gives 0 no flag."""
    power = np.array([[0.2], [0.3], [1.2], [-0.1]], dtype=np.float32)
    steps = read_numeric(power, (Sized(Reading.STEPS, 8),))
    np.testing.assert_array_equal(
        steps,
        np.array(
            [
                [0.2, 1, 1, 0, 0, 0, 0, 0, 0],
                [0.3, 1, 1, 1, 0, 0, 0, 0, 0],
                [1.2, 1, 1, 1, 1, 1, 1, 1, 1],
                [-0.1, 0, 0, 0, 0, 0, 0, 0, 0],
            ],
            dtype=np.float32,
        ),
    )
    assert np.linalg.norm(steps[1] - steps[0]) >= 1


def test_one_hot_overflow_slot_can_exceed_the_source_dtype() -> None:
    rows = np.array([[0], [1], [255]], dtype=np.uint8)
    encoded = read_numeric(rows, [Sized(Reading.ONE_HOT, 255)])
    expected = np.zeros((3, 256), dtype=np.float32)
    expected[1, 0] = expected[2, 254] = 1
    np.testing.assert_array_equal(encoded, expected)


def test_mixed_numeric_columns_preserve_bits_on_strided_rows() -> None:
    # Float64 ties in tenths distinguish rounding before and after narrowing.
    entries = np.array([np.nan, np.inf, -np.inf, -0.0, 0.05, 0.15, 0.25, 1.9, 12.0])
    readings = (
        Reading.AS_IS,
        Reading.AS_IS,
        Reading.GATHER,
        Reading.RANK,
        Sized(Reading.STEPS, 2),
        Reading.LOG,
        Sized(Reading.ONE_HOT, 2),
        Reading.LOG,
        Sized(Reading.STEPS, 2),
        Reading.RANK,
    )
    rows = np.stack([np.roll(entries, i) for i in range(len(readings))])[::-1].T
    narrow = rows.astype(np.float32)
    payload = signed_log(narrow[:, 7])

    def steps(index: int) -> np.ndarray:
        count = np.rint(rows[:, index] * 10)
        return np.column_stack((narrow[:, index], count >= 1, count >= 2))

    code = rows[:, 6]
    expected = np.column_stack(
        (
            narrow[:, :2],
            narrow[:, 3] / 128,
            steps(4),
            signed_log(narrow[:, 5]),
            (code >= 1) & (code < 2),
            (code >= 2) & (code < 3),
            code >= 3,
            payload,
            steps(8),
            narrow[:, 9] / 128,
        )
    ).astype(np.float32)
    assert read_numeric(rows, readings).tobytes() == expected.tobytes()
