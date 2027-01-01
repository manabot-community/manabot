"""Read public board facts at priority, before they shape later offers."""

import pytest
import torch

from manabot.backends.torch.arrays import on_device
from manabot.backends.torch.checkpoint import BACKEND
from manabot.backends.torch.policy import Policy
from manabot.policy.prepare import Prepared
from manabot.policy.rows import PolicyRows
from manabot.verify.modal_spells import choices, choose
from manabot.verify.text_observation import priority_root, reset_to_first_main
import managym
from managym._managym import _policy_input as observe, _PolicyInput
from managym.decision import Command, DecisionFrame
from managym.experience_projection import decision_surface_view, definition_names
from tests.fixtures.input_nodes import (
    TOKEN_KINDS,
    about,
    answer,
    columns,
    focused_target,
    object_in,
    offer_edges,
    printing,
    relation,
    resolve,
    word,
)
from tests.fixtures.representation import sylvan_library_draw_root


def battlefield(env: managym.Env, native: _PolicyInput, name: str) -> list[int]:
    names = definition_names(env)
    return [
        i
        for i, node in enumerate(native.nodes)
        if object_in(node, "permanent") and printing(names, native, i) == name
    ]


def land_plays(native: _PolicyInput) -> tuple[int, int]:
    players = sorted(
        (columns(native, i) for i in range(2)), key=lambda row: row["active"]
    )
    return players[1]["lands_played_this_turn"], players[0]["lands_played_this_turn"]


def test_card_frame_follows_cda_from_scry_through_casting() -> None:
    suki = "Suki, Kyoshi Warrior"
    warship = "Fire Nation Warship"
    tome = "Mazemind Tome"
    deck = {suki: 27, warship: 1, tome: 1, "Gray Ogre": 2, "Plains": 4, "Forest": 4}
    env = managym.Env(seed=23, skip_trivial=False)
    actor = reset_to_first_main(
        env,
        managym.GameSetup(
            [managym.PlayerConfig(seat, deck) for seat in ("a", "b")],
            mana_floats=("all", "all"),
        ),
    )
    env.scenario_clear_hand(actor)
    for card in (suki, warship):
        env.scenario_force_card_in_hand(actor, card)
    mana = ("Plains",) * 3 + ("Forest",) * 2
    for card in (tome, "Gray Ogre", "Gray Ogre", *mana):
        env.scenario_force_battlefield(actor, card, ready=True)
    env.scenario_refresh()
    names = definition_names(env)

    def check_suki(native: _PolicyInput, index: int) -> None:
        assert printing(names, native, index) == suki
        frame = columns(native, index)
        assert (frame["power"], frame["toughness"], frame["mana_value"]) == (2, 4, 4)
        assert frame["is_creature"] == frame["is_legendary"] == 1

    hand_zone = int(managym.ZoneEnum.HAND) + 1
    priority = observe(env, card_frames=True)
    (vehicle,) = [
        i
        for i, node in enumerate(priority.nodes)
        if names.get(node.definition) == warship
        and columns(priority, i)["zone"] == hand_zone
    ]
    frame = columns(priority, vehicle)
    assert (frame["power"], frame["toughness"], frame["mana_value"]) == (4, 4, 3)
    assert frame["is_artifact"] == frame["reach"] == 1 and frame["is_creature"] == 0
    base = observe(env)
    assert len(base.nodes) == len(priority.nodes)
    old_row = columns(base, vehicle)
    assert len(old_row) == 20
    assert (old_row["power"], old_row["toughness"]) == (0, 0)
    ogres = battlefield(env, base, "Gray Ogre")
    assert {columns(base, ogre)["power"] for ogre in ogres} == {2}
    (pool,) = [
        i
        for i, node in enumerate(priority.nodes)
        if object_in(node, "pool")
        and names.get(node.definition) == suki
        and columns(priority, i)["viewer_owns"]
    ]
    check_suki(priority, pool)

    choose(env, tome)
    resolve(env)
    scry = observe(env, card_frames=True)
    (looked,) = [edge.target for edge in scry.edges if answer(edge, "looked")]
    check_suki(scry, looked)
    choose(env, "on top")
    remembered = observe(env, card_frames=True)
    (top,) = [
        i
        for i, node in enumerate(remembered.nodes)
        if object_in(node, "card") and columns(remembered, i)["rank"] == 1
    ]
    check_suki(remembered, top)

    for land in mana:
        choose(env, f"({land})")
    choose(env, suki)
    paying = observe(env, card_frames=True)
    check_suki(paying, about(paying))
    for _ in range(3):
        choose(env, "Spend {W}")
    stacked = observe(env, card_frames=True)
    check_suki(stacked, about(stacked))
    assert columns(stacked, about(stacked))["stack_depth"] == 1


