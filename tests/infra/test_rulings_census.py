import gzip
import hashlib
import json
import re
import sys

import pytest

from scripts import rulings_census as census


@pytest.fixture
def inventory(tmp_path):
    def write(path, content):
        destination = tmp_path / path
        destination.parent.mkdir(parents=True, exist_ok=True)
        destination.write_text(content, encoding="utf-8")
        return destination

    ids = {key: f"00000000-0000-0000-0000-{key:0>12}" for key in "abcd"}
    write(
        census.PRINTINGS / "abc.tsv",
        f"abc.island\t{ids['b']}\t-\t-\n"
        f"abc.bolt\t{ids['a']}\t-\t-\n"
        f"abc.new_mechanic\t{ids['c']}\t-\t-\n",
    )
    write(census.PRINTINGS / "xyz.tsv", f"xyz.other\t{ids['d']}\tabc\t-\n")
    write(census.LEDGER / "abc.jsonl", "")
    write(census.LEDGER / "abc.none.txt", "abc.island\nabc.new_mechanic\n")
    bulk = tmp_path / "rulings.jsonl.gz"
    with gzip.open(bulk, "wt", encoding="utf-8") as file:
        for oracle, when, text, source in [
            ("a", "2022-01-02", "It’s  a spell.", "wotc"),
            ("a", "2021-01-02", "It's a spell.", "wotc"),
            ("a", "2021-01-02", "It's a spell.", "wotc"),
            ("b", "2021-01-02", "Editorial note.", "scryfall"),
            ("d", "2023-01-02", "It's a spell.", "wotc"),
        ]:
            file.write(
                json.dumps(
                    {
                        "oracle_id": ids[oracle],
                        "published_at": when,
                        "comment": text,
                        "source": source,
                    }
                )
                + "\n"
            )

    digest = hashlib.sha256(b"It's a spell.").hexdigest()[:12]
    bolt = {
        "card": "abc.bolt",
        "published_at": "2021-01-02",
        "ruling_hash": digest,
        "summary": "The object is a spell.",
        "status": "tested",
        "test": "cards::abc::is_a_spell",
    }
    other = dict(bolt, card="xyz.other", published_at="2023-01-02")

    def write_ledger(*rows):
        for code in ("abc", "xyz"):
            write(
                census.LEDGER / f"{code}.jsonl",
                "".join(
                    json.dumps(row) + "\n"
                    for row in rows
                    if row["card"].startswith(f"{code}.")
                ),
            )

    def check(*sets, dump=False):
        return census.check(tmp_path, bulk, sets, dump, "fixture")

    write(
        "managym/cards/tests/cards/abc.rs",
        "#[test]\nfn is_a_spell() {}\n",
    )
    return write, write_ledger, check, bolt, other


@pytest.mark.parametrize("bug_id", ["MTG-123", "12ab34"])
def test_reprints_join_to_earliest_wotc_ruling_and_share_classification(
    inventory, capsys, bug_id
):
    write, write_ledger, check, bolt, other = inventory
    write(
        "managym/cards/tests/cards/abc.rs",
        f'#[test]\n#[ignore = "{bug_id}: known gap"]\nfn is_a_spell() {{}}\n',
    )
    write_ledger(bolt)
    assert not check("abc", dump=True)
    output = capsys.readouterr()
    assert json.loads(output.out) == {**other, "comment": "It's a spell."}
    assert "0 tested, 1 ignored" in output.err
    assert "missing rulings: 1" in output.err
    assert "missing zero-ruling cards: 0" in output.err

    write_ledger(bolt, other)
    assert check("abc")
    assert "4 cards: 2 with 2 rulings, 2 with none" in capsys.readouterr().out
    assert check("xyz")
    assert "1 cards: 1 with 1 rulings, 0 with none" in capsys.readouterr().out


def test_reports_date_drift_removed_rulings_and_stale_zero_list(inventory, capsys):
    write, write_ledger, check, bolt, other = inventory
    changed = dict(bolt, published_at="2022-01-02")
    removed = dict(bolt, ruling_hash="123456789abc")
    write_ledger(changed, removed, other)
    write(census.LEDGER / "abc.none.txt", "abc.bolt\nabc.island\n")
    assert not check()
    output = capsys.readouterr().out
    assert "expected published_at 2021-01-02" in output
    assert "abc.bolt 123456789abc: no such WotC ruling" in output
    assert "abc.bolt: listed as zero-ruling but has WotC rulings" in output
    assert "missing zero-ruling cards: 1\nabc.new_mechanic" in output


def test_checks_needs_against_full_catalog(inventory, capsys):
    _, write_ledger, check, bolt, other = inventory
    for row in (bolt, other):
        del row["test"]
        row.update(status="needs", needs=["new-mechanic"])
    write_ledger(bolt, other)
    assert not check("xyz")
    assert "needs new-mechanic, now a catalog card" in capsys.readouterr().out


