"""Play both sides of a London mulligan through the first priority decision."""

from collections import Counter
from dataclasses import fields

import torch

from manabot.backends.torch.policy import Policy
from manabot.policy.input import PolicyInput
from manabot.semantic.learning import TOKEN_KINDS
import managym
from managym._managym import _policy_input as observe
from managym.experience_projection import definition_names
from tests.fixtures.input_nodes import (
    ask_terms,
    ask_text,
    columns,
    focused_target,
    known_library,
    literal_parts,
    object_in,
    offer_edges,
    word,
)


def opening_game() -> managym.Env:
    env = managym.Env(seed=103, skip_trivial=False)
    deck = {"Leyline Axe": 12, "Quicksilver, Brash Blur": 12}
    env.reset([managym.PlayerConfig(seat, deck) for seat in ("p0", "p1")])
    return env


@torch.no_grad()
def test_private_bottom_order_and_pregame_entries_reach_first_priority() -> None:
    root = opening_game()
    policy = Policy(32, 4).eval()
    names = definition_names(root)
    axe, quicksilver = "Leyline Axe", "Quicksilver, Brash Blur"

    def play(
        env: managym.Env,
        seat: int,
        prompt: str,
        role: str,
        card: str | None = None,
        *,
        remaining: int = 0,
    ) -> None:
        assert env.current_agent_index() == seat
        graph = observe(env)
        assert (
            ask_text(graph)[0]
            == {
                "OpeningHand": word("variant", "Rule::Mulligan"),
                "OpeningBottom": word("variant", "LibraryEnd::Bottom"),
                "OpeningEntry": word("variant", "ZoneType::Battlefield"),
            }[prompt]
        )
        assert (
            columns(graph, graph.turn)["turn"]
            == columns(graph, graph.turn)["phase"]
            == columns(graph, graph.turn)["step"]
            == 0
        )
        assert ask_terms(graph) == (
            [(TOKEN_KINDS["integer"], remaining)] if remaining else []
        )
        view = env.observation_for_player(seat)
        assert known_library(graph, 0) == view.agent.known_library
        assert known_library(graph, 1) == view.opponent.known_library == {}
        # Everything in the dealt deck is either on a visible row, known at
        # a rank, or represented once in the remaining pool.
        own_printings: Counter[str] = Counter()
        for row, node in enumerate(graph.nodes):
            if node.definition is not None and columns(graph, row).get("viewer_owns"):
                own_printings[names[node.definition]] += int(node.count)
        assert own_printings == {axe: 12, quicksilver: 12}
        prepared = policy.prepare(graph)
        logits, value = policy(prepared)
        assert logits.shape == (env.action_count(),)
        assert logits.isfinite().all() and value.isfinite()
        matching = []
        for index, offer in enumerate(offer_edges(graph)):
            name = None
            if offer.target != offer.source:
                target = focused_target(offer)
                assert columns(graph, target)["viewer_owns"]
                assert columns(graph, target)["zone"] == int(managym.ZoneEnum.HAND) + 1
                name = names[graph.nodes[target].definition]
            if (
                literal_parts(offer)[0].word
                == {
                    "Mulligan": word("variant", "Rule::Mulligan"),
                    "KeepHand": word("field", "kept"),
                    "BottomCard": word("variant", "LibraryEnd::Bottom"),
                    "BeginOnBattlefield": word("variant", "ZoneType::Battlefield"),
                    "Finish": word("variant", "Action::Decline"),
                }[role]
                and name == card
            ):
                matching.append(index)
        (selected,) = matching
        env.step(prepared.actions[selected])

    for seat in (0, 1):
        play(root, seat, "OpeningHand", "Mulligan")
    for seat in (0, 1):
        play(root, seat, "OpeningBottom", "BottomCard", axe, remaining=1)
    for seat in (0, 1):
        play(root, seat, "OpeningHand", "Mulligan")
    private_inputs = []
    opponent_inputs = []
    for bottom in ((axe, quicksilver), (quicksilver, axe)):
        env = root.clone_env()
        for rank, card in enumerate(bottom):
            play(env, 0, "OpeningBottom", "BottomCard", card, remaining=2 - rank)
        opponent_inputs.append(policy.prepare(observe(env)))
        for rank, card in enumerate((axe, quicksilver)):
            play(env, 1, "OpeningBottom", "BottomCard", card, remaining=2 - rank)
        graph = observe(env)
        for player in (0, 1):
            assert columns(graph, player)["mulligans"] == 2
            assert columns(graph, player)["kept_opening_hand"] == 0
        assert [
            names[card]
            for _, card in sorted(known_library(graph, 0).items(), reverse=True)
        ] == list(bottom)
        private_inputs.append(graph)
        play(env, 0, "OpeningHand", "KeepHand")
        assert columns(observe(env), 1)["kept_opening_hand"] == 1
        play(env, 1, "OpeningHand", "KeepHand")
        for seat, card in enumerate((axe, quicksilver)):
            play(env, seat, "OpeningEntry", "BeginOnBattlefield", card)
            play(env, seat, "OpeningEntry", "Finish")
        graph = observe(env)
        assert ask_text(graph)[0] == word("variant", "Rule::Priority")
        assert columns(graph, graph.turn)["turn"] == 1
        assert {
            names[row.definition] for row in graph.nodes if object_in(row, "permanent")
        } == {axe, quicksilver}
        assert len(known_library(graph, 0)) == 2 and not known_library(graph, 1)

    for field in fields(PolicyInput):
        torch.testing.assert_close(*(getattr(p, field.name) for p in opponent_inputs))
    left, right = policy.prepare_many(private_inputs)
    programs = policy.encode_programs(left.programs)
    assert not torch.equal(
        policy._encode_nodes(left, programs), policy._encode_nodes(right, programs)
    )