def test_floating_hybrid_payment_replays_the_cast_command_from_a_cold_root() -> None:
    suki = "Suki, Kyoshi Warrior"
    deck = {suki: 27, "Plains": 8, "Forest": 8}
    env = managym.Env(seed=23, skip_trivial=False)
    actor = reset_to_first_main(
        env,
        managym.GameSetup(
            [managym.PlayerConfig(seat, deck) for seat in ("a", "b")],
            mana_floats=("all", "all"),
        ),
    )
    lands = ("Plains",) * 3 + ("Forest",) * 2
    env.edit_game_state(
        [managym.GameStateEdit.move_to_battlefield(actor, land) for land in lands]
    )
    for land in lands:
        env.step(
            next(
                i
                for i, label in enumerate(choices(env))
                if label.startswith("Tap for mana") and f"({land})" in label
            )
        )
    frame = DecisionFrame.from_json(env.semantic_decision_frame_json())
    offer = next(
        offer
        for offer in frame.offers
        if offer.get("public_commitment") == {"kind": "cast", "card": suki}
    )
    cast = Command("cast-suki", frame.revision, offer["id"]).to_json()
    cold = managym.GameSnapshot.from_replay_json(
        env.snapshot().to_replay_json()
    ).restore()
    assert env.execute_semantic_command_json(
        cast
    ) == cold.execute_semantic_command_json(cast)
    for _ in range(3):
        frame = DecisionFrame.from_json(env.semantic_decision_frame_json())
        offer = next(
            offer for offer in frame.offers if offer["label"].startswith("Spend {W}")
        )
        spend = Command(
            f"spend-{frame.revision}", frame.revision, offer["id"]
        ).to_json()
        assert env.execute_semantic_command_json(
            spend
        ) == cold.execute_semantic_command_json(spend)
    assert cold.state_digest() == env.state_digest()
    assert env.observation_for_player(actor).stack_objects[0].mana_spent == 4


def test_only_playing_a_land_uses_the_turn_allowance() -> None:
    env = priority_root(("Forest", "Shared Roots"), ("Forest",) * 2)
    before = observe(env)
    assert land_plays(before) == (0, 0)
    assert before.nodes[before.turn].programs == [[word("variant", "Rule::Priority")]]

    played = env.clone_env()
    choose(played, "(Forest)")
    assert land_plays(observe(played)) == (1, 0)
    # Compare off-turn priority as well: the allowance belongs to the active player.
    choose(played, "Pass priority")
    after_play = observe(played)
    assert not columns(after_play, 0)["active"]
    assert land_plays(after_play) == (1, 0)

    choose(env, "(Shared Roots)")
    resolve(env)
    choose(env, "(Forest)")
    via_effect = observe(env)
    assert land_plays(via_effect) == (0, 0)
    assert any(
        columns(via_effect, node)["tapped"]
        for node in battlefield(env, via_effect, "Forest")
    )
    assert any(
        label.startswith("Play ") and "Forest" in label for label in choices(env)
    )


def test_summoning_sickness_is_visible_before_combat_offers() -> None:
    env = priority_root(("Gray Ogre",), ("Forest",))
    actor = env.current_agent_index()
    assert actor is not None
    for ready in (False, True):
        branch = env.clone_env()
        branch.scenario_force_battlefield(actor, "Gray Ogre", ready=ready)
        branch.scenario_refresh()
        native = observe(branch)
        (ogre,) = battlefield(branch, native, "Gray Ogre")
        assert columns(native, ogre)["summoning_sick"] == int(not ready)
        assert not any(label.startswith("Attack ") for label in choices(branch))


