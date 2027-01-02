import gzip
from http.client import IncompleteRead, RemoteDisconnected
from io import BytesIO
import json
import shutil
import sys
from urllib.error import HTTPError, URLError

import pytest

from scripts import judge_qa_census as census

ARCHIVE_URL = f"{census.SITE}/archive?year=2024"
COLUMN_URL = f"{census.SITE}/article/4318"
ANCHORLESS_URL = f"{census.SITE}/article/4142"
QUESTION = {"anchor": "q1", "cards": [], "cites": ["608.2c"]}


def article(body):
    return f'<i>Published on 11/18/2024</i><h1 class="articleTitle">A column</h1>{body}<a name="comments">'


def anchor(n):
    return f'<span class="artanchor" id="q{n}"><b>Q:</b></span>'


def test_rule_list_keeps_two_letter_subrules():
    # 704.5 runs past z: speed's state-based action is 704.5aa.
    source = (
        "These rules are effective as of November 6, 2026.\n"
        "704.5z A role rule.\n704.5aa A speed rule.\n"
    )
    assert census.parse_rules(source) == {"704.5z", "704.5aa"}


def test_quiz_options_use_question_cards_but_not_answer_analogies():
    column = census.Column(4324, "2024-11-18", "Quiz")
    source = article(
        anchor(1)
        + """
        <a href="/Card?name=Pyroclasm" class="autocard">the sweeper</a> resolves.
        <b>A:</b> The answer is...
        <blockquote>A: <a class="autocard" href="/Card/42"><i>Plains</i></a>.</blockquote>
        <b>The answer is</b> CR 608.2c and 608.2c.
        <a class="autocard" href="/Card?name=Other+Spell">Other Spell</a> is analogous.
        <hr>
        """
    )
    (question,) = census.questions(column, source)
    assert question.url == f"{column.url}#q1"
    assert question.cards == ("Pyroclasm", "Plains")
    assert question.cites == ("608.2c",)
    _, required = census.classify([question], {"pyroclasm": "ice.pyroclasm"})
    assert required == {question.url}


def test_topsy_turvy_pairs_each_question_with_its_preceding_answer():
    source = article(
        "<b>A:</b> Rule 101.2."
        + anchor(1)
        + "Does this work?<hr><b>A:</b> Rule 608.2c."
        + anchor(2)
        + "What resolves?<hr>"
    )
    questions = census.questions(
        census.Column(3459, "2024-11-18", "Topsy Turvy"), source
    )
    assert [question.cites for question in questions] == [("101.2",), ("608.2c",)]


@pytest.mark.parametrize(
    ("body", "message"),
    [
        (anchor(1) + "What resolves?", r"#q1: missing answer marker"),
        (anchor(2) + "<b>A:</b> No.", r"#q2: expected anchor q1"),
        ("A truncated column", r"no question anchors"),
    ],
)
def test_invalid_question_markup_identifies_its_source(body, message):
    column = census.Column(4318, "2024-11-18", "A column")
    with pytest.raises(ValueError, match=message):
        census.questions(column, article(body))


def test_closed_set_scope_resolves_back_faces_and_ignores_true_basics():
    column = census.Column(4400, "2024-11-18", "A column")
    faces = {"frontface": "fdn.front_face", "backface": "fdn.front_face"}
    built = census.Question(
        column, "q1", ("Back Face", "Snow-Covered Island", "Wastes"), ()
    )
    missing = census.Question(column, "q2", ("Back Face", "Unbuilt Card"), ())
    candidates, required = census.classify([built, missing], faces)
    assert candidates == {built.url: built}
    assert required == {built.url}


def test_required_questions_are_candidates_even_without_catalog_links():
    foundations = census.Column(4314, "2024-11-11", "Foundations")
    quiz = census.Column(4302, "2024-10-21", "Quiz")
    questions = [
        census.Question(foundations, "q1", ("Missing",), ()),
        census.Question(quiz, "q1", (), ()),
    ]
    candidates, required = census.classify(questions, {})
    assert list(candidates.values()) == questions
    assert required == candidates.keys()


def test_catalog_links_include_printed_names_faces_and_insets(tmp_path):
    data = tmp_path / "managym/cards/data"
    data.mkdir(parents=True)
    split = {"left": {"name": "Fire"}, "right": {"name": "Ice"}}
    cards = [
        {"key": "abc.a_and_b", "name": "A & B", "back_face": {"name": "Reverse"}},
        {"key": "abc.fire_ice", "name": "Fire // Ice", "inset": {"Split": split}},
    ]
    spells = {
        "Adventure": "Stomp",
        "Omen": "Claim Territory",
        "Prepared": "Heroic Stanza",
    }
    for kind, spell in spells.items():
        cards.append(
            {
                "key": f"abc.{kind.lower()}",
                "name": kind,
                "inset": {kind: {"name": spell}},
            }
        )
    (data / "abc.json").write_text(json.dumps(cards))
    catalog = census.catalog_names(tmp_path)
    for name in ("A & B", "Reverse", "A & B // Reverse"):
        assert catalog[census.name_key(name)] == "abc.a_and_b"
    for name in ("Fire", "Ice", "Fire // Ice"):
        assert catalog[census.name_key(name)] == "abc.fire_ice"
    for kind, spell in spells.items():
        for name in (spell, f"{kind} // {spell}"):
            assert catalog[census.name_key(name)] == f"abc.{kind.lower()}"


