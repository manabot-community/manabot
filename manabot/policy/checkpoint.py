"""The policy checkpoint container every framework backend reads.

The container holds float32 parameters and JSON metadata. Policy loading
never deserializes Python objects. Read legacy PyTorch archives on v0.3.4.

Tensor names match the Torch state dict. Each backend maps them to its own
layout. Metadata admission and word binding use only host arrays.
"""

from collections.abc import Iterable, Mapping
from dataclasses import asdict, dataclass, fields
import json
from pathlib import Path
import struct
from typing import Any

import numpy as np
from pydantic import BaseModel, ConfigDict, TypeAdapter

from manabot.env.decision_settings import DecisionSettings
from manabot.infra.identity import canonical_sha256
from manabot.model.world import written_at
from manabot.policy.config import PolicyConfig
from manabot.policy.input import InputColumns, Vocabulary, Word, input_columns
from manabot.policy.rows import PolicySpace
from manabot.policy.value_head import (
    SCALAR_VALUE_HEAD,
    ValueHeadConfig,
    value_head_from_architecture,
)

type ParameterArrays = Mapping[str, np.ndarray]

# Checkpoint fields carried, JSON-encoded, in the container metadata.
_METADATA_KEYS = ("hypers", "world_binding", "architecture", "source")
_OPTIONAL_METADATA_KEYS = (
    "policy_input",
    "bc",
    "global_step",
    "writer_catalog",
    "input_columns",
    "input_readings",
    "belief_schema_identity",
    "belief_content_manifest_identity",
)
_BUFFER = "buffer/"
LEARNER_KIND = "learner"


class NotAContainer(ValueError):
    """The file is not a policy checkpoint container (for example a PyTorch
    `.pt` file, or a conversion that predates the container metadata)."""


class UnsupportedPolicy(ValueError):
    """The checkpoint enables something the framework backends do not implement."""


def checkpoint_metadata(record: Mapping[str, Any]) -> dict[str, str]:
    """Encode the policy receipt in the safetensors header."""
    metadata = {key: json.dumps(record.get(key), default=str) for key in _METADATA_KEYS}
    metadata.update(
        {
            key: json.dumps(record[key])
            for key in _OPTIONAL_METADATA_KEYS
            if key in record
        }
    )
    return metadata


def checkpoint_buffer_arrays(
    buffers: Mapping[str, np.ndarray],
) -> dict[str, np.ndarray]:
    return {_BUFFER + name: value for name, value in buffers.items()}


def take_checkpoint_buffers(arrays: dict[str, np.ndarray]) -> dict[str, np.ndarray]:
    """Remove the lookup buffers from a decoded container in place."""
    return {
        name.removeprefix(_BUFFER): arrays.pop(name)
        for name in list(arrays)
        if name.startswith(_BUFFER)
    }


def read_safetensor_metadata(path: Path) -> dict[str, str]:
    """Read the string metadata without allocating tensor payloads."""
    with path.open("rb") as file:
        (length,) = struct.unpack("<Q", file.read(8))
        if length > path.stat().st_size - 8:
            raise ValueError("truncated header")
        header = json.loads(file.read(length))
        metadata = header.get("__metadata__", {}) if isinstance(header, dict) else None
        if not isinstance(metadata, dict):
            raise ValueError("invalid safetensors metadata")
        return metadata


def read_metadata(path: str | Path) -> dict[str, Any]:
    """Decode a container's JSON metadata without reading its tensor payload.

    The four original binding records are required; optional records remain
    absent on earlier containers.
    """
    path = Path(path)
    try:
        metadata = read_safetensor_metadata(path)
    except (struct.error, ValueError) as error:
        with path.open("rb") as file:
            if file.read(4) == b"PK\x03\x04":
                raise UnsupportedPolicy(
                    "legacy PyTorch archives require v0.3.4, the last compatible reader"
                ) from error
        raise NotAContainer(f"{path} is not a policy checkpoint container") from error
    require_policy_kind(path, metadata)
    missing = [key for key in _METADATA_KEYS if key not in metadata]
    if missing:
        raise NotAContainer(f"{path} has no {', '.join(missing)} metadata")
    try:
        return {
            key: value if key == "converted_from" else json.loads(value)
            for key, value in metadata.items()
        }
    except (ValueError, TypeError) as error:
        raise NotAContainer(f"{path} is not a policy checkpoint container") from error