def test_obeka_previews_each_upkeep_and_the_return_to_main() -> None:
    env = priority_root((), ("Obeka, Splitter of Seconds",))
    resolve(env)  # First main
    resolve(env)  # Beginning of combat
    choose(env, "Attack with ")
    for _ in range(4):  # Attackers, blockers, Obeka's trigger, then combat damage
        resolve(env)

    step = managym.StepEnum
    upkeep = word("field", "additional_upkeep_steps")
    for current, following, count in (
        (step.COMBAT_END, step.BEGINNING_UPKEEP, 2),
        (step.BEGINNING_UPKEEP, step.BEGINNING_UPKEEP, 1),
        (step.BEGINNING_UPKEEP, step.POSTCOMBAT_MAIN_STEP, 0),
    ):
        graph = observe(env)
        turn = columns(graph, graph.turn)
        assert turn["step"] == int(current) + 1
        assert turn["step_after_passes"] == int(following) + 1
        pending = [
            program
            for node in graph.nodes
            for program in node.programs
            if program[:1] == [upkeep]
        ]
        assert pending == ([[upkeep, (TOKEN_KINDS["integer"], count)]] if count else [])
        resolve(env)
    assert env.decision_observation().turn.step == step.POSTCOMBAT_MAIN_STEP


def test_power_up_programs_keep_the_entrance_and_activation_count() -> None:
    quicksilver = "Quicksilver, Brash Blur"
    env = priority_root(
        (quicksilver,), ("Wonder Man, Hollywood Hero",) + ("Mountain",) * 5
    )
    choose(env, f"({quicksilver})")
    resolve(env)
    choose(env, f"({quicksilver}); ability 1")
    resolve(env)

    for card_frames in (False, True):
        native = observe(env, card_frames=card_frames)
        (node,) = battlefield(env, native, quicksilver)
        programs = native.nodes[node].programs
        assert [word("field", "entered_this_turn")] in programs
        assert [
            word("field", "power_up_activations"),
            (TOKEN_KINDS["integer"], 1),
        ] in programs


def test_policy_runtime_effects_bind_to_the_player_and_harnessed_permanent() -> None:
    stone = "The Mind Stone"
    env = priority_root(
        ("Into the Night", "Scout's Warning"),
        ("Mountain",) * 4 + ("Plains",) * 7 + (stone,),
    )
    actor = env.current_agent_index()
    choose(env, "(Into the Night)")
    resolve(env)
    choose(env, "Decline / finish")
    choose(env, "(Scout's Warning)")
    resolve(env)
    choose(env, f"({stone}); ability 1")
    resolve(env)

    native = observe(env)
    assert [word("variant", "DayNight::Night")] in native.nodes[native.turn].programs

    def target(variant: str) -> int:
        (row,) = [
            edge.target
            for edge in native.edges
            if relation(edge, "Affects")
            and any(
                word("variant", variant) in program
                for program in native.nodes[edge.source].programs
            )
        ]
        return row

    (harnessed,) = battlefield(env, native, stone)
    assert [word("field", "harnessed")] in native.nodes[harnessed].programs
    assert columns(native, target("Modification::NextCreatureCastFlash"))["is_viewer"]
    view = decision_surface_view(env, actor)
    assert {effect["modification"] for effect in view["agent"]["effects"]} == {
        "NextCreatureCastFlash"
    }
    assert "effects" not in view["opponent"]


def test_exhaust_and_earthbending_follow_the_effective_board() -> None:
    land = "Island"
    work = "Bitter Work"
    env = priority_root((land,), (work,) + ("Forest",) * 8)
    choose(env, "(Island)")
    unspent_branch = env.clone_env()

    def effective_words(native: _PolicyInput, node: int) -> list[tuple[int, int]]:
        (text,) = [
            words
            for words in native.nodes[node].programs
            if words[0] == word("field", "effective_characteristics")
        ]
        return text

    before = observe(env)
    (untouched,) = battlefield(env, before, land)
    (unspent,) = battlefield(env, before, work)
    assert columns(before, unspent)["exhausted_abilities"] == 0
    creature = word("variant", "CardType::Creature")
    land_type = word("variant", "CardType::Land")
    haste = word("variant", "Keyword::haste")
    original = effective_words(before, untouched)
    assert land_type in original and creature not in original and haste not in original

    choose(env, f"({work})")
    choose(env, f"({land})")
    resolve(env)
    after = observe(env)
    (earthbent,) = battlefield(env, after, land)
    (spent,) = battlefield(env, after, work)
    assert columns(after, spent)["exhausted_abilities"] == 1
    assert columns(after, earthbent)["summoning_sick"] == 0
    assert {land_type, creature, haste}.issubset(effective_words(after, earthbent))
    assert not any(f"({work})" in label for label in choices(env))
    assert not any(label.startswith("Attack ") for label in choices(env))
    for branch, expected in ((unspent_branch, 0), (env, 1)):
        choose(branch, "Pass priority")
        assert not any(f"({work})" in label for label in choices(branch))
        other = observe(branch)
        (enchantment,) = battlefield(branch, other, work)
        assert columns(other, enchantment)["exhausted_abilities"] == expected