def test_committed_index_contains_every_pinned_column_and_question():
    columns, scanned, _ = census.load_index()
    assert len(columns) == sum(census.ISSUES.values()) == 236
    assert len(scanned) == 4307


def test_real_catalog_judge_qa_ledger_is_closed(monkeypatch):
    def offline(*args, **kwargs):
        pytest.fail("offline census check attempted to use the network or cache")

    monkeypatch.setattr(census, "urlopen", offline)
    monkeypatch.setattr(census, "default_cache_dir", offline)
    monkeypatch.setattr(sys, "argv", ["judge_qa_census.py", "check"])

    assert census.main() == 0


def test_narrowing_census_window_uses_the_committed_index(monkeypatch):
    monkeypatch.setattr(census, "SINCE", "2022-01-01")

    columns, scanned, _ = census.load_index()

    assert len(columns) == 184
    assert {question.column for question in scanned} == set(columns)


@pytest.fixture
def census_checkout(tmp_path, monkeypatch):
    monkeypatch.setattr(census, "ROOT", tmp_path)
    monkeypatch.setattr(census, "LEDGER", tmp_path / "judge_qa.jsonl")
    monkeypatch.setattr(census, "INDEX", tmp_path / "judge_qa_index.json")
    monkeypatch.setattr(census, "ISSUES", {2024: 1})
    monkeypatch.setattr(
        census, "catalog_names", lambda root: {"newspell": "fdn.new_spell"}
    )
    monkeypatch.setattr(sys, "argv", ["judge_qa_census.py", "check"])


@pytest.fixture
def index_data(census_checkout):
    return {
        "cr_effective_date": "2026-11-06",
        "cr_rules": ["608.2c"],
        "columns": [
            {
                "id": 4318,
                "date": "2024-11-18",
                "title": "A column",
                "questions": [QUESTION],
            }
        ],
    }


def test_mine_and_check_optional_questions(index_data, monkeypatch, capsys):
    column = index_data["columns"][0]
    column["id"] = 4400
    column["questions"] = [
        dict(QUESTION, anchor=f"q{i}", cards=cards)
        for i, cards in enumerate(
            [
                ["Bonecrusher Giant // Stomp"],
                ["Stomp", "The One Ring"],
                ["The One Ring"],
                ["Stomp", "Unbuilt"],
                ["Island"],
                [],
            ],
            start=1,
        )
    ]
    census.INDEX.write_text(json.dumps(index_data))
    names = dict.fromkeys(
        ["bonecrushergiantstomp", "stomp", "bonecrushergiant"], "eld.bonecrusher_giant"
    )
    names["theonering"] = "ltr.the_one_ring"
    monkeypatch.setattr(census, "catalog_names", lambda root: names)
    census.LEDGER.write_text(
        json.dumps(
            {
                "url": f"{census.SITE}/article/4400#q1",
                "date": column["date"],
                "status": "out-of-scope",
                "cites": ["608.2c"],
            }
        )
    )

    def mine(*filters):
        monkeypatch.setattr(sys, "argv", ["judge_qa_census.py", "mine", *filters])
        assert census.main() == 0
        return [
            json.loads(line)["url"].split("#")[1]
            for line in capsys.readouterr().out.splitlines()
        ]

    assert mine() == ["q1", "q2", "q3"]
    assert mine("--card", "Stomp") == ["q1", "q2"]
    assert mine(
        "--card", "bonecrusher giant", "--card", "the one ring", "--unmined"
    ) == ["q2", "q3"]
    assert mine("--set", "eld", "--card", "The One Ring") == ["q2"]
    assert mine("--set", "LTR", "--set", "eld") == ["q1", "q2", "q3"]
    for flag, error in [("--card", "no built card named"), ("--set", "printed in")]:
        monkeypatch.setattr(sys, "argv", ["judge_qa_census.py", "mine", flag, "typo"])
        assert census.main() == 1
        assert f"{error}: typo" in capsys.readouterr().err

    monkeypatch.setattr(sys, "argv", ["judge_qa_census.py"])
    assert census.main() == 0
    output = capsys.readouterr().out
    assert "required: 0 (tested 0, blocked 0, out-of-scope 0)" in output
    assert "candidates: 3, rows 1 (2 unmined)" in output
    names.clear()
    assert census.main() == 1
    assert "no longer belongs to the census" in capsys.readouterr().out


