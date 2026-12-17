"""Chromatic Sphere's payment window reaches Ironworks and the trigger order."""

from manabot.semantic.text_observation import capture_text_decision
import managym
from tests.fixtures.krark_clan_loop import SACRIFICES, choose, root


def test_sphere_payment_reaches_trigger_order_with_visible_sacrifices() -> None:
    env, obs = root()
    chosen = 0
    saw_sacrifice_prompt = False
    for _ in range(60):
        if obs.action_space.action_space_type == managym.ActionSpaceEnum.ORDER_TRIGGERS:
            break
        text = capture_text_decision(env)
        assert text.actions
        index = choose(obs, chosen)
        action = obs.action_space.actions[index]
        if action.action_type == managym.ActionEnum.SELECT_CARD:
            saw_sacrifice_prompt = True
            chosen += 1
        obs, _, done, _, _ = env.step(index)
        assert not done
    else:
        raise AssertionError("trigger order was not reached")
    assert saw_sacrifice_prompt and chosen >= 3
    assert len(obs.action_space.actions) == len(SACRIFICES)
    assert all(
        a.action_type == managym.ActionEnum.CHOOSE_TRIGGER
        for a in obs.action_space.actions
    )
    labels = capture_text_decision(env).actions
    assert len(labels) == len(SACRIFICES)
