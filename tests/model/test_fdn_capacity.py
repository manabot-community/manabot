"""Score the large FDN positions that exceeded the old stack and fact limits."""

import json
from pathlib import Path

import numpy as np
import pytest

from manabot.backends.torch.scene_policy import ScenePolicy
from manabot.env.match import Match
from manabot.infra.config import MatchConfig
from manabot.verify.text_observation import keep_opening_hands
import managym


def fact_position() -> managym.Env:
    path = Path(__file__).parents[1] / "fixtures/fdn-stack-and-facts-capacity.jsonl"
    attempts = (
        json.loads(line)["entry"]["attempt"] for line in path.read_text().splitlines()
    )
    attempt = next(row for row in attempts if row["seed"] == 113993)
    env = managym.Env(seed=attempt["seed"], skip_trivial=True, decision_memory=False)
    env.reset(Match(MatchConfig.model_validate(attempt["matchup"])).to_rust())
    for offset, action in enumerate(attempt["actions"]):
        # An additional land no longer folds under closed decklists, moving
        # these PayCost offers back one slot in the historical tape.
        if offset in (46, 74, 91, 117):
            action += 1
        _, _, terminated, truncated, _ = env.step(action)
        assert not (terminated or truncated)
    return env


def stack_position() -> managym.Env:
    """Put 34 Authority triggers on the stack with an instant still in hand."""
    env = managym.Env(seed=7, skip_trivial=False, decision_memory=False)
    decks = [
        managym.PlayerConfig(
            "goblins",
            {
                "Mountain": 5,
                "Krenko, Mob Boss": 1,
                "Goblin Boarders": 33,
                "Burst Lightning": 1,
            },
        ),
        managym.PlayerConfig("consuls", {"Plains": 39, "Authority of the Consuls": 1}),
    ]
    obs, _ = env.reset(decks)
    keep_opening_hands(env, obs)
    env.scenario_clear_hand(0)
    env.scenario_force_card_in_hand(0, "Burst Lightning")
    env.scenario_force_battlefield(0, "Mountain")
    env.scenario_force_battlefield(0, "Krenko, Mob Boss")
    for _ in range(33):
        env.scenario_force_battlefield(0, "Goblin Boarders")
    env.scenario_force_battlefield(1, "Authority of the Consuls")
    obs = env.scenario_refresh()

    activate = next(
        i
        for i, action in enumerate(obs.action_space.actions)
        if action.action_type == managym.ActionEnum.PRIORITY_ACTIVATE_ABILITY
        and not action.is_mana_ability
    )
    obs = env.step(activate)[0]
    for _ in range(2):
        passed = next(
            i
            for i, action in enumerate(obs.action_space.actions)
            if action.action_type == managym.ActionEnum.PRIORITY_PASS_PRIORITY
        )
        obs = env.step(passed)[0]
    for _ in range(34):
        if obs.action_space.action_space_type != managym.ActionSpaceEnum.ORDER_TRIGGERS:
            break
        obs = env.step(0)[0]

    assert len(obs.stack_objects) == 34
    assert obs.action_space.action_space_type == managym.ActionSpaceEnum.PRIORITY
    assert len(obs.action_space.actions) > 1
    return env


@pytest.mark.parametrize("position", [stack_position, fact_position])
def test_fdn_position_scores_every_live_offer(position) -> None:
    engine = position()
    agent = ScenePolicy(16, 2, depth=1).eval()
    rows = agent.observation_space.encode(engine)
    count = engine.action_count()
    assert rows.action_counts.tolist() == [count]
    logits, values = agent.evaluate(agent.prepare(rows, inference=True))
    assert np.isfinite(logits[0, :count]).all()
    assert np.isfinite(values).all()
