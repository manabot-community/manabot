from manabot.semantic.text_observation import capture_text_decision, submit_response
from manabot.verify.text_observation import reset_to_first_main
import managym
from managym._managym import _policy_input
from managym.experience import LegacyHeroObservation
from managym.experience_projection import decision_surface_view

KILLER = "A Killer Among Us"


def game() -> managym.Env:
    env = managym.Env(seed=487, skip_trivial=False)
    setup = managym.GameSetup(
        [
            managym.PlayerConfig("chooser", {"Forest": 39, KILLER: 1}),
            managym.PlayerConfig("opponent", {"Island": 40}),
        ],
        mana_payment=("auto", "auto"),
    )
    assert reset_to_first_main(env, setup) == 0
    edit = managym.GameStateEdit
    env.edit_game_state(
        [
            edit.clear_hand(0),
            edit.clear_hand(1),
            *[edit.move_to_battlefield(0, "Forest") for _ in range(5)],
            edit.move_card(0, KILLER),
            edit.create_token("token.human", 0),
        ]
    )
    return env


def choose(env: managym.Env, description: str) -> None:
    decision = capture_text_decision(env, history_capacity=16)
    [action] = [a for a in decision.actions if description in a.description]
    submit_response(env, decision, action.reference)


def policy(env: managym.Env, viewer: int, frames: bool) -> dict[str, bytes]:
    graph = _policy_input(env, viewer=viewer, card_frames=frames)
    return graph.pack([graph]).tables()


def board(env: managym.Env, viewer: int) -> LegacyHeroObservation:
    return LegacyHeroObservation.model_validate(decision_surface_view(env, viewer))


def test_secret_choice_stays_private_until_paid() -> None:
    branches = {"Human": game(), "Goblin": game()}
    human, goblin = branches.values()
    for name, env in branches.items():
        choose(env, KILLER)
        for _ in range(4):
            choose(env, "Pass priority")
        choose(env, name)
        [killer] = [p for p in board(env, 0).agent.battlefield if p.name == KILLER]
        assert killer.chosen == f"creature type {name}"
        assert f"chosen {killer.chosen}" in capture_text_decision(env).text
        [hidden] = [p for p in board(env, 1).opponent.battlefield if p.name == KILLER]
        assert hidden.chosen is None
    for frames in (False, True):
        assert policy(human, 0, frames) != policy(goblin, 0, frames)

    # Opponent priority in the main phase and again at beginning of combat.
    for _ in range(2):
        for env in branches.values():
            choose(env, "Pass priority")
            assert env.current_agent_index() == 1
        assert (
            human.observation_for_player(1).toJSON()
            == goblin.observation_for_player(1).toJSON()
        )
        assert board(human, 1) == board(goblin, 1)
        assert (
            capture_text_decision(human, history_capacity=16).text
            == capture_text_decision(goblin, history_capacity=16).text
        )
        for frames in (False, True):
            assert policy(human, 1, frames) == policy(goblin, 1, frames)
        for env in branches.values():
            choose(env, "Pass priority")

    for name, env in branches.items():
        choose(env, "Attack with")
        choose(env, "Activate ability")
        choose(env, "Human Token")

    for viewer in (0, 1):
        for frames in (False, True):
            assert policy(human, viewer, frames) != policy(goblin, viewer, frames)
        for name, env in branches.items():
            assert env.current_agent_index() == viewer
            [entry] = board(env, viewer).stack_objects or []
            assert entry.chosen_creature_type == name
            assert f"chosen {name}" in capture_text_decision(env).text
            choose(env, "Pass priority")
