"""Offline 17Lands Sealed game rows and hosted delivery."""

from io import StringIO

import pytest

from scripts.cards.freeze_sealed import reconstruct, translate_names

HEADER = (
    "expansion,event_type,draft_id,draft_time,deck_Opt,deck_Island,"
    "sideboard_Opt,sideboard_Unknown Card\n"
)


def test_sealed_rebuilds_keep_exact_inventory_and_reject_whole_inconsistent_event():
    rows = StringIO(
        HEADER
        + "EOE,Sealed,c,2025-08-01,2,17,1,2\n"
        + "EOE,Sealed,a,2025-08-01,2.0,17,1,2\n"
        + "EOE,Sealed,b,2025-08-01,2,17,1,2\n"
        + "EOE,Sealed,a,2025-08-01,1,17,2,2\n"
        + "EOE,Sealed,b,2025-08-01,2,17,2,1\n"
        + "EOE,Sealed,b,2025-08-01,2,17,1,2\n"
    )
    result = reconstruct(rows, "EOE")
    assert result["scanned_rows"] == 6
    assert result["single_game_events"] == 1
    assert result["rejected_events"] == 1
    assert result["pools"] == [
        {
            "id": "a",
            "games": 2,
            "draft_time": "2025-08-01",
            "cards": {"Opt": 3, "Island": 17, "Unknown Card": 2},
        }
    ]


@pytest.mark.parametrize(
    "row",
    [
        "EOE,PremierDraft,a,2025-08-01,1,17,0,1",
        "TLA,Sealed,a,2025-08-01,1,17,0,1",
        "EOE,Sealed,a,2025-08-01,1,17,0,-1",
        "EOE,Sealed,a,2025-08-01,1,17,0,0.5",
    ],
)
def test_refuse_wrong_population_or_counts(row):
    with pytest.raises(ValueError):
        reconstruct(StringIO(HEADER + row), "EOE")


def test_arena_aliases_preserve_source_and_unknown_cards():
    entry = {"pools": [{"cards": {"Arena printing": 2, "Unsupported": 3}}]}
    translate_names(
        entry, {"cards": [{"arena_name": "Arena printing", "name": "Printed name"}]}
    )
    assert entry["name_map"] == {"Arena printing": "Printed name"}
    assert entry["pools"][0]["cards"] == {"Printed name": 2, "Unsupported": 3}
