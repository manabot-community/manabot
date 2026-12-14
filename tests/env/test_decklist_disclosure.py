"""Open and closed decklists through the match, encoders, text and Academy wire."""

from dataclasses import asdict
import random

import numpy as np
import pytest

from manabot.env.match import Match
from manabot.infra.config import MatchConfig
from manabot.policy.input import prepare_rows, program_vocabulary
from manabot.policy.prepare import Prepared
from manabot.policy.rows import PolicyRows
from manabot.semantic.text_observation import capture_text_decision
from manabot.sim.registration import (
    OBSERVATION_ONLY_KINDS,
    require_open_decklists,
)
from manabot.verify.text_observation import keep_opening_hands
import managym
from managym._managym import _policy_input
from managym.disclosure import DecklistDisclosure, DecklistSampling
from managym.experience_projection import definition_names, serialize_observation
from tests.fixtures.input_nodes import columns, hand_counts, object_in


def _match(decklists: DecklistDisclosure) -> MatchConfig:
    return MatchConfig.authored(
        "ur-lessons-vs-gw-allies", "ur_lessons", "gw_allies"
    ).model_copy(update={"decklists": decklists})


def _env(decklists: DecklistDisclosure) -> tuple[managym.Env, managym.Observation]:
    env = managym.Env(seed=3)
    obs, _ = env.reset(Match(_match(decklists)).to_rust())
    return env, obs


def _rows(env: managym.Env, viewer: int) -> PolicyRows:
    return PolicyRows.from_input(_policy_input(env, viewer=viewer), env.action_count())


def _prepared(rows: PolicyRows) -> Prepared[np.ndarray]:
    return prepare_rows(
        rows, program_vocabulary(), encoder="transformer", allow_empty_actions=True
    )


def _assert_same_view(a: managym.Env, b: managym.Env, viewer: int) -> None:
    assert (
        a.observation_for_player(viewer).toJSON()
        == b.observation_for_player(viewer).toJSON()
    )
    left, right = _rows(a, viewer), _rows(b, viewer)
    assert left.tables() == right.tables()
    np.testing.assert_equal(asdict(_prepared(left)), asdict(_prepared(right)))


@pytest.mark.parametrize("decklists", ["open", "closed"])
def test_opponent_lists_appear_exactly_when_open(decklists: DecklistDisclosure) -> None:
    env, obs = _env(decklists)
    agent, opponent = obs.agent, obs.opponent
    assert sum(agent.main_counts.values()) == 41
    assert sum(agent.unseen_counts.values()) == agent.zone_counts[0]
    assert sum(agent.sideboard_counts.values()) == 3
    assert agent.remaining_sideboard_counts == agent.sideboard_counts
    fields = (
        opponent.main_counts,
        opponent.unseen_counts,
        opponent.sideboard_counts,
        opponent.remaining_sideboard_counts,
    )
    if decklists == "open":
        assert sum(opponent.main_counts.values()) == 40
        assert sum(opponent.unseen_counts.values()) == (
            opponent.zone_counts[0]
            + opponent.zone_counts[1]
            - sum(opponent.known_hand.values())
        )
        assert sum(opponent.sideboard_counts.values()) == 2
    else:
        assert fields == (None, None, None, None)

    assert obs.decklists_closed == (decklists == "closed")
    for viewer in (0, 1):
        graph = _policy_input(env, viewer=viewer)
        view = env.observation_for_player(viewer)
        for own, player in ((True, view.agent), (False, view.opponent)):
            pool = {
                node.definition: node.count
                for i, node in enumerate(graph.nodes)
                if object_in(node, "pool")
                and bool(columns(graph, i)["viewer_owns"]) == own
            }
            assert pool == (player.unseen_counts or {})

    # LLM text and the Academy projection carry the same disclosure.
    text = capture_text_decision(env).text
    assert ("Decklist: closed." in text) == (decklists == "closed")
    assert f"Decklists: {decklists} (" in text
    assert text.count("Main deck:") == (2 if decklists == "open" else 1)
    projection = serialize_observation(obs)
    assert "main_counts" in projection["agent"]
    assert ("main_counts" in projection["opponent"]) == (decklists == "open")
    assert ("sideboard_counts" in projection["opponent"]) == (decklists == "open")


def test_closed_decklists_refuse_hidden_card_sampling() -> None:
    env, _ = _env("closed")
    with pytest.raises(Exception, match="decklist closed"):
        env.determinize(perspective=0, seed=1)
    with pytest.raises(Exception, match="decklist closed"):
        env.possible_world_space_json(0)
    open_env, _ = _env("open")
    open_env.determinize(perspective=0, seed=1)


