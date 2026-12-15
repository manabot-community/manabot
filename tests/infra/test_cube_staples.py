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
    from scripts.cards.cube_staples import histories

    identities = {
        entry: {"oracle_id": oid}
        for entry, oid in [("a", "gone"), ("old", "kept"), ("b", "kept")]
    }
    details = dict(histories(snapshot, identities, "1970-01-02", "1970-01-02"))
    assert set(details) == {"gone", "kept"}
    assert details["gone"]["removed_only"]
    assert details["gone"]["present_at_open"]
    assert details["gone"]["max_copies"] == 2
    assert details["kept"]["present_at_close"]
    assert details["kept"]["max_copies"] == 2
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


def test_official_lists_keep_plain_names_and_exclude_prizes():
    from scripts.cards.cube_staples import powered_list, vintage_tables

    assert powered_list("""
    <h3>Changelog</h3><table><th>OUT</th><th>IN</th>
    <td>Before</td><td>After</td></table>
    <h3>Prize Pack Changelog</h3><table><td>Prize</td></table>
    <div style="background-image: linear-gradient(red, white)">
    <auto-card>One &amp; Two</auto-card>
    <auto-card>After</auto-card><br>Plain Text<br>
    </div></article><auto-card>Outside</auto-card>
    """) == (["One & Two", "After", "Plain Text"], {"out": ["Before"], "in": ["After"]})
    assert vintage_tables("""
    <table><tr><th>Color</th><th>Card Name</th></tr>
    <tr><td>Red</td><td><a>Fire/Ice</a></td></tr></table>
    <table><tr><td>Color</td><td>In</td><td>Color</td><td>Out</td></tr>
    <tr><td>Red</td><td>Fire/Ice</td><td>Blue</td><td>Cut</td></tr></table>
    """) == ([["Fire/Ice"]], {"in": ["Fire/Ice"], "out": ["Cut"]})


def test_official_editions_replay_and_cover_logged_changes():
    identities = {
        r["entry"]: r["oracle_id"]
        for r in map(
            json.loads, (ARCHIVE / "identities.jsonl").read_text().splitlines()
        )
    }

    def ids(names):
        return {identities[n] for n in names}

    assert (
        identities["Makdee and Itla, Skysnarers"]
        == identities["Spider-Woman, Stunning Savior"]
    )
    assert identities["Life/Death"] == identities["Life // Death"]
    for slug, count in [("mtgo-vintage", 12), ("arena-powered", 8)]:
        snapshot = json.loads((ARCHIVE / "snapshots" / f"{slug}.json").read_text())
        editions = snapshot["editions"]
        assert len(editions) == count
        assert [row["at"] for row in editions] == sorted(
            {row["at"] for row in editions}
        )
        boards = [b for _, b in replay(snapshot, "2026-12-14")][::-1]
        if slug == "arena-powered":
            assert not boards.pop(0)
            assert ids(editions[-1]["mirror"]) == ids(editions[-1]["board"])
        else:
            assert boards[0].total() == 540
            assert "Cloud, Midgar Mercenary" not in boards[0]
            assert "Cloud, Midgar Mercenary" in boards[1]
        previous = set()
        for row, board in zip(editions, boards, strict=True):
            assert board == Counter(row["board"] + row.get("supplement", []))
            current = ids(board)
            assert None not in current and len(current) == board.total()
            assert ids(row["changes"].get("in", [])) <= current
            assert ids(row["changes"].get("out", [])) <= previous
            if "mirror" in row:
                assert len(ids(row["mirror"])) == 540
                assert ids(row["mirror"]) <= current
            previous = current
        assert boards[-1].total() == 540


def test_reconcile_supplements_only_corroborated_slots():
    from scripts.cards.cube_staples import reconcile

    ids = dict(a=1, alias=1, b=2, c=3, d=4, e=5)
    lists = [
        dict(at="first", board=["a", "b"], changes={}),
        dict(
            at="next",
            board=["alias"],
            mirror=["a", "b", "c"],
            changes={"in": ["a", "c"], "out": ["d"]},
        ),
    ]
    gaps = []
    reconcile(lists, ids, gaps)
    assert lists[0]["supplement"] == ["d"]
    assert lists[1]["supplement"] == ["b", "c"]
    lists[1]["mirror"].append("e")
    with pytest.raises(ValueError, match="mirror difference"):
        reconcile(lists, ids, [])


def test_committed_union_reproduces_offline():
    from scripts.cards.coverage_records import read_members
    from scripts.cards.cube_staples import artifacts, inventory

    sources = json.loads((ARCHIVE / "sources.json").read_text())
    identities = {
        r["entry"]: r
        for r in map(
            json.loads, (ARCHIVE / "identities.jsonl").read_text().splitlines()
        )
    }
    ledger, excluded, unresolved = inventory(ARCHIVE, sources, identities)
    for path, content in artifacts(ARCHIVE, ledger, excluded, unresolved).items():
        assert path.read_bytes() == content.encode(), path
    assert read_members(ARCHIVE.parents[1] / "targets/cube-staples.tsv") == {
        r["oracle_id"]: r["name"] for r in ledger
    }
    assert Counter(s for row in ledger for s in row["sources"]) == dict(
        samp=910, gaelaria=1125, lsv=727, **{"arena-powered": 888, "mtgo-vintage": 822}
    )
    fountain = next(row for row in ledger if row["name"] == "Hallowed Fountain")
    assert fountain["source_count"] > 1
    assert fountain["copies"] == fountain["source_details"]["samp"]["max_copies"] == 3
    assert {r["reason"] for r in excluded} == {"digital_only", "nondeck_layout"}
    assert [r["entry"] for r in unresolved] == ["4a8bdef0-c50c-4a30-81bc-507a8289a81b2"]


def test_partial_removal_preserves_reprint_and_peak():
    from scripts.cards.cube_staples import histories

    snapshot = dict(
        board=["new"],
        events=[
            dict(at="2026-01-02", id="remove", removed=["old"], added=[]),
            dict(at="2026-01-01", id="add", removed=[], added=["new"]),
        ],
    )
    identities = {entry: {"oracle_id": "same"} for entry in ("old", "new")}
    details = dict(histories(snapshot, identities, "2025-06-14", "2026-12-14"))
    assert set(details) == {"same"}
    assert details["same"]["max_copies"] == 2
    assert details["same"]["present_at_open"]
    assert details["same"]["present_at_close"]
    assert not details["same"]["removed_only"]


def test_assignment_preserves_prior_owners_and_ranks_singletons():
    from scripts.cards.coverage_records import Records
    from scripts.cards.cube_staples import assignment

    cards = "abcdefgh"
    members = {
        slug: dict.fromkeys(cards[:n], "")
        for n, slug in enumerate(["vow", "fdn", "elemental", "crucible"], 2)
    }
    members["cube-staples"] = dict.fromkeys(cards, "")
    records = Records([], members, {"f": {"cohort": "payment"}})
    ledger = [
        dict(
            oracle_id=oid,
            name=oid,
            source_count=2 if oid == "f" else 1,
            layout="normal",
            type_line="Instant",
        )
        for oid in cards
    ]
    totals, groups = assignment(ledger, records, ["a"])
    assert totals == {
        "main": 1,
        "vow": 1,
        "fdn": 1,
        "elemental": 1,
        "crucible": 1,
        "cube-staples": 3,
    }
    assert list(groups.items()) == [
        ((2, "payment"), ["f"]),
        ((1, "derived/instant"), ["g", "h"]),
    ]
