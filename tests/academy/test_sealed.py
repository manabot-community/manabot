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


def test_hosted_sealed_release_keeps_provenance_and_cards_without_event_ids(tmp_path):
    import json

    from manabot.data import file_entry
    from scripts.release.publish_hosted_pools import sealed_payload

    source = {"url": "file", "sha256": "digest"}
    cards = {"Unknown Card": 2, "Island": 17}
    frozen = tmp_path / "corpus.json"
    frozen.write_text(
        json.dumps(
            {
                "split": "held_out",
                "event_type": "Sealed",
                "sets": {
                    "EOE": {
                        "source": source,
                        "pools": [
                            {
                                "id": "draft",
                                "draft_time": "date",
                                "games": 4,
                                "cards": cards,
                            },
                        ],
                    }
                },
            }
        )
    )
    entry = file_entry(frozen)
    frozen.rename(tmp_path / entry.sha256)
    public = json.loads(sealed_payload(tmp_path, entry))
    assert public["sets"]["EOE"] == {"source": source, "pools": [{"cards": cards}]}