def require_policy_kind(path: Path, metadata: Mapping[str, str]) -> None:
    if metadata.get("kind") == LEARNER_KIND:
        raise ValueError(
            f"{path} is a learner file. Use SelfPlay.pretrained to fork training, "
            "or its raw or EMA policy for inference"
        )


def decode_policy_record(metadata: Mapping[str, str]) -> dict[str, Any]:
    """Decode the writer's JSON fields, excluding the converter's filename."""
    return {
        key: json.loads(value)
        for key, value in metadata.items()
        if key != "converted_from"
    }


PROGRAM_TRANSFORMER_ARCHITECTURE = "rope_qk_norm"
# These omissions are part of the serialized training input digest.
_HASH_DEFAULTS = {
    "program_depth": 2,
    "mlp_mult": None,
    "backbone": "layernorm_relu",
}


class PolicyVocabulary(BaseModel):
    """Learned row keys and the ordered columns of each visible node kind."""

    model_config = ConfigDict(extra="forbid", frozen=True)

    words: tuple[Word, ...]
    columns: InputColumns

    @classmethod
    def from_vocabulary(cls, vocabulary: Vocabulary) -> "PolicyVocabulary":
        return cls(
            words=vocabulary.catalog.ordered_words,
            columns=input_columns(vocabulary.card_frames),
        )


def policy_architecture(
    model: PolicyConfig, value_head: ValueHeadConfig = SCALAR_VALUE_HEAD
) -> dict[str, object]:
    """Record the policy computation as well as its configurable dimensions."""
    architecture: dict[str, object] = {
        **asdict(model),
        "edge_messages": "committed_and_offered",
        "node_attention": "log_count",
        "edge_labels": "separate",
        "card_content": "expanded_programs",
        "node_projection": "normalized_streams",
        "actor": "silu" if model.uses_swiglu else "relu",
        "critic": "count_weighted_silu" if model.uses_swiglu else "count_weighted_relu",
    }
    if model.encoder == "transformer":
        architecture["program_encoder"] = PROGRAM_TRANSFORMER_ARCHITECTURE
    if value_head.kind != "scalar":
        architecture["value_head"] = value_head.to_metadata()
    return architecture


def training_input(
    model: PolicyConfig,
    vocabulary: Vocabulary,
    value_head: ValueHeadConfig = SCALAR_VALUE_HEAD,
) -> str:
    """Bind the architecture, lookup indices and printed text used in training."""
    architecture = policy_architecture(model, value_head)
    # Preserve saved input hashes when the effective computation has not changed.
    for key, historical in _HASH_DEFAULTS.items():
        if architecture[key] == historical:
            del architecture[key]
    if model.mlp_mult == model.heads:
        del architecture["mlp_mult"]
    return canonical_sha256(
        {
            "architecture": architecture,
            "vocabulary": PolicyVocabulary.from_vocabulary(vocabulary).model_dump(),
            "printed": vocabulary.catalog.card_bank,
        }
    )


@dataclass(frozen=True)
class PolicyCheckpoint:
    model: PolicyConfig
    space: PolicySpace
    vocabulary: PolicyVocabulary
    parameters: ParameterArrays
    world_binding: dict[str, Any]
    value_head: ValueHeadConfig = SCALAR_VALUE_HEAD

    def bound_parameters(self, vocabulary: Vocabulary) -> dict[str, np.ndarray]:
        parameters = dict(self.parameters)
        self.bind_rows(vocabulary, parameters)
        return parameters

    def bind_rows(self, vocabulary: Vocabulary, *tables: dict[str, np.ndarray]) -> None:
        """Rebind the word table in each owned parameter or moment map in place."""
        saved = self.vocabulary.words
        current = vocabulary.catalog.ordered_words
        word_tables = [table for table in tables if "words.weight" in table]
        for table in word_tables:
            value = table["words.weight"]
            if value.ndim != 2 or value.shape[0] != len(saved):
                raise ValueError("Policy embedding rows differ from their key table")
        if saved == current:
            return
        rows = {word: row for row, word in enumerate(saved)}
        sources = np.array([rows.get(word, -1) for word in current], dtype=np.intp)
        matched = sources >= 0
        for table in word_tables:
            value = table["words.weight"]
            bound = np.zeros((len(current), value.shape[1]), dtype=value.dtype)
            bound[matched] = value[sources[matched]]
            table["words.weight"] = bound

    def require_model(
        self, model: PolicyConfig, value_head: ValueHeadConfig = SCALAR_VALUE_HEAD
    ) -> None:
        if self.model != model or self.value_head != value_head:
            saved, requested = asdict(self.model), asdict(model)
            changed = sorted(key for key in saved if saved[key] != requested[key])
            if self.value_head != value_head:
                changed.append("value_head")
            raise ValueError(
                f"Policy settings differ from the requested fork ({', '.join(changed)})"
            )


