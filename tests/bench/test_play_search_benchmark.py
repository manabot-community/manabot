"""A hosted budget must time real Manabot choices, including search branches."""

from dataclasses import replace

import pytest

import managym
from managym.academy.deck_pools import NamedDeck
from managym.policy import PolicyRegistry
from managym.search import SearchConfig, SearchError
from scripts.bench_play_search import game, measure
from tests.academy.test_policy_search_play import SearchFactory


def test_play_measurement_counts_decisions_separately_from_rollouts() -> None:
    decks = (
        NamedDeck("Red", managym.Deck({"Mountain": 20, "Raging Goblin": 20})),
        NamedDeck("Blue", managym.Deck({"Island": 20, "Wind Drake": 20})),
    )
    base = game(decks, 0)
    registry = PolicyRegistry(providers={})
    key = registry.register(SearchFactory())
    searched = replace(base, decklists="open", mirror=SearchConfig(worlds=2))
    for config in (base, searched):
        runner = registry.load(
            key, config.to_rust(), seat=1, seed=609, search=config.mirror
        )
        try:
            rows = measure(config, runner)
        finally:
            runner.close()
        assert 0 < len(rows) <= 24
        assert any(branched for _, branched in rows) == (config is searched)

    # An incomplete game must not turn into an apparently fast sample.
    timeout = SearchConfig(worlds=1, decision_seconds=1e-12)
    runner = registry.load(key, searched.to_rust(), seat=1, seed=609, search=timeout)
    try:
        with pytest.raises(SearchError) as caught:
            measure(replace(searched, mirror=timeout), runner)
        assert caught.value.reason == "mirror_deadline_exceeded"
        assert "seed=609 decision=1" in caught.value.__notes__[0]
    finally:
        runner.close()
