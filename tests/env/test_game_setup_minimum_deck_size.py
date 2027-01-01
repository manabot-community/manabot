import pytest

import managym


def test_minimum_deck_size_defaults_and_survives_copy_and_slice():
    assert managym.GameSetup([]).minimum_deck_size == 60
    limited = managym.GameSetup([], minimum_deck_size=40)
    assert managym.GameSetup(limited).minimum_deck_size == 40
    assert limited[0:0].minimum_deck_size == 40


@pytest.mark.parametrize("size", [0, 65536])
def test_minimum_deck_size_must_fit_native_width(size):
    with pytest.raises(ValueError):
        managym.GameSetup([], minimum_deck_size=size)