def test_nested_card_witness_reports_ignored_divergence(tmp_path, monkeypatch):
    monkeypatch.setattr(census, "ROOT", tmp_path)
    source = tmp_path / "managym/cards/tests/cards/dsk.rs"
    source.parent.mkdir(parents=True)
    source.write_text(
        'mod rooms {\n    #[test]\n    #[ignore = "a0123f: divergence"]\n    fn example() {}\n}\n',
        encoding="utf-8",
    )
    path = "cards::dsk::rooms::example"
    assert census.ignored_witnesses([{"status": "tested", "test": path}]) == {
        path: "a0123f: divergence"
    }


def test_check_covers_every_question_and_rejects_drift(index_data, tmp_path, capsys):
    census.INDEX.write_text(json.dumps(index_data), encoding="utf-8")
    ledger = census.LEDGER
    ledger.touch()
    assert census.main() == 1
    assert "missing ledger rows: 1" in capsys.readouterr().out

    source = tmp_path / "managym/tests/rules/witnesses.rs"
    source.parent.mkdir(parents=True)
    source.write_text(
        '#[test]\n#[ignore = "a0123f: engine divergence"]\nfn example() {}\n',
        encoding="utf-8",
    )
    row = {
        "url": f"{census.SITE}/article/4318#q1",
        "date": "2024-11-18",
        "rule": "608.2c",
        "status": "tested",
        "test": "rules::witnesses::example",
        "cites": ["608.2c"],
        "superseded": "The wording changed.",
    }

    def write(*rows):
        ledger.write_text(
            "".join(json.dumps(row) + "\n" for row in rows), encoding="utf-8"
        )

    write(row)
    assert census.main() == 0
    result = capsys.readouterr().out
    assert "missing ledger rows: 0" in result
    assert "stale ledger rows: 0" in result
    assert "superseded 1, disagreement 0, ignored divergences 1" in result
    assert "rules::witnesses::example: a0123f: engine divergence" in result

    write(row, dict(row, url=row["url"].replace("#q1", "#q2")))
    assert census.main() == 1
    assert "no such question anchor" in capsys.readouterr().out

    write(dict(row, status="needs", needs=["new-spell"], rule="608.2z"))
    assert census.main() == 1
    result = capsys.readouterr().out
    assert "needs new-spell, now a catalog card" in result
    assert "not a current CR subrule: 608.2z" in result

    write(row, row)
    assert census.main() == 1
    assert "duplicate ledger URL" in capsys.readouterr().err


@pytest.mark.parametrize(
    ("key", "value", "message"),
    [
        ("cr_effective_date", "2026-10-01", "Comprehensive Rules"),
        ("columns", [], "expected archive counts"),
    ],
)
def test_readers_report_index_pins_that_disagree(
    index_data, monkeypatch, capsys, key, value, message
):
    index_data[key] = value
    census.INDEX.write_text(json.dumps(index_data), encoding="utf-8")
    monkeypatch.setattr(sys, "argv", ["judge_qa_census.py", "mine"])
    assert census.main() == 1
    error = capsys.readouterr().err
    assert error.startswith("stale index (")
    assert message in error
    assert error.endswith("); run fetch\n")


@pytest.mark.parametrize("content", [None, b"{", b"\xff"])
def test_check_reports_missing_or_unreadable_index(census_checkout, capsys, content):
    if content is not None:
        census.INDEX.write_bytes(content)
    assert census.main() == 1
    error = capsys.readouterr().err
    assert error.startswith("stale index (")
    assert error.endswith("); run fetch\n")


@pytest.fixture
def fetch_fixture(census_checkout, tmp_path, monkeypatch):
    monkeypatch.setattr(census, "ISSUES", {2024: 2})
    monkeypatch.setattr(
        sys,
        "argv",
        [
            "judge_qa_census.py",
            "fetch",
            "--delay",
            "0",
            "--timeout",
            "7",
            "--retries",
            "1",
            "--cache-dir",
            str(tmp_path / "cache"),
        ],
    )
    sources = {
        census.CR: b"\xef\xbb\xbfThese rules are effective as of November 6, 2026.\n"
        b"608.2c Fictional rule description.\n",
        ARCHIVE_URL: b"""
            <div class="excerpt-category">11/18/2024</div>
            <h2><a href="/article/4142">An unanchored column</a></h2>
            <div class="excerpt-category">11/18/2024</div>
            <h2><a href="/article/4318">A column</a></h2>
            <a href="article/4319">Deutsch</a>
            """,
        ANCHORLESS_URL: article(
            "".join(
                f"<b>Question #{n}:</b> Question? <b>A:</b> Answer. <hr>"
                for n in range(1, 21)
            )
        ).encode(),
        COLUMN_URL: article(anchor(1) + "Question? <b>A:</b> CR 608.2c.").encode(),
    }
    requests = []
    failures = []

    def urlopen(request, *, timeout):
        url = request.full_url
        requests.append(url)
        assert timeout == 7
        assert request.get_header("Accept-encoding") == "gzip"
        content = gzip.compress(sources[url])
        if url == COLUMN_URL and failures:
            failure = failures.pop(0)
            if isinstance(failure, Exception):
                raise failure
            content = (
                content[:10] if failure == "gzip" else gzip.compress(b"partial HTML")
            )
        response = BytesIO(content)
        response.headers = {"Content-Encoding": "gzip"}
        return response

    monkeypatch.setattr(census, "urlopen", urlopen)
    return tmp_path / "cache", requests, failures