def test_closed_match_rejects_search_players_when_built() -> None:
    observation_only = {f"{kind}-player": kind for kind in OBSERVATION_ONLY_KINDS}
    require_open_decklists("closed", observation_only)
    search = {"search-player": "determinized_puct"}
    require_open_decklists("open", search)
    with pytest.raises(ValueError, match="closed-decklist match"):
        require_open_decklists("closed", {**observation_only, **search})


def test_open_is_the_default_and_omitted_from_serialized_configuration() -> None:
    default = MatchConfig()
    assert default.decklists == "open"
    assert "decklists" not in default.model_dump()
    assert _match("closed").model_dump()["decklists"] == "closed"
    setup = Match(_match("closed")).swapped().to_rust()
    assert setup.decklists == "closed"
    with pytest.raises(TypeError, match="disclosure"):
        managym.PlayerConfig("x", {"Island": 1}, disclosure="closed")


def test_match_from_players_retains_setup_and_rejects_different_worlds() -> None:
    players = Match(_match("closed")).to_rust()
    actual = MatchConfig.from_players(*players, decklists=players.decklists)
    assert actual.decklists == "closed"
    assert actual.hero_deck == players[0].decklist
    assert actual.villain_sideboard == players[1].sideboard
    assert (actual.hero, actual.villain, actual.world) == (
        players[0].name,
        players[1].name,
        players[0].world,
    )
    players = managym.GameSetup(
        [players[0], managym.Deck({"Island": 40}).player()],
        decklists=players.decklists,
    )
    with pytest.raises(ValueError, match=r"same world: seat 0 .*seat 1"):
        MatchConfig.from_players(*players, decklists=players.decklists)


@pytest.mark.parametrize("viewer", [0, 1])
def test_unseen_opponent_list_does_not_change_observation_or_prepared(
    viewer: int,
) -> None:

    def game(land: str, disclosure: DecklistDisclosure) -> managym.Env:
        decks = [{"Forest": 40}, {land: 40}]
        if viewer == 1:
            decks.reverse()
        env = managym.Env(seed=3)
        raw, _ = env.reset(
            Match(
                MatchConfig(
                    hero_deck=decks[0], villain_deck=decks[1], decklists=disclosure
                )
            ).to_rust()
        )
        keep_opening_hands(env, raw)
        return env

    # Open control: the substitution is visible everywhere it could leak.
    opened = [game(land, "open") for land in ("Island", "Mountain")]
    a, b = (env.observation_for_player(viewer) for env in opened)
    assert a.toJSON() != b.toJSON()
    left_rows, right_rows = (_rows(env, viewer) for env in opened)
    assert left_rows.tables() != right_rows.tables()
    assert (
        _prepared(left_rows).programs.card_definitions
        != _prepared(right_rows).programs.card_definitions
    )

    left, right = game("Island", "closed"), game("Mountain", "closed")
    _assert_same_view(left, right, viewer)
    decisions = 0
    # All-land decks have identical action ordering until the opponent plays a
    # land. Equal sizes preserve shuffle RNG and the viewer's private cards.
    for _ in range(100):
        if left.observation_for_player(viewer).opponent_permanents:
            break
        if left.current_agent_index() == viewer:
            _assert_same_view(left, right, viewer)
            decisions += 1
        index = 0
        if left.current_agent_index() != viewer and decisions == 0:
            # Let the on-the-draw viewer act before the opponent exposes a land.
            live = left.observation_for_player(left.current_agent_index())
            index = next(
                i
                for i, action in enumerate(live.action_space.actions)
                if int(action.action_type)
                == int(managym.ActionEnum.PRIORITY_PASS_PRIORITY)
            )
        left.step(index)
        right.step(index)
    else:
        pytest.fail("opponent never exposed a land")
    assert decisions > 0


