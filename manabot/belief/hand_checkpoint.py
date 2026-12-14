"""Portable safetensors for the policy encoder and conditional hand head."""

from collections.abc import Mapping
from dataclasses import dataclass
from hashlib import sha256
from pathlib import Path

import numpy as np

from manabot.env.decision_settings import DecisionSettings
from manabot.infra.files import atomic_output
from manabot.policy.checkpoint import (
    decode_policy_record,
    decode_safetensors,
    read_safetensor_metadata,
    safetensor_parts,
)
from manabot.policy.config import PolicyConfig
from manabot.scene.checkpoint import (
    SceneCheckpoint,
    require_policy_input,
    scene_from_arrays,
)

FORMAT = "opponent-hand-predictor/v1"


@dataclass(frozen=True)
class HandPredictorMetadata:
    model: PolicyConfig
    observation: DecisionSettings


@dataclass(frozen=True)
class HandCheckpoint:
    identity: str
    encoder: SceneCheckpoint
    head: dict[str, np.ndarray]


def _encoder(
    header: Mapping[str, str], parameters: dict[str, np.ndarray]
) -> SceneCheckpoint:
    metadata = dict(header)
    if metadata.pop("format", None) != FORMAT:
        raise ValueError(f"expected an {FORMAT} checkpoint")
    record = decode_policy_record(metadata)
    require_policy_input(record)
    return scene_from_arrays(parameters, record)


def read_hand_predictor_metadata(path: Path) -> HandPredictorMetadata:
    encoder = _encoder(read_safetensor_metadata(path), {})
    return HandPredictorMetadata(encoder.model, encoder.space.settings)


def write_hand_checkpoint(
    path: Path,
    metadata: Mapping[str, str],
    parameters: Mapping[str, np.ndarray],
    head: Mapping[str, np.ndarray],
) -> None:
    tensors = {**parameters, **{f"hand.{name}": value for name, value in head.items()}}
    with atomic_output(path) as output:
        output.writelines(safetensor_parts(tensors, {**metadata, "format": FORMAT}))


def read_hand_checkpoint(path: Path) -> HandCheckpoint:
    raw = path.read_bytes()
    arrays, header = decode_safetensors(raw)
    head = {
        key.removeprefix("hand."): arrays.pop(key)
        for key in list(arrays)
        if key.startswith("hand.")
    }
    encoder = _encoder(header, arrays)
    if any(value.dtype != np.float32 for value in head.values()):
        raise ValueError("hand predictor checkpoint parameters must be float32")
    return HandCheckpoint(sha256(raw).hexdigest(), encoder, head)