def require_policy_input(record: Mapping[str, Any]) -> None:
    """Reject retired input formats before allocating the parameter arrays."""
    if "policy_input" not in record:
        raise UnsupportedPolicy(
            "v11 checkpoints require v0.3.4, the last compatible reader"
        )
    if record["policy_input"] != "scene":
        raise UnsupportedPolicy(
            f"unknown checkpoint policy input {record['policy_input']!r}"
        )
    if "policy_input_version" in record["hypers"]["observation_hypers"]:
        raise UnsupportedPolicy("checkpoint names both a graph and a v11 input version")
    if record.keys() & {"belief_schema_identity", "belief_content_manifest_identity"}:
        raise UnsupportedPolicy("this checkpoint requires belief input")


def read_policy_checkpoint(
    path: str | Path, record: Mapping[str, Any] | None = None
) -> PolicyCheckpoint:
    if record is None:
        record = read_metadata(path)
    require_policy_input(record)
    parameters, _ = read_safetensors(Path(path))
    return policy_from_arrays(parameters, record)


def policy_from_arrays(
    parameters: ParameterArrays, record: Mapping[str, Any]
) -> PolicyCheckpoint:
    """Bind parameters after checking the policy input header."""
    architecture = record["architecture"]
    if isinstance(architecture, Mapping) and "card_content" not in architecture:
        raise UnsupportedPolicy(
            f"Policy checkpoint predates the printed-program architecture; {written_at(record)}"
        )
    hypers = record["hypers"]
    model_hypers = hypers["agent_hypers"]
    if not isinstance(architecture, Mapping) or not isinstance(model_hypers, Mapping):
        raise ValueError("checkpoint requires explicit architecture and model settings")
    missing = [
        field.name
        for field in fields(PolicyConfig)
        if field.name not in model_hypers or field.name not in architecture
    ]
    if missing:
        raise UnsupportedPolicy(
            f"checkpoint lacks explicit {', '.join(missing)} settings ({written_at(record)}). "
            "Use v0.3.4, the last compatible reader"
        )
    if model_hypers.get("encoder") == "transformer" and (
        architecture.get("program_encoder") != PROGRAM_TRANSFORMER_ARCHITECTURE
    ):
        raise UnsupportedPolicy(
            f"unsupported policy program Transformer ({written_at(record)})"
        )
    vocabulary = PolicyVocabulary.model_validate(record["writer_catalog"])
    model = TypeAdapter(PolicyConfig).validate_python(model_hypers, extra="forbid")
    value_head = value_head_from_architecture(architecture)
    if architecture != policy_architecture(model, value_head):
        raise ValueError(
            "Policy architecture receipt differs from its model configuration"
        )
    if vocabulary.columns != input_columns(model.card_frames):
        raise UnsupportedPolicy(
            f"Policy checkpoint uses a different node layout; {written_at(record)}"
        )
    if len(set(vocabulary.words)) != len(vocabulary.words):
        raise ValueError("duplicate learned row key in policy checkpoint")
    if record.get("bc", {}).get("value_semantic", "signed_outcome") != "signed_outcome":
        raise UnsupportedPolicy("Policy checkpoints require a signed-outcome critic")
    binding = record["world_binding"]
    if not isinstance(binding, dict) or ("setups" in binding) == (
        "world_digest" in binding
    ):
        raise ValueError("Policy checkpoint requires a world or an exact setup binding")
    for name, parameter in parameters.items():
        if parameter.dtype != np.float32:
            raise TypeError(
                f"parameter {name}: expected float32, got {parameter.dtype}"
            )
    settings = DecisionSettings.model_validate(hypers["observation_hypers"])
    return PolicyCheckpoint(
        model,
        PolicySpace(settings, model.card_frames),
        vocabulary,
        parameters,
        binding,
        value_head=value_head,
    )