def test_public_reveal_then_departure_updates_closed_known_hand() -> None:
    env = managym.Env(seed=0)
    obs, _ = env.reset(Match(_match("closed")).to_rust())
    rng = random.Random(0)
    owner: int | None = None
    revealed: int | None = None
    names = definition_names(env)
    for _ in range(3000):
        if owner is not None:
            view = env.observation_for_player(1 - owner)
            graph = _policy_input(env, viewer=1 - owner)
            assert not any(
                object_in(node, "pool") and not columns(graph, i)["viewer_owns"]
                for i, node in enumerate(graph.nodes)
            )
            assert revealed is not None
            known = hand_counts(env, graph)
            assert known.get(names[revealed], 0) == view.opponent.known_hand.get(
                revealed, 0
            )
            if revealed not in view.opponent.known_hand:
                return
        actions = obs.action_space.actions
        retrievals = [
            i
            for i, a in enumerate(actions)
            if int(a.action_type) == int(managym.ActionEnum.LEARN_TAKE_LESSON)
        ]
        if retrievals and owner is None:
            owner = env.current_agent_index()
            obs, *_ = env.step(retrievals[-1])
            known = env.observation_for_player(1 - owner).opponent.known_hand
            assert sum(known.values()) == 1
            revealed = next(iter(known))
        else:
            assert not obs.game_over, "game ended before revealed card left hand"
            obs, *_ = env.step(rng.randrange(len(actions)))
    pytest.fail("no public reveal followed by hand departure in bounded game")


@pytest.mark.parametrize("decklists", ["closed", "mixed"])
def test_game_setup_rewrap_preserves_disclosure(
    decklists: DecklistSampling,
) -> None:
    original = managym.GameSetup(
        [managym.PlayerConfig(name, {"Island": 40}) for name in ("a", "b")],
        decklists=decklists,
    )
    wrapped = managym.GameSetup(original)
    assert wrapped.decklists == decklists
    assert wrapped.players == original.players
    assert managym.GameSetup(original, decklists="open").decklists == "open"
    assert managym.GameSetup(list(original)).decklists == "open"
    modes: set[bool] = set()
    for seed in range(8):
        expected = managym.resolve_decklists(original, seed) == "open"
        observation, _ = managym.Env(seed=seed).reset(wrapped)
        assert observation.decklists_closed is (not expected)
        ((observation, _),) = managym.VectorEnv(num_envs=1, seed=seed).reset_all(
            wrapped
        )
        assert observation.decklists_closed is (not expected)
        modes.add(expected)
    assert modes == ({False} if decklists == "closed" else {False, True})


@pytest.mark.parametrize("viewer", [0, 1])
def test_closed_draw_in_mixed_run_matches_closed_game(viewer: int) -> None:
    match = Match(_match("closed"))
    modes: set[bool] = set()
    for seed in range(8):
        mixed, closed = managym.Env(seed=seed), managym.Env(seed=seed)
        mixed.reset(managym.GameSetup(match.to_rust(), decklists="mixed"))
        closed.reset(match.to_rust())
        view = mixed.observation_for_player(viewer)
        modes.add(view.decklists_closed)
        if view.decklists_closed:
            _assert_same_view(mixed, closed, viewer)
    assert modes == {False, True}


@pytest.mark.parametrize("decklists", ["closed", "mixed"])
def test_game_setup_slices_preserve_disclosure(
    decklists: DecklistSampling,
) -> None:
    setup = managym.GameSetup(
        [managym.PlayerConfig(name, {"Island": 40}) for name in ("a", "b")],
        decklists=decklists,
    )
    assert len(setup) == 2
    assert tuple(setup) == setup.players
    assert setup[0].name == "a"
    assert not isinstance(setup, list)
    for sliced in (setup[:], setup[::-1]):
        assert isinstance(sliced, managym.GameSetup)
        assert sliced.decklists == decklists
        scalar = managym.Env(seed=3)
        obs, _ = scalar.reset(sliced)
        assert obs.decklists_closed is (managym.resolve_decklists(setup, 3) == "closed")
        vector = managym.VectorEnv(num_envs=1, seed=3)
        ((vector_obs, _),) = vector.reset_all(sliced)
        assert vector_obs.decklists_closed is obs.decklists_closed
        assert vector.current_player_configs()[0].decklists == (
            "closed" if obs.decklists_closed else "open"
        )
    with pytest.raises(TypeError):
        setup[0] = setup[1]  # type: ignore[index] — the public sequence is read-only.
    with pytest.raises(AttributeError):
        setup.decklists = "open"  # type: ignore[misc] — disclosure is read-only.


def test_bare_player_list_defaults_open_without_reading_unrelated_attributes() -> None:
    class PlayerList(list[managym.PlayerConfig]):
        decklists = "closed"

    players = PlayerList(
        [managym.PlayerConfig(name, {"Island": 40}) for name in ("a", "b")]
    )
    env = managym.Env(seed=3)
    obs, _ = env.reset(players)
    assert obs.decklists_closed is False
    ((vector_obs, _),) = managym.VectorEnv(1, seed=3).reset_all(players)
    assert vector_obs.decklists_closed is False