def test_shared_ruling_can_have_card_specific_evidence(inventory, tmp_path, capsys):
    write, write_ledger, check, bolt, other = inventory
    other.pop("test")
    other.update(status="needs", needs=["missing-card"])
    write_ledger(bolt, other, dict(bolt, card="abc.third"))

    rows, classifications = census.ledger(tmp_path)
    digest = bolt["ruling_hash"]
    assert rows[bolt["card"], digest]["status"] == "tested"
    assert rows[other["card"], digest]["needs"] == ["missing-card"]
    assert classifications[digest] == {"summary": bolt["summary"]}

    write(
        "managym/cards/tests/cards/abc.rs",
        "#[test]\nfn is_a_spell() {}\n#[test]\nfn is_a_spell_two() {}\n",
    )
    write_ledger(
        bolt,
        dict(bolt, card="abc.third", test="cards::abc::is_a_spell_two"),
    )
    assert not check("xyz", dump=True)
    stub = json.loads(capsys.readouterr().out)
    assert "status" not in stub
    assert stub["summary"] == bolt["summary"]
    assert stub["existing_tests"] == [
        "cards::abc::is_a_spell",
        "cards::abc::is_a_spell_two",
    ]

    write_ledger(bolt, other)
    assert check()


def test_rejects_broken_ledger_at_the_line(inventory):
    write, write_ledger, check, bolt, other = inventory
    write_ledger(bolt, dict(bolt, published_at="2022-01-02"))
    with pytest.raises(ValueError, match=r"abc\.jsonl:2: duplicate ruling"):
        check()

    write_ledger(bolt, dict(other, summary="A different claim."))
    with pytest.raises(ValueError, match=r"xyz\.jsonl:1: inconsistent summary"):
        check()

    write(census.LEDGER / "abc.jsonl", "{broken}\n")
    with pytest.raises(ValueError, match=r"abc\.jsonl:1:"):
        check()


def test_rejects_malformed_upstream(inventory):
    write, _, check, _, _ = inventory
    bulk = write(
        "rulings.jsonl", '{"oracle_id":"a","source":"wotc","published_at":"2021-02-30"}'
    )
    with pytest.raises(ValueError, match=r"rulings.jsonl:1: invalid ruling"):
        census.rulings(bulk, {"a": "abc.bolt"})
    with pytest.raises(ValueError, match="no built cards in scope"):
        check("unknown")


def test_zero_ruling_shard_allows_unsorted_rows_and_rejects_duplicates(inventory):
    write, write_ledger, check, bolt, other = inventory
    write_ledger(bolt, other)
    path = census.LEDGER / "abc.none.txt"
    rows = "abc.new_mechanic\nabc.island\n"
    write(path, rows)
    assert check()
    write(path, rows + "abc.new_mechanic\n")
    with pytest.raises(
        ValueError, match=r"abc\.none\.txt:3: duplicate zero-ruling card"
    ):
        check()


@pytest.fixture
def offline(monkeypatch, capsys):
    def report(*args, status=0):
        monkeypatch.setattr(sys, "argv", ["rulings_census.py", "--transfer", *args])
        assert census.main() == status
        output = capsys.readouterr()
        if status:
            assert not output.out
            return output.err
        assert not output.err
        return output.out

    monkeypatch.setattr(census, "fetch", lambda _: pytest.fail("Scryfall download"))
    return report


@pytest.fixture
def transfer_inventory(inventory, tmp_path, monkeypatch):
    monkeypatch.setattr(census, "ROOT", tmp_path)
    write, write_ledger, _, bolt, other = inventory
    write_ledger(
        bolt,
        dict(bolt, ruling_hash="123456789abc", summary="Damage still counts."),
        other,
    )
    damage = {"replace": "ModifyDamage", "transform": {"PreventAndAddCounters": {}}}
    static = {
        "static": "Continuous",
        "modifications": [{"Replacement": damage}, "BecomeCreature"],
    }
    temporary = {
        "effect": "ApplyContinuous",
        "modification": {"Replacement": "Regenerate"},
    }
    data = "managym/cards/data"
    write(
        f"{data}/abc.json",
        json.dumps(
            [
                {"key": "abc.bolt", "statics": [static]},
                {
                    "key": "abc.island",
                    "back_face": {
                        "replacement_effects": [
                            {"replace": "ActiveIf", "effect": damage},
                        ],
                        "abilities": [
                            {"Activated": {"program": [temporary, temporary]}}
                        ],
                    },
                },
                {"key": "abc.new_mechanic", "statics": ["CantBeCountered"]},
            ]
        ),
    )
    write(
        f"{data}/xyz.json",
        json.dumps(
            [
                {
                    "key": "xyz.other",
                    "replacement_effects": [
                        {"replace": "ModifyDamage", "transform": {"PreventAndMill": {}}}
                    ],
                }
            ]
        ),
    )
    write(
        f"{data}/tokens.json", json.dumps([{"key": "token.copy", "statics": [static]}])
    )
    return write


