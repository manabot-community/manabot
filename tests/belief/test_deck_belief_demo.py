import math
from pathlib import Path

import pytest

from experiments import deck_belief
from experiments.deck_belief import main
from manabot.belief.deck_belief import DeckBelief, Format, UniformDeckBelief
from manabot.belief.deck_gameplay import JournalCursor, replay_closed_game
from manabot.belief.state import ViewerHistory
from manabot.pools import Pool, PoolCorpus, PoolProvenance, held_out_ids
from manabot.sim.search.deck_worlds import ClosedFlatMCScores
import managym


@pytest.fixture
def tiny_corpus(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> Path:
    basics = ("Island", "Mountain", "Plains")
    ids = ("a", "b", "c")
    held_out = held_out_ids(ids, 1)
    corpus = PoolCorpus(
        pools=tuple(
            Pool(
                id=pool_id,
                cards={},
                human_build={basic: 40},
                split="held_out" if pool_id in held_out else "train",
            )
            for pool_id, basic in zip(ids, basics, strict=True)
        ),
        provenance=PoolProvenance(
            source_corpus_sha256="0" * 64,
            source_dump_sha256="0" * 64,
            url="",
            attribution="",
            license="",
            held_out_count=1,
            basic_lands=basics,
            human_build_indexes=dict.fromkeys(ids, 0),
        ),
    )
    path = tmp_path / "pools.json"
    path.write_text(corpus.model_dump_json(), encoding="utf-8")
    monkeypatch.setenv("ETUDE_INPUTS_DIR", str(tmp_path))
    return path


def test_baselines_prints_held_out_table_and_closed_root(
    tiny_corpus: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    main(["baselines"])

    output = capsys.readouterr().out
    heading, columns, *rows = output.split("\n\nClosed TLA root", 1)[0].splitlines()
    assert heading == "Held-out nats per draw (2 train, 1 held out)"
    assert columns.split() == ["Known", "Uniform", "EM", "(1)", "EM", "(64)"]
    assert [int(row.split()[0]) for row in rows] == [0, 4, 8, 12, 16, 20, 28]
    assert all(
        len(row.split()) == 4 and all(math.isfinite(float(n)) for n in row.split()[1:])
        for row in rows
    )
    assert "Known opponent main-deck cards: 1 Plains" in output
    assert output.count("ESS 3.00 | 0 infeasible | 0 exhausted") == 3
    assert output.count("nonland copies by color") == 9
    assert (
        output.count("Cast Fire Nation Cadets:") == output.count("Pass priority:") == 3
    )


def test_demo_compares_hypothesizer_and_baselines_to_open_root(
    tiny_corpus: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    def fake_hypothesizer(fmt: Format, checkpoint: Path | None) -> DeckBelief:
        assert checkpoint is None
        return UniformDeckBelief(fmt)

    search = deck_belief.closed_flat_mc_scores

    def score_closed(
        game: managym.Env,
        belief: DeckBelief,
        history: ViewerHistory,
        *,
        decks: int,
        rollouts: int,
        seed: int,
    ) -> ClosedFlatMCScores:
        assert (decks, rollouts, seed) == (3, 4, 23)
        assert not game.known_decklist(history.viewer).complete
        return search(game, belief, history, decks=decks, rollouts=rollouts, seed=seed)

    monkeypatch.setattr(deck_belief, "load_demo_hypothesizer", fake_hypothesizer)
    monkeypatch.setattr(deck_belief, "closed_flat_mc_scores", score_closed)
    main(["demo", "--seed", "23"])

    output = capsys.readouterr().out
    closed, ceiling = output.strip().split("\n\nOpen-decklist ceiling | ")
    root, *arms = closed.split("\n\n")
    assert "Known opponent main-deck cards: 1 Plains" in root
    assert [arm.split(" | ", 1)[0] for arm in arms] == [
        "Uniform",
        "EM (64)",
        "Hypothesizer (live)",
    ]
    actions = ["Cast Fire Nation Cadets", "Pass priority"]
    for arm in arms:
        assert "ESS 3.00 | 0 infeasible | 0 exhausted | 24 rollouts" in arm
        assert arm.count("nonland copies by color") == 3
        assert [line.strip().split(":")[0] for line in arm.splitlines()[-2:]] == actions

    open_game, obs = deck_belief.authored_root("open")
    assert open_game.known_decklist(obs.agent.player_index).complete
    scores, simulations, caps = open_game.flat_mc_scores(3, 4, 23)
    assert ceiling.splitlines() == [
        f"{simulations} rollouts, {caps} capped",
        *(
            f"  {action}: {score:.3f}"
            for action, score in zip(actions, scores, strict=True)
        ),
    ]


def test_heuristic_journal_replays_only_completed_closed_games(
    tiny_corpus: Path,
    tmp_path: Path,
) -> None:
    pools = PoolCorpus.read(tiny_corpus).pools
    games = tmp_path / "games" / "live.jsonl"
    capped = deck_belief.play_and_record_closed_games(
        pools, games, num_games=1, max_steps=1
    )
    assert capped["capped"] == 1 and not games.read_bytes()

    cursor = JournalCursor()

    def replay(attempted: int, completed: int) -> None:
        nonlocal cursor
        cursor, [(_, game, skip)] = cursor.read_new_games(games.parent)
        assert game.seed == attempted - 1
        assert completed == attempted
        assert all(player.mana_payment == "auto" for player in game.players)
        assert sum(1 for _ in replay_closed_game(game, skip_trivial=skip)) == len(
            game.actions
        )

    stats = deck_belief.play_and_record_closed_games(
        pools, games, num_games=2, on_game=replay
    )
    assert stats["completed"] == len(cursor.seen_keys) == 2


def test_held_out_heuristic_keeps_each_target_and_its_gameplay(
    tiny_corpus: Path,
) -> None:
    pools = PoolCorpus.read(tiny_corpus).pools
    fmt = managym.format.Limited.of_boosters(["tla"])
    decks = {pool.id: deck_belief.deck(pool) for pool in pools}
    rows, stats, feasibility = deck_belief.collect_held_out_gameplay_rows(
        pools, decks, deck_belief.format_cards(fmt), {"uniform": UniformDeckBelief(fmt)}
    )
    assert stats["games"] == 2
    assert {row.pool_id for row in rows} == set(decks)
    assert all(row.evidence.gameplay is not None for row in rows)
    assert feasibility["uniform"]["roots"] >= 2
