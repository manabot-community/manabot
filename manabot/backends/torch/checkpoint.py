"""Save and restore portable policy weights with their exact decision settings."""

from collections.abc import Iterator, Sequence
from contextlib import contextmanager
from dataclasses import asdict
import importlib
from pathlib import Path
import tempfile
from types import ModuleType
from typing import Any

from etude.train.records import CheckpointRecord
import numpy as np
import torch

from manabot.backends.torch.policy import BoardEncoder, Policy
from manabot.infra.artifacts import fetch_etude_checkpoint
from manabot.model.world import (
    checkpoint_setups,
    checkpoint_source,
)
from manabot.policy.checkpoint import (
    PolicyCheckpoint,
    PolicyVocabulary,
    checkpoint_metadata,
    policy_architecture,
    read_policy_checkpoint,
    write_safetensors,
)
from manabot.policy.rows import PolicySpace
from manabot.policy.value_head import value_head_of
import managym

__all__ = ["load_policy", "save_policy"]


def load_etude_checkpoint(record_path: Path) -> tuple[Policy, PolicySpace]:
    """Admit the exact policy named by an Etude checkpoint record.

    Require digest and size before loading weights. Local SDK snapshots and S3/R2
    destinations share the same admission; neither names nor tags select a model.
    """
    record = CheckpointRecord.model_validate_json(record_path.read_bytes())
    with tempfile.TemporaryDirectory(prefix="manabot-policy-") as directory:
        return load_policy(
            fetch_etude_checkpoint(
                record.artifact, Path(directory) / "policy.safetensors"
            )
        )


def policy_arrays(agent: torch.nn.Module) -> dict[str, np.ndarray]:
    """Live master parameters in the portable layout."""
    parameters = {}
    for name, parameter in agent.named_parameters():
        if parameter.dtype != torch.float32:
            raise TypeError(
                f"parameter {name}: expected float32, got {parameter.dtype}"
            )
        parameters[name] = parameter.detach().cpu().numpy()
    return parameters


def policy_buffers(agent: torch.nn.Module) -> dict[str, np.ndarray]:
    """Only persistent buffers participate in the saved input contract."""
    names = dict(agent.named_parameters())
    return {
        name: tensor.cpu().numpy()
        for name, tensor in agent.state_dict().items()
        if name not in names
    }


def save_policy(
    agent: Policy,
    obs_space: PolicySpace,
    path: str | Path,
    *,
    player_configs: Sequence[managym.PlayerConfig] | None,
    extra: dict[str, Any] | None = None,
) -> None:
    """Write policy parameters with the learning keys they were indexed by."""
    if obs_space != agent.observation_space:
        raise ValueError("Checkpoint space differs from the policy's")
    target = Path(path)
    target.parent.mkdir(parents=True, exist_ok=True)
    record = policy_record(agent, player_configs=player_configs, extra=extra)
    write_safetensors(target, policy_arrays(agent), checkpoint_metadata(record))


def policy_record(
    agent: BoardEncoder,
    *,
    player_configs: Sequence[managym.PlayerConfig] | None = None,
    extra: dict[str, Any] | None = None,
) -> dict[str, Any]:
    """Bind the encoder's parameters to its input layout and ordered vocabulary."""
    model = asdict(agent.config)
    return {
        "policy_input": "scene",
        "source": checkpoint_source(),
        "architecture": policy_architecture(agent.config, value_head_of(agent)),
        "world_binding": (
            {"world_digest": managym.world_identity()["card_digest"]}
            if player_configs is None
            else {"setups": checkpoint_setups(player_configs)}
        ),
        "hypers": {
            "agent_hypers": model,
            "observation_hypers": agent.observation_space.settings.model_dump(),
            "train_hypers": {},
            "training_setup": {
                "mana_payment": [agent.observation_space.settings.mana_payment] * 2,
                "mana_floats": [agent.observation_space.settings.mana_floats] * 2,
                "skip_trivial": True,
            },
        },
        "global_step": 0,
        "writer_catalog": PolicyVocabulary.from_vocabulary(
            agent.vocabulary
        ).model_dump(),
        "bc": extra or {},
    }


def restore_encoder(agent: BoardEncoder, checkpoint: PolicyCheckpoint) -> None:
    """Bind saved words to the installed vocabulary before restoring weights."""
    parameters = checkpoint.bound_parameters(agent.vocabulary)
    agent.load_state_dict(
        {name: torch.from_numpy(value.copy()) for name, value in parameters.items()}
    )


def restore_policy(checkpoint: PolicyCheckpoint) -> Policy:
    agent = Policy.from_config(checkpoint.model, space=checkpoint.space)
    if checkpoint.value_head.kind != "scalar":
        agent._configure_value_head(checkpoint.value_head)
    restore_encoder(agent, checkpoint)
    agent.world_binding = checkpoint.world_binding
    agent.eval()
    return agent


def load_policy(
    path: str | Path | PolicyCheckpoint,
) -> tuple[Policy, PolicySpace]:
    """Load an explicit portable policy and its saved decision settings."""
    checkpoint = (
        path if isinstance(path, PolicyCheckpoint) else read_policy_checkpoint(path)
    )
    return restore_policy(checkpoint), checkpoint.space


def seed(seed: int, *, deterministic: bool | None = None) -> None:
    torch.manual_seed(seed)
    if deterministic is not None:
        torch.backends.cudnn.deterministic = deterministic


@contextmanager
def seeded_inference(seed: int, *, cpu_only: bool = False) -> Iterator[None]:
    with (
        torch.random.fork_rng(devices=[] if cpu_only else None),
        torch.inference_mode(),
    ):
        if cpu_only:
            torch.random.default_generator.manual_seed(seed)
        else:
            torch.manual_seed(seed)
        yield


class TorchBackend:
    @staticmethod
    def configure_cpu_inference() -> None:
        torch.set_num_threads(1)

    @property
    def runtime(self) -> ModuleType:
        return importlib.import_module("manabot.backends.torch.runtime")

    save_policy = staticmethod(save_policy)

    @property
    def belief(self) -> ModuleType:
        return importlib.import_module("manabot.backends.torch.belief")

    @property
    def collection(self) -> ModuleType:
        return importlib.import_module("manabot.backends.torch.collection")

    seeded_inference = staticmethod(seeded_inference)

    load_policy = staticmethod(load_policy)

    seed = staticmethod(seed)


BACKEND = TorchBackend()