def test_transfer_ranks_shared_shapes_and_counts_cards_once(
    transfer_inventory, offline
):
    output = offline()
    assert [line for line in output.splitlines() if not line.startswith(" ")] == [
        "DamageTransform::PreventAndAddCounters (2 cards: 1 sparse, 1 cousin)",
        "DamageTransform::PreventWithSideEffect (3 cards: 2 sparse, 1 cousin)",
        "ReplacementEffect::ModifyDamage (3 cards: 2 sparse, 1 cousin)",
        "StaticAbility::Continuous/Replacement (2 cards: 1 sparse, 1 cousin)",
    ]
    assert "    abc.island (none)" in output
    assert "    xyz.other (1 ruling)" in output
    assert "    abc.bolt (2 rulings)\n      - The object is a spell." in output


def test_set_filters_only_targets_and_includes_reprints(transfer_inventory, offline):
    args = "--json", "--primitive", "DamageTransform::PreventWith"
    expected = {
        "primitive": "DamageTransform::PreventWithSideEffect",
        "family_size": 3,
        "targets": {"xyz.other": 1},
        "cousins": {"abc.bolt": ["The object is a spell.", "Damage still counts."]},
    }
    assert json.loads(offline(*args, "--set", "xyz")) == expected
    assert "3 cards: 1 of 2 sparse, 1 cousin" in offline("--set", "xyz")
    assert offline(*args, "--set", "xyz", "--max-family", "2") == ""
    expected["targets"]["abc.island"] = 0
    assert json.loads(offline(*args, "--set", "abc", "--max-family", "3")) == expected
    assert "no built cards in scope" in offline("--set", "bad", status=1)


def test_transfer_reports_invalid_inputs(transfer_inventory, offline):
    write = transfer_inventory
    write("managym/cards/data/abc.json", "{broken}")
    assert "Expecting property name" in offline(status=1)
    write(census.LEDGER / "abc.none.txt", "abc.bolt\n")
    assert "abc.bolt: listed as zero-ruling" in offline(status=1)
    write(census.LEDGER / "abc.none.txt", "xyz.other\n")
    assert "abc.none.txt:1: misplaced card" in offline(status=1)


def test_primitives_resolve_unit_and_newtype_variants_in_granted_abilities():
    card = {
        "statics": ["CantBeCountered", {"Ward": {"Mana": "{1}"}}],
        "replacement_effects": ["EntersPrepared", {"EntersTappedUnless": {}}],
        "program": [
            {
                "effect": "ApplyContinuous",
                "modification": {"Replacement": "Regenerate"},
            },
            {
                "effect": "ApplyContinuous",
                "modification": {"GrantStatic": {"Plot": {}}},
            },
        ],
    }
    assert set(census.primitives(card)) == {
        "StaticAbility::CantBeCountered",
        "StaticAbility::Ward",
        "ReplacementEffect::EntersPrepared",
        "ReplacementEffect::EntersTappedUnless",
        "StaticAbility::Continuous/Replacement",
        "ReplacementEffect::Regenerate",
        "StaticAbility::Continuous/GrantStatic",
        "StaticAbility::Plot",
    }


def test_prevention_family_matches_unpreventable_damage_in_rust():
    source = (census.ROOT / "managym/state/src/card.rs").read_text("utf-8")
    body = source.split("fn applies_when_unpreventable(", 1)[1].split("\n    }", 1)[0]
    arms = re.findall(r"(Self::.*?)(?:=>\s*(true|false))", body, re.DOTALL)
    assert census.PREVENT_WITH_SIDE_EFFECT == {
        variant
        for patterns, result in arms
        if result == "true"
        for variant in re.findall(r"Self::(Prevent\w*)", patterns)
    }


def test_real_catalog_transfers_unpreventable_damage_rulings(offline):
    families = [json.loads(line) for line in offline("--json").splitlines()]
    assert all(row["family_size"] <= 25 for row in families)
    by_name = {row["primitive"]: row for row in families}
    family = by_name["DamageTransform::PreventWithSideEffect"]
    assert family["targets"].items() >= {
        ("spm.anti_venom_horrifying_healer", 0),
        ("vow.magma_pummeler", 1),
        ("dsk.the_mindskinner", 1),
    }
    for card in ("m21.nine_lives", "thb.polukranos_unchained"):
        assert any("prevent" in summary for summary in family["cousins"][card])
