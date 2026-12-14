"""Save and restore portable policy weights with their exact decision settings."""

from collections.abc import Iterator, Sequence
from contextlib import contextmanager
from dataclasses import asdict
import importlib
from pathlib import Path
import tempfile
from types import ModuleType
from typing import Any, Literal, overload

from etude.train.records import CheckpointRecord
import numpy as np
import torch
from typing_extensions import deprecated

from manabot.backends.torch.policy import (
    ActorCritic,
    warn_execution_shapes,
)
from manabot.backends.torch.scene_policy import BoardEncoder, ScenePolicy
from manabot.belief.encoding import (
    BeliefCheckpointBinding,
    BeliefEncodingSchema,
)
from manabot.env.observation import ObservationSpace
from manabot.infra.artifacts import (
    StoredArtifact,
    fetch_etude_checkpoint,
    materialize_artifact,
)
from manabot.infra.config import V11_REMOVAL
from manabot.model.world import (
    checkpoint_setups,
    checkpoint_source,
    validate_policy_input,
)
from manabot.policy.checkpoint import (
    PolicyCheckpoint,
    canonical_name,
    checkpoint_metadata,
    read_container,
    read_metadata as load_metadata,
    restore_value_semantic,
    save_policy_checkpoint,
    torch_name,
    write_safetensors,
)
from manabot.policy.rows import PolicySpace
from manabot.scene.checkpoint import (
    PolicyVocabulary,
    SceneCheckpoint,
    policy_architecture,
    read_policy_checkpoint,
)
import managym

__all__ = ["load_policy", "save_policy"]


def load_etude_checkpoint(record_path: Path) -> tuple[ScenePolicy, PolicySpace]:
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


@overload
def load_checkpoint(
    path: str | StoredArtifact,
    *,
    bucketed_shapes: bool | None = None,
    live_tokens: bool | None = None,
) -> tuple[ActorCritic, ObservationSpace]: ...


@overload
def load_checkpoint(
    path: str | StoredArtifact,
    *,
    include_belief_binding: Literal[True],
    bucketed_shapes: bool | None = None,
    live_tokens: bool | None = None,
) -> tuple[ActorCritic, ObservationSpace, BeliefCheckpointBinding | None]: ...


# compatibility: remove in 0.4.0 (retire-v11-flat)
@deprecated(V11_REMOVAL, stacklevel=1)
def load_checkpoint(
    path: str | StoredArtifact,
    *,
    include_belief_binding: bool = False,
    bucketed_shapes: bool | None = None,
    live_tokens: bool | None = None,
) -> (
    tuple[ActorCritic, ObservationSpace]
    | tuple[ActorCritic, ObservationSpace, BeliefCheckpointBinding | None]
):
    """Read a flat policy with the legacy world binding."""
    # compatibility: remove in 0.4.0 (model execution shapes)
    warn_execution_shapes(bucketed_shapes, live_tokens)
    if isinstance(path, StoredArtifact):
        path = str(materialize_artifact(path))
    checkpoint = read_container(path)
    agent = restore_policy(checkpoint)
    if include_belief_binding:
        return agent, checkpoint.space, agent.belief_binding
    return agent, checkpoint.space


def restore_policy(checkpoint: PolicyCheckpoint) -> ActorCritic:
    """Assemble an admitted checkpoint with its saved decision and value semantics."""
    agent = assemble(checkpoint)
    record = checkpoint.record()
    restore_value_semantic(agent, record.get("bc", {}).get("value_semantic"))
    world_binding = record["world_binding"]
    validate_policy_input(agent, world_binding)
    agent.world_binding = world_binding
    agent.belief_binding = (
        BeliefCheckpointBinding.from_checkpoint(record)
        if agent.belief_count_buckets > 0
        else None
    )
    agent.eval()
    return agent


