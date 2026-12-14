"""Selection and hidden-information choices reach the policy input in both card layouts."""

import pytest

from manabot.semantic.learning import TOKEN_KINDS
from manabot.semantic.text_observation import capture_text_decision
from manabot.verify.modal_spells import choices, choose
from manabot.verify.text_observation import priority_root
import managym
from managym._managym import _policy_input
from managym.experience_projection import definition_names
from tests.fixtures.input_nodes import (
    ask_terms,
    ask_text,
    columns,
    offer_edges,
    printing,
    word,
)

CARD_FRAMES = pytest.mark.parametrize("card_frames", [False, True])


def _hand_names(env: managym.Env, viewer: int, card_frames: bool) -> list[str]:
    """Printings the viewer's input places in a hand; open decklists stay out of it."""
    graph = _policy_input(env, viewer=viewer, card_frames=card_frames)
    names = definition_names(env)
    hand = int(managym.ZoneEnum.HAND) + 1
    return [
        names[node.definition]
        for index, node in enumerate(graph.nodes)
        if node.definition is not None and columns(graph, index).get("zone") == hand
    ]


@CARD_FRAMES
def test_phyrexian_dreadnought_offers_a_power_budget_sacrifice(
    card_frames: bool,
) -> None:
    # CR 701.21a: the owed power (12) is the ask; each creature is one offer.
    env = priority_root(("Phyrexian Dreadnought",), ("Island",) + ("Hill Giant",) * 4)
    choose(env, "Phyrexian Dreadnought")
    while not any(label.startswith("Select") for label in choices(env)):
        choose(env, "Pass priority")
    graph = _policy_input(env, card_frames=card_frames)
    assert ask_text(graph)[0] == word("variant", "CostComponent::SacrificePower")
    assert (TOKEN_KINDS["integer"], 12) in ask_terms(graph)
    names = definition_names(env)
    offered = [printing(names, graph, e.target) for e in offer_edges(graph)[:-1]]
    assert sorted(offered) == ["Hill Giant", "Phyrexian Dreadnought"]


@CARD_FRAMES
def test_blackmail_keeps_unrevealed_hand_cards_out_of_the_caster_input(
    card_frames: bool,
) -> None:
    # CR 701.16a: the opponent reveals three cards; the caster sees only those.
    held = ("Bear Cub", "Craw Wurm", "Gray Ogre", "Hill Giant")
    # Naming the cards in the caster's hand registers them in both decks.
    env = priority_root(("Blackmail", *held), ("Swamp",))
    caster = env.decision_observation().agent.player_index
    opponent = 1 - caster
    env.scenario_clear_hand(caster)
    env.scenario_force_card_in_hand(caster, "Blackmail")
    env.scenario_clear_hand(opponent)
    for card in held:
        env.scenario_force_card_in_hand(opponent, card)
    env.scenario_refresh()
    choose(env, "Blackmail")
    choose(env, "Target Opponent")
    while "Pass priority" in choices(env):
        choose(env, "Pass priority")
    for card in held[:3]:
        choose(env, f"({card})")
    assert env.decision_observation().agent.player_index == caster
    seen = _hand_names(env, caster, card_frames)
    assert all(card in seen for card in held[:3])
    assert held[3] not in seen
    text = capture_text_decision(env, history_capacity=0).text
    # The open decklist names every printing; only revealed cards get a visible alias.
    visible = text.split("Visible cards outside")[1]
    assert all(f"({card}) [" in visible for card in held[:3])
    assert f"({held[3]}) [" not in visible
    # The opponent's own view still knows the card it kept back.
    assert held[3] in _hand_names(env, opponent, card_frames)


@CARD_FRAMES
@pytest.mark.parametrize("fetched", ["Kaheera, the Orphanguard", "Gray Ogre"])
def test_living_wish_fetches_from_the_sideboard_and_keeps_the_companion_declaration(
    card_frames: bool, fetched: str
) -> None:
    # CR 103.2b + CR 400.11: a revealed companion is outside the game and its
    # declaration is public. Living Wish reveals the card it fetches, so both
    # seats see it in hand; only fetching the companion ends its availability.
    kaheera = "Kaheera, the Orphanguard"
    env = managym.Env(seed=23, skip_trivial=False)
    env.reset(
        managym.GameSetup(
            [
                managym.PlayerConfig(
                    "a",
                    {"Forest": 36, "Living Wish": 4},
                    sideboard={kaheera: 1, "Gray Ogre": 1},
                ),
                managym.PlayerConfig("b", {"Island": 40}),
            ]
        )
    )
    choose(env, f"({kaheera})")
    while env.decision_observation().turn.phase != managym.PhaseEnum.PRECOMBAT_MAIN:
        labels = choices(env)
        keep = next((label for label in labels if "Keep hand" in label), None)
        choose(env, keep or "Pass priority")
    actor = env.decision_observation().agent.player_index
    opponent = 1 - actor
    declared = env.observation_for_player(opponent).opponent.companion
    assert declared is not None and declared[1]
    env.scenario_clear_hand(actor)
    env.scenario_force_card_in_hand(actor, "Living Wish")
    for _ in range(2):
        env.scenario_force_battlefield(actor, "Forest", ready=True)
    env.scenario_refresh()
    choose(env, "Living Wish")
    while not any(f"({fetched})" in label for label in choices(env)):
        choose(env, "Pass priority")
    choose(env, f"({fetched})")
    assert fetched in _hand_names(env, actor, card_frames)
    assert fetched in _hand_names(env, opponent, card_frames)
    after = env.observation_for_player(opponent).opponent.companion
    assert after is not None and after[0] == declared[0]
    assert after[1] is (fetched != kaheera)
