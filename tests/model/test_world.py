"""Ordinary checkpoint admission binds corrected rules and complete setup."""

from contextlib import closing
from pathlib import Path

import pytest

from manabot.backends.torch.checkpoint import load_policy, save_policy
from manabot.backends.torch.policy import Policy
from manabot.env.match import Match
from manabot.infra.config import MatchConfig, RewardConfig
from manabot.infra.source import source_commit
from manabot.model.world import validate_agent_setup
from manabot.policy.checkpoint import read_metadata
from manabot.sim.policy_provider import provider
from managym.policy import PolicyRegistry, PolicySpec


def selected_match():
    return Match(
        MatchConfig.authored("ur-lessons-vs-gw-allies", "ur_lessons", "gw_allies")
    )


def checkpoint(tmp_path: Path, match: Match) -> Path:
    path = tmp_path / "policy.safetensors"
    agent = Policy(16, 2, depth=1)
    save_policy(agent, agent.observation_space, path, player_configs=match.to_rust())
    return path


def test_ordinary_loader_and_play_accept_full_setup_in_either_seat(
    tmp_path: Path,
) -> None:
    path = checkpoint(tmp_path, selected_match())
    agent, space = load_policy(path)
    assert agent.world_binding == read_metadata(path)["world_binding"]
    registry = PolicyRegistry(providers={"manabot": provider})
    key = registry.register(PolicySpec("manabot", str(path)))
    for match in (selected_match(), selected_match().swapped()):
        with closing(registry.load(key, match.to_rust(), seat=1, seed=0)) as policy:
            assert policy.descriptor.id == key
    assert space.settings.max_actions == 512


@pytest.mark.parametrize("consumer", ["policy", "puct", "rollout", "value", "play"])
def test_loaded_consumers_reject_another_actual_setup(
    tmp_path: Path, consumer: str
) -> None:
    from manabot.env.env import Env
    from manabot.env.match import Reward
    from manabot.sim.rollout import BatchedSampler, PolicyRolloutMCPlayer
    from manabot.sim.search.flat_mc import AgentMatchupPlayer
    from manabot.sim.search.puct import AgentLeafEvaluator, DeterminizedPuctPlayer
    from manabot.sim.search.value import ValueScorer, VGreedyPlayer

    path = checkpoint(tmp_path, selected_match())
    if consumer == "play":
        registry = PolicyRegistry(providers={"manabot": provider})
        key = registry.register(PolicySpec("manabot", str(path)))
        with pytest.raises(ValueError, match="setup differs"):
            registry.admit(key, Match().to_rust())
        return
    agent, space = load_policy(path)
    players = {
        "policy": lambda: AgentMatchupPlayer(agent),
        "puct": lambda: DeterminizedPuctPlayer(
            simulations=1, worlds=1, evaluator=AgentLeafEvaluator(agent, space)
        ),
        "rollout": lambda: PolicyRolloutMCPlayer(1, BatchedSampler(agent)),
        "value": lambda: VGreedyPlayer(ValueScorer(agent)),
    }
    env = Env(Match(), space.settings, Reward(RewardConfig()))
    obs, _ = env.reset(seed=0)
    with pytest.raises(ValueError, match="setup differs"):
        players[consumer]().act(env, obs)


@pytest.mark.parametrize("deck", ["ur_lessons", "gw_allies"])
def test_mirror_checkpoint_reload_preserves_explicit_native_pack(
    tmp_path: Path, deck: str
) -> None:
    match = Match(MatchConfig.authored("ur-lessons-vs-gw-allies", deck, deck))
    agent, _ = load_policy(checkpoint(tmp_path, match))
    validate_agent_setup(agent, match.to_rust())
    with pytest.raises(ValueError, match="setup differs"):
        validate_agent_setup(agent, selected_match().to_rust())


def test_a_saved_checkpoint_records_the_revision_that_wrote_it(
    tmp_path: Path,
) -> None:
    source = read_metadata(checkpoint(tmp_path, Match()))["source"]
    assert source["commit"] == source_commit()
    assert set(source) == {"commit", "dirty", "etude_experiment", "etude_run"}
