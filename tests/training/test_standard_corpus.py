"""Standard appearances stay connected across dates and isolated from Limited."""

from collections import Counter
from hashlib import sha256
import json
from math import lcm
from pathlib import Path

import numpy as np
import pytest

from manabot.pools import Pool
from manabot.recipes import limited_pools
from manabot.recipes.standard_corpus import (
    STANDARD_CORPUS,
    StandardCorpus,
    TournamentList,
    admit_standard_corpus,
    build_standard_training_roster,
    load_standard_corpus,
    standard_corpus_input,
    swap_distance,
)
import managym
from scripts.standard_corpus import capture_event, import_sample


def test_rejected_bridge_keeps_transitive_neighbors_together() -> None:
    entries = [
        TournamentList(
            deck_id=str(i),
            event_id="93781" if i == 1 else "95253",
            event_label="Event",
            weight=1,
            source_label="Dimir Control",
            main={"Island": 60 - n, "Swamp": n},
            sideboard={"Unknown test card": 1} if i in (2, 4) else {},
        )
        for i, n in [(3, 12), (1, 4), (2, 8), (4, 17)]
    ]
    corpus = StandardCorpus.from_lists(entries, "0" * 64)
    assert [(d.cluster_id, d.split) for d in corpus.decks] == [
        ("1", "train"),
        ("1", "train"),
        ("1", "train"),
        ("4", "held_out_late"),
    ]
    full = admit_standard_corpus(corpus, include_sideboard=True)
    assert set(full.rejected) == {"2", "4"}
    assert [(d.deck_id, d.cluster_id) for d in full.admitted] == [
        ("1", "1"),
        ("3", "1"),
    ]

    forged = corpus.model_dump()
    forged["decks"][2].update(cluster_id="3", split="held_out_late")
    with pytest.raises(ValueError, match="partition"):
        StandardCorpus.model_validate(forged)


def test_cached_capture_preserves_source_and_admits_sideboards_separately(
    tmp_path: Path,
) -> None:
    (tmp_path / "event_93781.html").write_text(
        '<a href="?e=93781&d=912137&f=ST">&rarr;</a>'
    )
    raw = b"60 Forest\nSideboard\n1 Unknown test card\n"
    (tmp_path / "deck_912137.txt").write_bytes(raw)
    capture_event(93781, "Worlds", 4, tmp_path)
    receipt = json.loads((tmp_path / "receipts.json").read_text())
    assert receipt["deck_912137.txt"]["sha256"] == sha256(raw).hexdigest()
    sample = tmp_path / "sample_census.json"
    corpus = import_sample(sample)
    assert corpus.source_sha256 == sha256(sample.read_bytes()).hexdigest()
    (deck,) = admit_standard_corpus(corpus).admitted
    assert (deck.source_label, deck.archetype, deck.weight) == (
        "→",
        "Selesnya Aggro",
        4,
    )
    admission = admit_standard_corpus(corpus, include_sideboard=True)
    (issue,) = admission.rejected[deck.deck_id]
    assert (issue.section, issue.card_name) == ("sideboard", "Unknown test card")