@torch.no_grad()
@BACKEND.runtime.scoped(1, "float32", "cpu")
def test_policy_scores_mayhem_for_the_discarded_copy() -> None:
    islanders = "Spider-Islanders"
    env = priority_root(
        (
            "Lightning Bolt",
            "Thrill of Possibility",
            islanders,
            "Night Nurse, Healer of Heroes",
        ),
        ("Mountain",) * 5 + (islanders,),
    )
    choose(env, "(Lightning Bolt)")
    choose(env, f"({islanders})")
    resolve(env)
    choose(env, "(Thrill of Possibility)")
    choose(env, islanders)
    resolve(env)

    names = definition_names(env)
    graveyard = int(managym.ZoneEnum.GRAVEYARD) + 1
    arrival = word("field", "put_into_graveyard_this_turn")
    death = word("field", "from_battlefield_this_turn")
    discard = word("field", "discarded_this_turn")
    (cast,) = [i for i, label in enumerate(choices(env)) if "with mayhem" in label]
    for card_frames, width in ((False, 20), (True, 47)):
        native = observe(env, card_frames=card_frames)
        cast_node = focused_target(offer_edges(native)[cast])
        (other,) = [
            i
            for i, node in enumerate(native.nodes)
            if i != cast_node
            and object_in(node, "card")
            and columns(native, i)["zone"] == graveyard
            and printing(names, native, i) == islanders
        ]
        for i, history in ((cast_node, {arrival, discard}), (other, {arrival, death})):
            fields = columns(native, i)
            assert len(fields) == width
            assert fields["zone"] == graveyard and native.nodes[i].count == 1
            assert printing(names, native, i) == islanders
            assert {
                fact
                for fact in (arrival, death, discard)
                if [fact] in native.nodes[i].programs
            } == history

        policy = Policy(16, 2, depth=1, card_frames=card_frames).eval()
        rows = PolicyRows.from_input(
            native, policy.observation_space.settings.max_actions
        )
        prepared = on_device(policy.prepare(rows), "cpu")
        assert isinstance(prepared, Prepared)
        graph, table = prepared.graph, prepared.programs
        first_words = table.words[
            table.pool_tokens[table.pool_offsets[graph.node_text]]
        ]
        for fact, expected in (
            (arrival, {cast_node, other}),
            (death, {other}),
            (discard, {cast_node}),
        ):
            row = policy.vocabulary.catalog.words[fact]
            bound = set(graph.text_node[first_words == row].tolist())
            assert bound & {cast_node, other} == expected
        logits, value = policy.forward_distribution(prepared)
        assert logits[prepared.legal].isfinite().all() and value.isfinite().all()

    choose(env, "with mayhem")
    stacked = observe(env)
    assert [
        word("field", "cast_from"),
        word("variant", "ZoneType::Graveyard"),
    ] in stacked.nodes[about(stacked)].programs
    resolve(env)
    assert len(battlefield(env, observe(env), islanders)) == 1


