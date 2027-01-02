from pathlib import Path
p=Path('tests/infra/test_judge_qa_census.py')
s=p.read_text().replace("census.in_scope(", "census.required(")
s=s.replace('def test_committed_index_contains', '''def test_required_questions_are_candidates_even_without_catalog_links():
    foundations = census.Column(4314, "2024-11-11", "Foundations")
    quiz = census.Column(4302, "2024-10-21", "Quiz")
    for question in (
        census.Question(foundations, "q1", ("Missing",), ()),
        census.Question(quiz, "q1", (), ()),
    ):
        assert census.required(question, {})
        assert census.candidate(question, {})


def test_catalog_links_include_printed_names_faces_and_insets(tmp_path):
    data = tmp_path / census.CARD_ROOT / "data"
    data.mkdir(parents=True)
    cards = [
        {"key": "abc.a_and_b", "name": "A & B", "back_face": {"name": "Reverse"}},
        {"key": "abc.fire_ice", "name": "Fire // Ice",
         "inset": {"Split": {"left": {"name": "Fire"}, "right": {"name": "Ice"}}}},
        *[{"key": f"abc.{kind.lower()}", "name": kind, "inset": {kind: {"name": spell}}}
          for kind, spell in [("Adventure", "Stomp"), ("Omen", "Claim Territory"), ("Prepared", "Heroic Stanza")]],
    ]
    (data / "abc.json").write_text(json.dumps(cards))
    catalog = census.catalog_names(tmp_path)
    for card, names in zip(cards, [
        ["A & B", "Reverse", "A & B // Reverse"],
        ["Fire", "Ice", "Fire // Ice"],
        ["Stomp", "Adventure // Stomp"], ["Claim Territory"], ["Heroic Stanza"],
    ], strict=True):
        for name in names:
            assert catalog[census.name_key(name)] == card["key"]


def test_committed_index_contains''')
s=s.replace('def test_nested_card_witness', '''def test_mine_and_check_optional_questions(index_data, monkeypatch, capsys):
    column = index_data["columns"][0]
    column["id"] = 4400
    column["questions"] = [
        dict(QUESTION, anchor=f"q{i}", cards=cards)
        for i, cards in enumerate([
            ["Bonecrusher Giant // Stomp"], ["Stomp", "The One Ring"],
            ["The One Ring"], ["Stomp", "Unbuilt"], ["Island"], [],
        ], start=1)
    ]
    census.INDEX.write_text(json.dumps(index_data))
    names = dict.fromkeys(["bonecrushergiantstomp", "stomp", "bonecrushergiant"], "eld.bonecrusher_giant")
    names["theonering"] = "ltr.the_one_ring"
    monkeypatch.setattr(census, "catalog_names", lambda root: names)
    census.LEDGER.write_text(json.dumps({
        "url": f"{census.SITE}/article/4400#q1", "date": column["date"],
        "status": "out-of-scope", "cites": ["608.2c"],
    }))

    def mine(*filters):
        monkeypatch.setattr(sys, "argv", ["judge_qa_census.py", "mine", *filters])
        assert census.main() == 0
        return [json.loads(line)["url"].split("#")[1] for line in capsys.readouterr().out.splitlines()]

    assert mine() == ["q1", "q2", "q3"]
    assert mine("--card", "Stomp") == ["q1", "q2"]
    assert mine("--card", "bonecrusher giant", "--card", "the one ring", "--unmined") == ["q2", "q3"]
    assert mine("--set", "eld", "--card", "The One Ring") == ["q2"]
    assert mine("--set", "LTR", "--set", "eld") == ["q1", "q2", "q3"]

    monkeypatch.setattr(sys, "argv", ["judge_qa_census.py"])
    assert census.main() == 0
    output = capsys.readouterr().out
    assert "required: 0 (tested 0, blocked 0, out-of-scope 0)" in output
    assert "candidates: 3, rows 1 (2 unmined)" in output
    names.clear()
    assert census.main() == 1
    assert "no longer belongs to the census" in capsys.readouterr().out


def test_nested_card_witness''')
p.write_text(s)