def test_staged_input_must_match_the_manifest(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setenv("ETUDE_INPUTS_DIR", str(tmp_path))
    with pytest.raises(FileNotFoundError, match="manabot.data fetch"):
        load_standard_corpus()
    (tmp_path / standard_corpus_input().name).write_text("{}")
    with pytest.raises(ValueError, match="SHA-256 mismatch"):
        load_standard_corpus()


@pytest.mark.experiment_data(STANDARD_CORPUS)
def test_frozen_metagame_admission_and_split_distances() -> None:
    corpus = load_standard_corpus()
    assert len(corpus.decks) == 88
    assert sum(d.weight for d in corpus.decks) == 176
    main = admit_standard_corpus(corpus)
    for admission in (main, admit_standard_corpus(corpus, include_sideboard=True)):
        assert len(admission.admitted) == 87
        assert sum(d.weight for d in admission.admitted) == 174
        assert set(admission.rejected) == {"913720"}
        (issue,) = admission.rejected["913720"]
        assert (issue.code, issue.card_name) == ("unknown", "Kili the Resourceful")

    train = [d for d in main.admitted if d.split == "train"]
    unseen = [d for d in main.admitted if d.split == "held_out_archetype"]
    late = [d for d in main.admitted if d.split == "held_out_late"]
    assert [len(group) for group in (train, unseen, late)] == [45, 14, 28]
    assert [len({d.cluster_id for d in group}) for group in (train, unseen, late)] == [
        22,
        7,
        22,
    ]
    assert len({d.cluster_id for d in main.admitted}) == 51
    assert len({d.archetype for d in main.admitted}) == 23
    assert {d.archetype for d in unseen} == {
        "Dimir Aggro",
        "Orzhov Amalia",
        "UW Control",
    }
    assert {d.archetype for d in unseen}.isdisjoint(d.archetype for d in train)
    assert {d.event_id for d in late} == {"95253", "95255", "95486"}
    assert min(swap_distance(a, b) for a in train for b in unseen) == 36
    assert min(swap_distance(a, b) for a in train for b in late) == 5

    pure, schedule = build_standard_training_roster(main)
    assert schedule is None
    assert pure.decklists == "closed"
    archetype_counts = Counter(d.archetype for d in train)
    per_archetype = lcm(*archetype_counts.values())
    assert len(archetype_counts) == 15
    assert per_archetype == 770
    assert (
        pure.entry_ids
        and len(pure.decks) == len(set(pure.entry_ids)) == 15 * per_archetype
    )
    assert Counter(d.identity for d in pure.decks) == Counter(
        managym.Deck(d.main).identity
        for d in train
        for _ in range(per_archetype // archetype_counts[d.archetype])
    )
    deck_archetype = {d.deck_id: d.archetype for d in train}
    roster_archetypes = Counter(
        deck_archetype[entry_id.split(":")[1]] for entry_id in pure.entry_ids
    )
    assert set(roster_archetypes.values()) == {per_archetype}


def test_training_roster_balances_archetypes_regardless_of_event_weight() -> None:
    entries = [
        TournamentList(
            deck_id="1",
            event_id="93781",
            event_label="Worlds",
            weight=1,
            source_label="Dimir Control",
            main={"Island": 30, "Swamp": 30},
            sideboard={},
        ),
        TournamentList(
            deck_id="2",
            event_id="93781",
            event_label="Worlds",
            weight=4,
            source_label="Selesnya Aggro",
            main={"Forest": 60},
            sideboard={},
        ),
        TournamentList(
            deck_id="3",
            event_id="93781",
            event_label="Worlds",
            weight=2,
            source_label="Selesnya Aggro",
            main={"Forest": 50, "Plains": 10},
            sideboard={},
        ),
    ]
    corpus = StandardCorpus.from_lists(entries, "0" * 64)
    roster, schedule = build_standard_training_roster(admit_standard_corpus(corpus))
    assert schedule is None
    assert roster.entry_ids == (
        "standard:1:0",
        "standard:1:1",
        "standard:2:0",
        "standard:3:0",
    )
    assert roster.group_sizes == (4,)


def test_native_mixed_draws_keep_both_seats_in_one_group(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    entry = TournamentList(
        deck_id="1",
        event_id="93781",
        event_label="Worlds",
        weight=4,
        source_label="Selesnya Aggro",
        main={"Forest": 60},
        sideboard={},
    )
    corpus = StandardCorpus.from_lists([entry], "0" * 64)
    pool = Pool(id="draft", cards={}, human_build={"Island": 40}, split="train")

    def pools(population: str, split: str) -> tuple[Pool, ...]:
        assert split == "train"
        return (pool,)

    monkeypatch.setattr(limited_pools, "playable_population_pools", pools)
    source, schedule = build_standard_training_roster(
        admit_standard_corpus(corpus), mixed=True
    )
    assert schedule is not None
    assert schedule.groups == ("standard", "FDN", "TLA", "FIN", "VOW")
    assert schedule.stages[0].weights == (0.8, 0.05, 0.05, 0.05, 0.05)
    assert schedule.same_group_prob == 1.0
    assert source.decklists == "closed" and source.sampling == "uniform-independent-v1"
    assert source.group_sizes == (1, 1, 1, 1, 1)
    slots = 32
    env = managym.VectorEnv(slots, seed=42)
    env.set_step_outcomes(
        dict(
            rewards=np.zeros(slots),
            terminated=np.zeros(slots, dtype=np.uint8),
            truncated=np.zeros(slots, dtype=np.uint8),
        )
    )
    players = source.players()
    env.set_training_decks(
        players,
        False,
        group_sizes=source.group_sizes,
        group_weights=schedule.stages[0].weights,
        same_group_prob=schedule.same_group_prob,
    )
    env.reset_all_into_buffers(
        managym.GameSetup(players[:2], decklists=source.decklists)
    )
    groups = set()
    for left, right in env.current_player_configs():
        group = left.name.split(":")[0]
        assert group == right.name.split(":")[0]
        groups.add(group)
    assert "standard" in groups and len(groups) > 1