# safetensors: an 8-byte little-endian header length, a JSON header naming each
# tensor's dtype, shape and byte range, then the little-endian tensor bytes.
_DTYPES = {
    "F64": np.float64,
    "F32": np.float32,
    "F16": np.float16,
    "I64": np.int64,
    "I32": np.int32,
    "I16": np.int16,
    "I8": np.int8,
    "U64": np.uint64,
    "U32": np.uint32,
    "U16": np.uint16,
    "U8": np.uint8,
    "BOOL": np.bool_,
}
_CODES = {np.dtype(dtype): code for code, dtype in _DTYPES.items()}


def write_safetensors(
    path: Path, arrays: Mapping[str, np.ndarray], metadata: Mapping[str, str]
) -> None:
    parts = safetensor_parts(arrays, metadata)
    with path.open("wb") as file:
        file.writelines(parts)


def encode_safetensors(
    arrays: Mapping[str, np.ndarray], metadata: Mapping[str, str]
) -> bytes:
    return b"".join(safetensor_parts(arrays, metadata))


def safetensor_parts(
    arrays: Mapping[str, np.ndarray], metadata: Mapping[str, str]
) -> Iterable[bytes]:
    header: dict[str, Any] = {"__metadata__": dict(metadata)}
    blobs: list[bytes] = []
    offset = 0
    for name in sorted(arrays):
        array = np.asarray(arrays[name])
        if not array.flags.c_contiguous:
            array = np.ascontiguousarray(array)
        code = _CODES.get(array.dtype)
        if code is None:
            raise TypeError(f"{name}: dtype {array.dtype} has no safetensors code")
        blob = array.astype(array.dtype.newbyteorder("<"), copy=False).tobytes()
        header[name] = {
            "dtype": code,
            "shape": list(array.shape),
            "data_offsets": [offset, offset + len(blob)],
        }
        blobs.append(blob)
        offset += len(blob)
    encoded = json.dumps(header, separators=(",", ":")).encode()
    encoded += b" " * (-len(encoded) % 8)
    return (struct.pack("<Q", len(encoded)), encoded, *blobs)


def read_safetensors(path: Path) -> tuple[dict[str, np.ndarray], dict[str, str]]:
    return decode_safetensors(path.read_bytes())


def decode_safetensors(data: bytes) -> tuple[dict[str, np.ndarray], dict[str, str]]:
    if len(data) < 8:
        raise ValueError("truncated safetensors header")
    (length,) = struct.unpack("<Q", data[:8])
    if length > len(data) - 8:
        raise ValueError("invalid safetensors header length")
    header = json.loads(data[8 : 8 + length])
    if not isinstance(header, dict):
        raise ValueError("invalid safetensors header")
    metadata = header.pop("__metadata__", None) or {}
    if not isinstance(metadata, dict) or any(
        not isinstance(k, str) or not isinstance(v, str) for k, v in metadata.items()
    ):
        raise ValueError("invalid safetensors metadata")
    body = memoryview(data)[8 + length :]
    arrays = {}
    for name, entry in header.items():
        if not isinstance(entry, dict):
            raise ValueError(f"invalid safetensors entry {name!r}")
        try:
            start, end = entry["data_offsets"]
            dtype = np.dtype(_DTYPES[entry["dtype"]]).newbyteorder("<")
            arrays[name] = (
                np.frombuffer(body[start:end], dtype=dtype)
                .reshape(entry["shape"])
                .astype(dtype.newbyteorder("="))
            )
        except (KeyError, TypeError, ValueError) as error:
            raise ValueError(f"invalid safetensors tensor {name!r}") from error
    return arrays, metadata
