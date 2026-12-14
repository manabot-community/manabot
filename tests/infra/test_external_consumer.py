"""A CPU learner that owns its update and uses only the published library."""

import ast
from functools import partial
from importlib import import_module
import json
from pathlib import Path

import numpy as np
import torch

from manabot.backends.torch.checkpoint import load_policy, save_policy
from manabot.backends.torch.collection import CollectionSession
from manabot.backends.torch.policy import Policy
from manabot.backends.torch.rollout import AdmittedRollout
from manabot.env.decision_settings import DecisionSettings
from manabot.env.match import Match, Reward
from manabot.infra.config import MatchConfig, RewardConfig
from manabot.policy.config import PolicyConfig
from manabot.policy.rows import PolicySpace
from manabot.training.rollout.collection import close_collector, collect, open_collector
from manabot.training.state.game_errors import GameErrorPolicy, settle
import managym


def test_external_policy_gradient_update(tmp_path: Path) -> None:
    space = PolicySpace(DecisionSettings(max_actions=128))
    with torch.random.fork_rng(devices=[]):
        torch.manual_seed(17)
        policy = Policy.from_config(
            PolicyConfig(width=16, heads=2, depth=2), space=space
        )
    match = Match(MatchConfig())
    errors = GameErrorPolicy(recover_capacity=True)
    collector = open_collector(
        space,
        match,
        Reward(RewardConfig()),
        num_envs=2,
        seed=17,
        opponent_mode="self",
        learning_seats="one",
        batch_closure="exact-quota",
        numerics=CollectionSession(device="cpu", seed=17),
        game_errors=errors,
        record_attempt=partial(settle, policy=errors),
    )
    try:
        batch = collect(collector, policy, 8)
    finally:
        close_collector(collector)
    assert batch.actions.shape == (8, 2)

    device = torch.device("cpu")
    admitted = AdmittedRollout(policy, batch)
    with torch.no_grad():
        tail = torch.cat(
            [
                policy.forward_distribution(p)[1].reshape(-1)
                for p in admitted.next_observations(device, size=2)
            ]
        )
    # One-step TD targets in [time, stream] order. The terminal action has
    # no bootstrap value, including when its stream already holds a new game.
    next_values = np.concatenate([batch.values[1:], tail.numpy()[None, :]])
    targets = batch.rewards + 0.99 * (~batch.dones) * next_values
    advantages = (targets - batch.values).reshape(-1)
    order = np.arange(batch.actions.size, dtype=np.int64)
    admitted.admit_rows(order, chunk_rows=8)
    optimizer = torch.optim.SGD(policy.parameters(), lr=0.01)
    before = [p.detach().clone() for p in policy.parameters()]
    with admitted.minibatches(order, size=8, device=device) as batches:
        for chunk, prepared, _rows in batches:
            logits, values = policy.forward_distribution(prepared)
            legal = admitted.legal(prepared).bool()
            actions = torch.as_tensor(
                batch.actions.reshape(-1)[chunk], dtype=torch.long
            )
            assert legal[torch.arange(len(chunk)), actions].all()
            distribution = torch.distributions.Categorical(
                logits=logits.masked_fill(~legal, -torch.inf)
            )
            actor = -distribution.log_prob(actions) * torch.as_tensor(advantages[chunk])
            critic = (
                values.squeeze(-1) - torch.as_tensor(targets.reshape(-1)[chunk])
            ).square()
            loss = (actor + critic).sum() / len(order)
            assert loss.isfinite()
            loss.backward()
    optimizer.step()
    assert any(
        not torch.equal(old, new)
        for old, new in zip(before, policy.parameters(), strict=True)
    )

    path = tmp_path / "policy.safetensors"
    save_policy(policy, space, path, player_configs=match.to_rust())
    loaded, loaded_space = load_policy(path)
    assert loaded_space == space
    env = managym.Env(seed=17)
    env.reset(match.to_rust())
    logits, value = policy.evaluate(policy.prepare(space.encode(env), inference=True))
    restored_logits, restored_value = loaded.evaluate(
        loaded.prepare(loaded_space.encode(env), inference=True)
    )
    np.testing.assert_allclose(restored_logits, logits, atol=1e-6)
    np.testing.assert_allclose(restored_value, value, atol=1e-6)
    probabilities = torch.softmax(
        torch.from_numpy(restored_logits[0, : env.action_count()]), dim=-1
    )
    assert len(probabilities) == env.action_count()
    np.testing.assert_allclose(probabilities.sum(), 1.0, atol=1e-6)

    # Read the portable safetensors header without a training-library loader.
    with path.open("rb") as checkpoint:
        length = int.from_bytes(checkpoint.read(8), "little")
        header = json.loads(checkpoint.read(length))
    catalog = json.loads(header["__metadata__"]["writer_catalog"])
    assert catalog["columns"]
    assert len(catalog["words"]) == header["words.weight"]["shape"][0]


def test_consumer_uses_published_imports() -> None:
    path = Path(__file__)
    modules = json.loads((path.parents[1] / "public_api.json").read_bytes())["modules"]
    nodes = list(ast.walk(ast.parse(path.read_text())))
    engine_names: set[str] = set()
    for node in nodes:
        if isinstance(node, ast.Import):
            for alias in node.names:
                if alias.name.split(".")[0] in {"managym", "manabot"}:
                    assert alias.name == "managym", (
                        "import manabot symbols from their published module"
                    )
                    engine_names.add(alias.asname or alias.name)
        elif isinstance(node, ast.ImportFrom) and (module := node.module):
            if module.split(".")[0] in {"manabot", "managym"}:
                for alias in node.names:
                    assert alias.name in modules[module], f"{module}.{alias.name}"
                    if module != "managym":
                        assert alias.name in import_module(module).__all__
    for node in nodes:
        if (
            isinstance(node, ast.Attribute)
            and isinstance(node.value, ast.Name)
            and node.value.id in engine_names
        ):
            assert node.attr in modules["managym"]