@torch.no_grad()
@BACKEND.runtime.scoped(1, "float32", "cpu")
def test_policy_binds_entry_controller_after_control_changes() -> None:
    env = priority_root(("Act of Treason",), ("Mountain",) * 3, opponent=("Gray Ogre",))
    assert not any(answer(edge, "entry_controller") for edge in observe(env).edges)
    choose(env, "(Act of Treason)")
    choose(env, "(Gray Ogre)")
    resolve(env)

    for card_frames, width in ((False, 20), (True, 47)):
        native = observe(env, card_frames=card_frames)
        (ogre,) = battlefield(env, native, "Gray Ogre")
        fields = columns(native, ogre)
        assert len(fields) == width
        assert fields["viewer_controls"] == 1
        (entry,) = [edge for edge in native.edges if answer(edge, "entry_controller")]
        assert entry.source == ogre
        assert not columns(native, entry.target)["is_viewer"]

        policy = Policy(16, 2, depth=1, card_frames=card_frames).eval()
        rows = PolicyRows.from_input(
            native, policy.observation_space.settings.max_actions
        )
        prepared = on_device(policy.prepare(rows), "cpu")
        assert isinstance(prepared, Prepared)
        entry_label = policy.vocabulary.catalog.words[word("field", "entry_controller")]
        table = prepared.programs
        labels = prepared.graph.edge_label
        label_tokens = table.pool_tokens[table.pool_offsets[labels]]
        (bound,) = (
            ((labels != 0) & (table.words[label_tokens] == entry_label))
            .nonzero()
            .flatten()
        )
        assert prepared.graph.edge_source[bound] == ogre
        assert prepared.graph.edge_target[bound] == entry.target
        logits, value = policy.forward_distribution(prepared)
        assert logits[prepared.legal].isfinite().all() and value.isfinite().all()


def test_epiphany_distinguishes_a_token_from_its_printing_on_the_board() -> None:
    env = priority_root(
        ("Sublime Epiphany",),
        ("Island",) * 6 + ("Gray Ogre",),
        opponent=("Hill Giant",),
    )
    choose(env, "(Sublime Epiphany)")
    choose(env, "mode 3.")
    choose(env, "mode 4.")
    choose(env, "Finish choosing modes")
    choose(env, "(Hill Giant)")
    choose(env, "(Gray Ogre)")
    resolve(env)
    native = observe(env)
    original, token = sorted(
        (columns(native, i) for i in battlefield(env, native, "Gray Ogre")),
        key=lambda row: row["is_token"],
    )
    assert original["is_token"] == 0 and token["is_token"] == 1
    assert original["summoning_sick"] == 0 and token["summoning_sick"] == 1
    assert token["is_copy"] == original["is_copy"] == 0


@torch.no_grad()
@BACKEND.runtime.scoped(1, "float32", "cpu")
def test_policy_reads_drawn_this_turn_in_both_card_layouts() -> None:
    env = sylvan_library_draw_root()
    hand = int(managym.ZoneEnum.HAND) + 1
    drawn = word("field", "drawn_this_turn")
    for card_frames in (False, True):
        native = observe(env, card_frames=card_frames)
        cards = {
            index: node
            for index, node in enumerate(native.nodes)
            if node.definition is not None
            and object_in(node, "card")
            and columns(native, index)["zone"] == hand
        }
        marked = {index for index, node in cards.items() if [drawn] in node.programs}
        assert sum(cards[index].count for index in marked) == 3
        assert (
            sum(node.count for index, node in cards.items() if index not in marked) == 1
        )

        policy = Policy(16, 2, depth=1, card_frames=card_frames).eval()
        rows = PolicyRows.from_input(
            native, policy.observation_space.settings.max_actions
        )
        prepared = on_device(policy.prepare(rows), "cpu")
        graph, table = prepared.graph, prepared.programs
        first_words = table.words[
            table.pool_tokens[table.pool_offsets[graph.node_text]]
        ]
        token = policy.vocabulary.catalog.words[drawn]
        assert set(graph.text_node[first_words == token].tolist()) == marked
        logits, value = policy.forward_distribution(prepared)
        assert logits[prepared.legal].isfinite().all() and value.isfinite().all()


@pytest.mark.parametrize("card_frames", [False, True])
def test_pentad_prism_charge_counters_reach_the_policy_input(
    card_frames: bool,
) -> None:
    prism = "Pentad Prism"
    env = priority_root((), (prism,))
    (permanent,) = [
        p.id
        for p in env.decision_observation().agent_permanents
        if p.characteristics.name == prism
    ]
    env.edit_game_state([managym.GameStateEdit.set_counters(permanent, "charge", 2)])
    native = observe(env, card_frames=card_frames)
    (node,) = battlefield(env, native, prism)
    charge = word("variant", "CounterKind::charge")
    assert any(
        charge in program and (TOKEN_KINDS["integer"], 2) in program
        for program in native.nodes[node].programs
    )
