"""Frozen value inference, leaf perspective and value-guided player legality."""

from pathlib import Path

import numpy as np
import pytest

from manabot.backends.torch.checkpoint import BACKEND as TORCH_BACKEND, save_policy
from manabot.backends.torch.scene_policy import ScenePolicy
from manabot.env.env import Env
from manabot.env.match import Match, Reward
from manabot.infra.config import MatchConfig, RewardConfig
from manabot.policy.game_input import game_input
from manabot.policy.rows import PolicyRows, PolicySpace
from manabot.sim.search.flat_mc import make_player, spec_name
from manabot.sim.search.value import (
    ValueScorer,
    ValueSearchPlayer,
    VGreedyPlayer,
)
from manabot.verify.games import INTERACTIVE_DECK
import managym


def make_env(seed: int = 3) -> tuple[Env, managym.Observation]:
    match = Match(
        MatchConfig(
            hero="a",
            villain="b",
            hero_deck=dict(INTERACTIVE_DECK),
            villain_deck=dict(INTERACTIVE_DECK),
        )
    )
    env = Env(
        match,
        game_input(PolicySpace(), seat_mana=True),
        Reward(RewardConfig()),
        seed=seed,
    )
    obs, _ = env.reset(seed=seed)
    return env, obs


class TestValueScorer:
    def test_scores_are_probs(self):
        env, _ = make_env()
        scorer = ValueScorer(ScenePolicy(width=16, depth=1))
        batch = scorer.agent.observation_space.encode(env._engine)
        probs = scorer.score(batch)
        assert probs.shape == (1,)
        assert 0.0 <= probs[0] <= 1.0
        assert scorer.forward_calls == 1 and scorer.obs_scored == 1

    def test_signed_values_use_pool_scoring(self, monkeypatch):
        env, _ = make_env()
        scorer = ValueScorer(ScenePolicy(width=16, depth=1))
        batch = scorer.agent.observation_space.encode(env._engine)
        rows = PolicyRows.concatenate([batch] * 5)
        values = np.array([-1.2, -0.5, 0, 0.5, 1.2])
        monkeypatch.setattr(scorer.inference, "evaluate_rows", lambda _: (None, values))
        np.testing.assert_array_equal(scorer.score(rows), [0, 0.25, 0.5, 0.75, 1])


class TestPoolPerspective:
    def test_acting_players_and_roots_match_layout(self):
        env, _ = make_env(seed=5)
        num_actions = env._engine.action_count()
        pool = env._engine.rollout_pool(3, 2, 42, 2000)
        assert pool.hero_index in (0, 1)
        roots = pool.root_actions()
        assert len(roots) == pool.num_slots == 3 * 2 * num_actions
        # (world, action, rollout) lexicographic layout
        expect = [a for _ in range(3) for a in range(num_actions) for _ in range(2)]
        assert roots == expect
        active, batch = PolicySpace().read_pool(pool)
        acting = pool.acting_players()
        assert batch.seats == tuple(acting[slot] for slot in active)
        for slot, player in enumerate(acting):
            if slot in active:
                assert player in (0, 1)
            else:
                assert player == -1


class TestPlayers:
    @pytest.fixture
    def value_checkpoint(
        self, tmp_path: Path, interactive_player_configs: list[managym.PlayerConfig]
    ) -> str:
        obs_space = PolicySpace(card_frames=True)
        agent = ScenePolicy(width=16, depth=1, card_frames=True, space=obs_space)
        path = tmp_path / "value.safetensors"
        save_policy(
            agent,
            obs_space,
            path,
            player_configs=interactive_player_configs,
            extra={"value": {}},
        )
        return str(path)

    def test_policy_search_loads_the_checkpoint_space(self, value_checkpoint):
        env, obs = make_env(seed=7)
        player, space = make_player(
            {
                "kind": "policy_search",
                "checkpoint": value_checkpoint,
                "sims": 2,
                "policy_plies": 1,
            },
            seed=2,
            backend=TORCH_BACKEND,
        )
        assert space.card_frames
        env.step(player.act(env, obs))
        assert player.stats.net_forwards == 1

    def test_vgreedy_plays_valid_actions(self, value_checkpoint):
        env, obs = make_env(seed=7)
        player, space = make_player(
            {
                "kind": "value_greedy",
                "checkpoint": value_checkpoint,
            },
            seed=1,
            backend=TORCH_BACKEND,
        )
        assert space.card_frames
        assert isinstance(player, VGreedyPlayer)
        for _ in range(20):
            valid = range(len(obs.action_space.actions))
            action = player.act(env, obs)
            assert action in valid
            assert len(player.last_scores) == len(valid)
            obs, _, terminated, truncated, _ = env.step(action)
            if terminated or truncated:
                break
        assert player.stats.decisions > 0

    def test_value_search_scores_stay_in_range(self, value_checkpoint):
        env, obs = make_env(seed=9)
        player, space = make_player(
            {
                "kind": "value_search",
                "sims": 8,
                "depth": 2,
                "checkpoint": value_checkpoint,
            },
            seed=2,
            backend=TORCH_BACKEND,
        )
        assert space.card_frames
        assert isinstance(player, ValueSearchPlayer)
        for _ in range(10):
            valid = range(len(obs.action_space.actions))
            action = player.act(env, obs)
            assert action in valid
            scores = player.last_scores
            assert np.all(scores >= 0.0) and np.all(scores <= 1.0)
            obs, _, terminated, truncated, _ = env.step(action)
            if terminated or truncated:
                break
        assert player.stats.net_forwards > 0

    def test_spec_names(self):
        assert spec_name({"kind": "value_greedy"}) == "vgreedy"
        assert (
            spec_name({"kind": "value_search", "sims": 64, "depth": 0})
            == "vsearch-64-d0"
        )