@pytest.mark.parametrize(
    "failure",
    [
        "gzip",
        "html",
        IncompleteRead(b"partial"),
        TimeoutError(),
        RemoteDisconnected(),
        URLError("archive unavailable"),
        *(
            HTTPError(COLUMN_URL, code, "temporary", {}, None)
            for code in (408, 429, 503)
        ),
    ],
)
def test_fetch_retries_transient_failures(fetch_fixture, failure):
    _, requests, failures = fetch_fixture
    failures.append(failure)
    assert census.main() == 0
    assert requests == [census.CR, ARCHIVE_URL, ANCHORLESS_URL, COLUMN_URL, COLUMN_URL]


def test_check_and_mine_read_only_the_fetched_index(
    fetch_fixture, index_data, monkeypatch, capsys
):
    cache, _, _ = fetch_fixture
    assert census.main() == 0
    index_data["columns"].insert(
        0,
        {
            "id": 4142,
            "date": "2024-11-18",
            "title": "An unanchored column",
            "questions": [{"anchor": None, "cards": [], "cites": []}] * 20,
        },
    )
    assert json.loads(census.INDEX.read_text(encoding="utf-8")) == index_data
    capsys.readouterr()

    def offline(*args, **kwargs):
        pytest.fail("offline reader attempted to use the network or cache")

    shutil.rmtree(cache)
    monkeypatch.setattr(census, "urlopen", offline)
    monkeypatch.setattr(census, "default_cache_dir", offline)
    census.LEDGER.write_text(
        json.dumps(
            {
                "url": COLUMN_URL + "#q1",
                "date": "2024-11-18",
                "rule": "608.2c",
                "status": "out-of-scope",
                "cites": ["608.2c"],
            }
        )
        + "\n",
        encoding="utf-8",
    )
    monkeypatch.setattr(sys, "argv", ["judge_qa_census.py", "check"])
    assert census.main() == 0
    assert "index: 2 columns (21 questions)" in capsys.readouterr().out
    monkeypatch.setattr(sys, "argv", ["judge_qa_census.py", "mine"])
    assert census.main() == 0
    assert json.loads(capsys.readouterr().out)["url"] == COLUMN_URL + "#q1"


def test_fetch_preserves_index_and_resumes_after_truncation(fetch_fixture, capsys):
    cache, requests, failures = fetch_fixture
    census.INDEX.write_bytes(b"previous index")
    failures.extend(["html", "gzip"])

    assert census.main() == 1
    assert COLUMN_URL in capsys.readouterr().err
    assert requests == [census.CR, ARCHIVE_URL, ANCHORLESS_URL, COLUMN_URL, COLUMN_URL]
    assert not (cache / "cranial_insertion/article_4318.html").exists()
    assert census.INDEX.read_bytes() == b"previous index"

    requests.clear()
    assert census.main() == 0
    assert requests == [COLUMN_URL]
    assert len(census.load_index()[1]) == 21


def test_fetch_repairs_cached_html_and_stops_on_permanent_http_error(
    fetch_fixture, capsys
):
    cache, requests, failures = fetch_fixture
    assert census.main() == 0
    original = census.INDEX.read_bytes()
    column = cache / "cranial_insertion/article_4318.html"
    column.write_bytes(b"<html>incomplete")
    requests.clear()
    failures.append(HTTPError(COLUMN_URL, 404, "not found", {}, None))

    assert census.main() == 1
    assert f"{COLUMN_URL}: HTTP Error 404" in capsys.readouterr().err
    assert requests == [COLUMN_URL]
    assert column.read_bytes() == b"<html>incomplete"
    assert census.INDEX.read_bytes() == original

    requests.clear()
    assert census.main() == 0
    assert requests == [COLUMN_URL]
    assert column.read_text(encoding="utf-8").endswith('<a name="comments">')
    assert census.INDEX.read_bytes() == original