def assemble(
    checkpoint: PolicyCheckpoint,
) -> ActorCritic:
    """An `ActorCritic` holding a container's parameters and buffers; binds
    no world (`load_checkpoint` validates the binding)."""
    agent = ActorCritic(
        checkpoint.space,
        checkpoint.model,
        readings=checkpoint.readings,
        fact_kinds=checkpoint.fact_kinds,
    )
    cards = agent.semantic_cards
    if cards is not None and checkpoint.report is not None:
        weight = checkpoint.parameters["semantic_cards.token_embedding.weight"]
        cards.resize_token_table(
            weight.shape[0], checkpoint.buffers["semantic_cards.tokens"].shape
        )
    torch_names = {canonical_name(name): name for name in agent.state_dict()}
    arrays = {**checkpoint.parameters, **checkpoint.buffers}
    unknown = sorted(set(arrays) - set(torch_names))
    if unknown:
        raise ValueError(f"container tensors with no policy parameter: {unknown}")
    agent.load_state_dict(
        {
            torch_names[name]: torch.from_numpy(np.array(value))
            for name, value in arrays.items()
        }
    )
    return agent


def policy_arrays(agent: torch.nn.Module) -> dict[str, np.ndarray]:
    """Live master parameters in the portable layout."""
    parameters = {}
    for name, parameter in agent.named_parameters():
        if parameter.dtype != torch.float32:
            raise TypeError(
                f"parameter {name}: expected float32, got {parameter.dtype}"
            )
        parameters[canonical_name(name)] = parameter.detach().cpu().numpy()
    return parameters


def policy_buffers(agent: torch.nn.Module) -> dict[str, np.ndarray]:
    """Only persistent buffers participate in the saved input contract."""
    names = dict(agent.named_parameters())
    return {
        name: tensor.cpu().numpy()
        for name, tensor in agent.state_dict().items()
        if name not in names
    }


# compatibility: remove in 0.4.0 (retire-v11-flat)
@deprecated(V11_REMOVAL, stacklevel=1)
def save_checkpoint(
    agent: ActorCritic,
    obs_space: ObservationSpace,
    path: str | Path,
    *,
    player_configs: Sequence[managym.PlayerConfig] | None,
    extra: dict[str, Any] | None = None,
    belief_schema: BeliefEncodingSchema | None = None,
) -> None:
    """Save a portable policy with its explicit world, input and value semantics.

    Pass `player_configs` to record the exact setups in the binding. Passing
    `None` allows the policy to play any admitted deck.
    """
    save_policy_checkpoint(
        agent,
        obs_space,
        path,
        parameters=policy_arrays(agent),
        buffers=policy_buffers(agent),
        readings=agent.readings,
        architecture=agent.architecture_receipt(),
        player_configs=player_configs,
        extra=extra,
        belief_schema=belief_schema,
    )


def save_policy(
    agent: ScenePolicy,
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
        "architecture": policy_architecture(agent.config),
        "world_binding": (
            {"world_digest": managym.world_identity()["card_digest"]}
            if player_configs is None
            else {"setups": checkpoint_setups(player_configs)[0]}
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


def restore_encoder(agent: BoardEncoder, checkpoint: SceneCheckpoint) -> None:
    """Bind saved words to the installed vocabulary before restoring weights."""
    parameters = checkpoint.bound_parameters(agent.vocabulary)
    agent.load_state_dict(
        {
            torch_name(name): torch.from_numpy(value.copy())
            for name, value in parameters.items()
        }
    )


def restore_scene_policy(checkpoint: SceneCheckpoint) -> ScenePolicy:
    agent = ScenePolicy.from_config(checkpoint.model, space=checkpoint.space)
    restore_encoder(agent, checkpoint)
    agent.world_binding = checkpoint.world_binding
    agent.eval()
    return agent


def load_policy(
    path: str | Path | SceneCheckpoint,
) -> tuple[ScenePolicy, PolicySpace]:
    """Load an explicit portable policy and its saved decision settings."""
    checkpoint = (
        path if isinstance(path, SceneCheckpoint) else read_policy_checkpoint(path)
    )
    return restore_scene_policy(checkpoint), checkpoint.space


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

    metadata = staticmethod(load_metadata)

    seed = staticmethod(seed)


BACKEND = TorchBackend()
