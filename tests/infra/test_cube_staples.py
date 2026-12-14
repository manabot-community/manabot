"""Offline checks for cube history and printing resolution."""

from collections import Counter
import json

import pytest

from scripts.cards.cube_staples import ARCHIVE, CUBES, normalize, replay, resolve


def test_reverse_slots_through_opening():
    cube = dict(
        id="c",
        name="Example",
        shortId="example",
        owner={"username": "o"},
        version=4,
        cardCount=3,
        cards={
            "mainboard": [
                {"cardID": "later"},
                {"cardID": "b", "quantity": 2},
                {"cardID": "b"},
            ],
            "maybeboard": [{"cardID": "maybe"}],
        },
    )
    logs = [
        dict(
            id="post",
            date=172800000,
            changes=dict(version=3, mainboard={"adds": [{"cardID": "later"}]}),
        ),
        dict(
            id="swap",
            date=86400001,
            changes=dict(
                version=2,
                mainboard={
                    "swaps": [{"oldCard": {"cardID": "a"}, "card": {"cardID": "b"}}],
                    "edits": [
                        {"oldCard": {"cardID": "old"}, "newCard": {"cardID": "b"}}
                    ],
                },
            ),
        ),
        dict(
            id="open",
            date=86400000,
            changes=dict(
                version=1,
                mainboard={"removes": [{"oldCard": {"cardID": "a"}}]},
                maybeboard={"adds": [{"cardID": "maybe"}]},
            ),
        ),
        dict(
            id="before",
            date=86399999,
            changes=dict(
                version=0, mainboard={"removes": [{"oldCard": {"cardID": "pre"}}]}
            ),
        ),
    ]
    snapshot = normalize(cube, logs, [], "1970-01-02")
    assert [board for _, board in replay(snapshot, "1970-01-02")] == [
        Counter(b=2),
        Counter(a=1, old=1),
        Counter(a=2, old=1),
    ]
    snapshot["board"].remove("b")
    with pytest.raises(ValueError, match="missing"):
        list(replay(snapshot, "1970-01-02"))


def test_exact_printings_and_faces():
    def card(pid, oid, name, paper=True, **fields):
        return dict(
            id=pid,
            oracle_id=oid,
            name=name,
            set="abc",
            released_at="2025-01-01",
            games=["paper"] if paper else ["arena"],
            layout="normal",
            **fields,
        )

    cards = [
        card(
            "digital",
            "x",
            "One // Two",
            False,
            card_faces=[{"name": "One"}, {"name": "Two"}],
        ),
        card("paper", "x", "One // Two"),
        card("alchemy", "y", "A-One", False),
        dict(
            id="reverse",
            layout="reversible_card",
            card_faces=[{"oracle_id": "x"}] * 2,
            games=["paper"],
            released_at="2026-01-01",
            set="def",
        ),
    ]
    rows = {
        r["entry"]: r
        for r in resolve(
            {"digital", "reverse", "Two", "alchemy", "missing"}, cards, "2026-12-14"
        )
    }
    for entry in ["digital", "reverse", "Two"]:
        assert rows[entry]["oracle_id"] == "x"
        assert rows[entry]["paper"]["id"] == "paper"
    assert rows["alchemy"]["reason"] == "rebalanced_digital_only"
    assert rows["missing"]["oracle_id"] is None


def test_captured_cubes_replay():
    entries = set()
    for slug in CUBES:
        snapshot = json.loads((ARCHIVE / "snapshots" / f"{slug}.json").read_text())
        assert snapshot["id"] == CUBES[slug][0]
        assert snapshot["oldest_log"][:10] < "2025-06-14"
        for event, board in replay(snapshot, "2026-12-14"):
            entries.update(board)
            if slug == "samp" and event is None:
                assert board.total() == 540
        if slug == "samp":
            assert board.total() == 450
            assert not snapshot["gaps"]
        if slug == "gaelaria":
            assert any("unmatched addition" in gap for gap in snapshot["gaps"])
    identities = {
        row["entry"]: row
        for row in map(
            json.loads, (ARCHIVE / "identities.jsonl").read_text().splitlines()
        )
    }
    assert entries <= identities.keys()
    assert {key for key in entries if not identities[key]["oracle_id"]} == {
        "4a8bdef0-c50c-4a30-81bc-507a8289a81b2"
    }
