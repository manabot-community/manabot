"""Exercise count announcements through the text and replay interfaces."""

import pytest

from manabot.semantic.text_observation import capture_text_decision, submit_response
from manabot.verify.modal_spells import choose, pay
from manabot.verify.text_observation import reset_to_first_main
import managym
from managym._managym import _policy_input
from managym.experience_projection import decision_surface_view


@pytest.mark.parametrize(
    ("card", "lands", "label", "paid"),
    [
        ("Everflowing Chalice", ("Plains",) * 4, "Kick 2 times", "kicked 2"),
        ("Securitron Squadron", ("Plains",) * 8, "Squad 2", "squad 2"),
        ("Sicarian Infiltrator", ("Island",) * 7, "Squad 2", "squad 2"),
        ("Shattering Spree", ("Mountain",) * 3, None, None),
    ],
)
def test_count_command_replays_from_text(
    card: str, lands: tuple[str, ...], label: str | None, paid: str | None
) -> None:
    env = managym.Env(seed=23, skip_trivial=False)
    deck = {card: 20, lands[0]: 20, "Sol Ring": 20}
    setup = managym.GameSetup([managym.PlayerConfig(name, deck) for name in ("a", "b")])
    actor = reset_to_first_main(env, setup)
    edit = managym.GameStateEdit
    env.edit_game_state(
        [
            edit.clear_hand(actor),
            edit.move_card(actor, card),
            *(edit.move_to_battlefield(actor, land) for land in lands),
            edit.move_to_battlefield(1 - actor, "Sol Ring"),
        ]
    )
    choose(env, card)
    cold = managym.GameSnapshot.from_replay_json(
        env.snapshot().to_replay_json()
    ).restore()
    for branch in (env, cold):
        decision = capture_text_decision(branch)
        assert len(decision.actions) == 3
        offers = branch.decision_observation().action_space.actions
        assert [offer.mode_index for offer in offers] == [0, 1, 2]
        assert all(offer.announces_x == (label is None) for offer in offers)
        if label is None:
            assert "replicate cost" in decision.text
        else:
            assert label in decision.actions[2].description
        for frames in (False, True):
            graph = _policy_input(branch, card_frames=frames)
            assert {e.offered for e in graph.edges if e.offered is not None} == {
                0,
                1,
                2,
            }
        submit_response(branch, decision, decision.actions[2].reference)
    assert env.state_digest() == cold.state_digest()
    if paid is None:
        return
    pay(env)
    for viewer in (0, 1):
        [item] = env.observation_for_player(viewer).stack_objects
        assert item.additional_cost_count == 2
        [entry] = decision_surface_view(env, viewer)["stack_objects"]
        assert entry["additional_cost_count"] == 2
        if card == "Everflowing Chalice":
            assert entry["kicked"] is True
        else:
            assert "kicked" not in entry
    choose(env, "Pass priority")
    assert paid in capture_text_decision(env).text
    if card == "Securitron Squadron":
        choose(env, "Pass priority")
        assert paid in capture_text_decision(env).text
        for viewer in (0, 1):
            [entry] = decision_surface_view(env, viewer)["stack_objects"]
            assert entry["additional_cost_count"] == 2
            assert "kicked" not in entry


@pytest.mark.parametrize(
    ("card", "lands", "kicker", "native_kicked"),
    [
        ("Gray Ogre", ("Mountain",) * 3, False, False),
        ("Grow from the Ashes", ("Forest",) * 5, True, True),
    ],
)
def test_ordinary_and_single_kicker_stack_entries_omit_repeatable_fields(
    card: str, lands: tuple[str, ...], kicker: bool, native_kicked: bool
) -> None:
    env = managym.Env(seed=23, skip_trivial=False)
    deck = {card: 20, lands[0]: 20, "Sol Ring": 20}
    setup = managym.GameSetup([managym.PlayerConfig(name, deck) for name in ("a", "b")])
    actor = reset_to_first_main(env, setup)
    edit = managym.GameStateEdit
    env.edit_game_state(
        [
            edit.clear_hand(actor),
            edit.move_card(actor, card),
            *(edit.move_to_battlefield(actor, land) for land in lands),
        ]
    )
    choose(env, card)
    if kicker:
        choose(env, "Pay")
    pay(env)
    for viewer in (0, 1):
        [item] = env.observation_for_player(viewer).stack_objects
        assert item.kicked is native_kicked
        assert item.additional_cost_count == 0
        [entry] = decision_surface_view(env, viewer)["stack_objects"]
        assert "kicked" not in entry
        assert "additional_cost_count" not in entry
