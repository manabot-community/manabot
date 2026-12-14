"""Exact authored-roster admission for out-of-training mirror evaluation."""

from pathlib import Path

import pytest

from manabot.backends.torch.checkpoint import load_policy
from manabot.env.match import Match
from manabot.infra.config import MatchConfig
from manabot.model.world import validate_agent_setup
from manabot.sim.matchup import selected_decks, selected_match
from managym import Env
from tests.fixtures.search_checkpoint import write_search_checkpoint


def test_selected_leg_layout_preserves_cross_setups() -> None:
    match = Match(selected_match())
    for leg in range(8):
        decks = selected_decks(leg)
        actual = MatchConfig.authored(
            "ur-lessons-vs-gw-allies", *decks, hero=match.hero, villain=match.villain
        )
        if leg < 4:
            expected = match if leg < 2 else match.swapped()
            actual.hero, actual.villain = expected.hero, expected.villain
            assert actual.model_dump() == expected.config.model_dump()
        else:
            deck = "ur_lessons" if leg < 6 else "gw_allies"
            assert decks == (deck, deck)
            assert actual.world is None
    for leg in (-1, 8):
        with pytest.raises(ValueError, match="leg"):
            selected_decks(leg)


def test_authored_mirrors_keep_the_catalog_manifest_and_strict_roster(
    tmp_path: Path,
) -> None:
    base = Match(selected_match())
    path = tmp_path / "mirror.safetensors"
    write_search_checkpoint(path)
    agent, _ = load_policy(path)
    engine = Env(seed=131)
    engine.reset(base.to_rust())
    expected = engine.content_pack_manifest()
    for deck in ("ur_lessons", "gw_allies"):
        mirror = Match(MatchConfig.authored("ur-lessons-vs-gw-allies", deck, deck))
        with pytest.raises(ValueError, match="setup differs"):
            validate_agent_setup(agent, mirror.to_rust())
        validate_agent_setup(agent, mirror.to_rust(), allow_deck_repetition=True)
        engine.reset(mirror.to_rust())
        assert engine.content_pack_manifest() == expected
        engine.reset(mirror.swapped().to_rust())
        assert engine.content_pack_manifest() == expected

        changed = mirror.config.model_copy(deep=True)
        changed.hero_deck["Island"] = changed.hero_deck.get("Island", 0) + 1
        with pytest.raises(ValueError, match="outside checkpoint"):
            validate_agent_setup(
                agent, Match(changed).to_rust(), allow_deck_repetition=True
            )
        if deck == "ur_lessons":
            changed = mirror.config.model_copy(deep=True)
            changed.hero_sideboard = {}
            with pytest.raises(ValueError, match="outside checkpoint"):
                validate_agent_setup(
                    agent, Match(changed).to_rust(), allow_deck_repetition=True
                )
