"""Bind policy checkpoint metadata to the installed viewer row contract."""

from collections.abc import Mapping
from dataclasses import asdict, dataclass, fields
from pathlib import Path
from typing import Any

import numpy as np
from pydantic import BaseModel, ConfigDict, TypeAdapter

from manabot.env.decision_settings import DecisionSettings
from manabot.infra.identity import canonical_sha256
from manabot.model.world import written_at
from manabot.policy.checkpoint import (
    ParameterArrays,
    UnsupportedPolicy,
    read_metadata,
    read_safetensors,
)
from manabot.policy.config import PolicyConfig
from manabot.policy.input import InputColumns, Vocabulary, Word, input_columns
from manabot.policy.rows import PolicySpace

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


def policy_architecture(model: PolicyConfig) -> dict[str, object]:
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
    return architecture


def training_input(model: PolicyConfig, vocabulary: Vocabulary) -> str:
    """Bind the architecture, lookup indices and printed text used in training."""
    architecture = policy_architecture(model)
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
class SceneCheckpoint:
    model: PolicyConfig
    space: PolicySpace
    vocabulary: PolicyVocabulary
    parameters: ParameterArrays
    world_binding: dict[str, Any]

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

    def require_model(self, model: PolicyConfig) -> None:
        if self.model != model:
            saved, requested = asdict(self.model), asdict(model)
            fields = sorted(key for key in saved if saved[key] != requested[key])
            raise ValueError(
                f"Policy settings differ from the requested fork ({', '.join(fields)})"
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
) -> SceneCheckpoint:
    if record is None:
        record = read_metadata(path)
    require_policy_input(record)
    parameters, _ = read_safetensors(Path(path))
    return scene_from_arrays(parameters, record)


def scene_from_arrays(
    parameters: ParameterArrays, record: Mapping[str, Any]
) -> SceneCheckpoint:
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
    if architecture != policy_architecture(model):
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
    return SceneCheckpoint(
        model, PolicySpace(settings, model.card_frames), vocabulary, parameters, binding
    )
