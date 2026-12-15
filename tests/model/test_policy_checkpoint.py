"""The Torch worker reopens policy weights on the same native decisions."""

from dataclasses import replace
import json
from pathlib import Path

import pytest
import torch

from manabot.backends.torch.arrays import on_device
from manabot.backends.torch.checkpoint import BACKEND
from manabot.backends.torch.policy import Policy
from manabot.backends.torch.runtime import create_policy
from manabot.env.decision_settings import DecisionSettings
from manabot.infra.identity import canonical_sha256
from manabot.policy.checkpoint import (
    PolicyVocabulary,
    UnsupportedPolicy,
    read_metadata,
    read_safetensors,
    training_input,
    write_safetensors,
)
from manabot.policy.config import Backbone, PolicyConfig
from manabot.policy.prepare import Prepared
from manabot.policy.rows import PolicyRows, PolicySpace
from manabot.verify.modal_spells import choose
from manabot.verify.text_observation import priority_root
import managym
from managym._managym import _policy_input
from tests.fixtures.input_nodes import (
    TOKEN_KINDS,
    answer,
    columns,
    dreadknight_graveyard,
    resolve,
    word,
)
from tests.fixtures.representation import advance_to_next_turn
from tests.model.input_reference import reference_catalog


def test_policy_layouts_share_card_rules() -> None:
    base = Policy(16, 2, depth=1, card_frames=False)
    frames = Policy(16, 2, depth=1, card_frames=True)
    assert base.vocabulary.columns != frames.vocabulary.columns
    assert base.vocabulary.catalog is frames.vocabulary.catalog
    assert base.vocabulary.catalog.binding is frames.vocabulary.catalog.binding


@torch.no_grad()
@BACKEND.runtime.scoped(1, "float32", "cpu")
@pytest.mark.parametrize("card_frames", [False, True])
def test_policy_checkpoint_reopens_and_rebinds_learned_rows(
    tmp_path: Path, card_frames: bool
) -> None:
    players = [
        managym.PlayerConfig("p0", {"Island": 12, "Octopus Form": 12}),
        managym.PlayerConfig("p1", {"Mountain": 12, "Firebending Lesson": 12}),
    ]
    env = managym.Env(seed=609)
    env.reset(players)
    space = PolicySpace(
        DecisionSettings(max_actions=64, action_overflow="first-legal"), card_frames
    )
    policy = Policy(
        16, 2, depth=1, encoder="gru", space=space, card_frames=card_frames
    ).eval()
    rows = PolicyRows.from_input(
        _policy_input(env, card_frames=card_frames),
        space.settings.max_actions,
    )
    assert (rows.inputs[0].nodes["count"] > 1).any()

    def scores(agent: Policy) -> tuple[torch.Tensor, torch.Tensor]:
        return agent.forward_distribution(on_device(agent.prepare(rows), "cpu"))

    expected = scores(policy)
    path = tmp_path / "policy.safetensors"

    BACKEND.save_policy(policy, space, path, player_configs=players)
    meta = read_metadata(path)
    assert meta["policy_input"] == "scene"
    assert meta["architecture"]["card_frames"] is card_frames
    assert "program_encoder" not in meta["architecture"]
    assert meta["hypers"]["agent_hypers"]["card_frames"] is card_frames
    assert "cards" not in meta["writer_catalog"]
    arrays, metadata = read_safetensors(path)
    assert "cards.weight" not in arrays
    assert "printed_norm.weight" in arrays
    assert "policy_input_version" not in meta["hypers"]["observation_hypers"]
    restored, restored_space = BACKEND.load_policy(path)
    assert isinstance(restored, Policy)
    assert restored_space == space
    assert not restored.training
    assert restored.world_binding == meta["world_binding"]

    torch.testing.assert_close(scores(restored), expected, atol=0, rtol=0)

    architecture = dict(meta["architecture"])
    for key in ("program_depth", "mlp_mult", "backbone"):
        del architecture[key]
    assert training_input(policy.config, policy.vocabulary) == canonical_sha256(
        {
            "architecture": architecture,
            "vocabulary": PolicyVocabulary.from_vocabulary(
                policy.vocabulary
            ).model_dump(),
            "printed": reference_catalog(policy.vocabulary.catalog).card_bank,
        }
    )
    catalog = json.loads(metadata["writer_catalog"])
    added_words = {
        word("field", "entered_this_turn"),
        word("field", "power_up_activations"),
        word("field", "was_active_last_turn"),
    }
    saved_rows = [
        i
        for i, key in reversed(list(enumerate(catalog["words"])))
        if tuple(key) not in added_words
    ]
    assert len(saved_rows) == len(catalog["words"]) - len(added_words)
    catalog["words"] = [catalog["words"][i] for i in saved_rows]
    arrays["words.weight"] = arrays["words.weight"][saved_rows]
    metadata["writer_catalog"] = json.dumps(catalog)
    write_safetensors(path, arrays, metadata)
    rebound, rebound_space = BACKEND.load_policy(path)
    assert isinstance(rebound, Policy)
    assert rebound_space == space
    assert (
        torch.count_nonzero(
            rebound.words.weight[
                [rebound.vocabulary.catalog.words[key] for key in added_words]
            ]
        )
        == 0
    )
    torch.testing.assert_close(scores(rebound), expected, atol=0, rtol=0)

    columns = catalog["columns"]
    board_facts = {
        "lands_played_this_turn",
        "summoning_sick",
        "is_token",
        "exhausted_abilities",
    }
    catalog["columns"] = [
        (kind, [column for column in fields if column[0] not in board_facts])
        for kind, fields in columns
    ]
    metadata["writer_catalog"] = json.dumps(catalog)
    metadata["source"] = json.dumps({"commit": "92e9f4464"})
    write_safetensors(path, arrays, metadata)
    with pytest.raises(
        UnsupportedPolicy, match="different node layout.*written at revision 92e9f4464"
    ):
        BACKEND.load_policy(path)

    catalog["columns"] = columns
    metadata["writer_catalog"] = json.dumps(catalog)
    architecture = dict(meta["architecture"])
    del architecture["card_content"]
    legacy = json.loads(metadata["hypers"])
    legacy["agent_hypers"]["identity_dropout"] = 0.5
    metadata["architecture"] = json.dumps(architecture)
    metadata["hypers"] = json.dumps(legacy)
    metadata["source"] = json.dumps({"commit": "256cd61df"})
    write_safetensors(path, arrays, metadata)
    with pytest.raises(UnsupportedPolicy, match="written at revision 256cd61df"):
        BACKEND.load_policy(path)

    metadata["architecture"] = json.dumps(meta["architecture"])
    meta["hypers"]["observation_hypers"]["policy_input_version"] = 11
    metadata["hypers"] = json.dumps(meta["hypers"])
    write_safetensors(path, arrays, metadata)
    with pytest.raises(UnsupportedPolicy, match="both a graph and"):
        BACKEND.load_policy(path)


def rebound_without_words(
    path: Path, card_frames: bool, missing: set[tuple[int, int]]
) -> tuple[Policy, Policy]:
    with torch.random.fork_rng(devices=[]):
        torch.manual_seed(609)
        policy = Policy(16, 2, depth=1, card_frames=card_frames).eval()
    BACKEND.save_policy(policy, policy.observation_space, path, player_configs=None)
    arrays, metadata = read_safetensors(path)
    catalog = json.loads(metadata["writer_catalog"])
    words = catalog["words"]
    keep = [i for i, key in enumerate(words) if tuple(key) not in missing]
    assert len(keep) == len(words) - len(missing)
    catalog["words"] = [words[i] for i in keep]
    arrays["words.weight"] = arrays["words.weight"][keep]
    metadata["writer_catalog"] = json.dumps(catalog)
    write_safetensors(path, arrays, metadata)
    rebound, _ = BACKEND.load_policy(path)
    assert isinstance(rebound, Policy)
    for key in missing:
        row = rebound.vocabulary.catalog.words[key]
        assert torch.count_nonzero(rebound.words.weight[row]) == 0
    return policy, rebound


@torch.no_grad()
@BACKEND.runtime.scoped(1, "float32", "cpu")
@pytest.mark.parametrize("card_frames", [False, True])
def test_rebound_policy_scores_play_grants(tmp_path: Path, card_frames: bool) -> None:
    policy, rebound = rebound_without_words(
        tmp_path / "before-adventure-only.safetensors",
        card_frames,
        {word("field", "adventure_only"), word("variant", "PlayFace::AdventureOnly")},
    )

    def check_existing(env: managym.Env) -> None:
        graph = _policy_input(env, card_frames=card_frames)
        assert any(answer(edge, "grantee") for edge in graph.edges)
        expected = policy(policy.prepare(graph))
        torch.testing.assert_close(
            rebound(rebound.prepare(graph)), expected, atol=0, rtol=0
        )

    env = priority_root(
        ("Smaug, the Great Calamity",), ("Mountain",) * 12, opponent=("Gray Ogre",)
    )
    choose(env, "Spew Flame")
    choose(env, "Gray Ogre")
    resolve(env)
    check_existing(env)

    env = priority_root(("Sozin's Comet",), ("Mountain",) * 2)
    choose(env, "Foretell")
    check_existing(env)

    env = priority_root(("Bygone Colossus",), ("Plains",) * 9)
    choose(env, "with warp")
    resolve(env)
    advance_to_next_turn(env)
    check_existing(env)

    graph = _policy_input(dreadknight_graveyard(), card_frames=card_frames)
    scores, value = rebound(rebound.prepare(graph))
    assert scores.numel() > 1 and scores.isfinite().all() and value.isfinite()


@torch.no_grad()
@BACKEND.runtime.scoped(1, "float32", "cpu")
@pytest.mark.parametrize("card_frames", [False, True])
def test_rebound_policy_scores_flag_and_count_history(
    tmp_path: Path, card_frames: bool
) -> None:
    flag_word = word("field", "was_active_last_turn")
    policy, rebound = rebound_without_words(
        tmp_path / "before-history.safetensors", card_frames, {flag_word}
    )
    space = policy.observation_space
    flag_row = rebound.vocabulary.catalog.words[flag_word]

    history_word = word("variant", "TurnCount::NoncombatDamageTaken")
    history = [
        history_word,
        word("variant", "HistoryTurn::LastTurn"),
        (TOKEN_KINDS["integer"], 3),
    ]
    for reads_history in (False, True):
        hand = (
            ("Lightning Bolt", "Command the Stage")
            if reads_history
            else ("Lightning Bolt",)
        )
        env = priority_root(hand, ("Mountain",))
        choose(env, "(Lightning Bolt)")
        choose(env, "Target Opponent")
        resolve(env)
        advance_to_next_turn(env)
        native = _policy_input(env, card_frames=card_frames)
        assert [flag_word] in native.nodes[1].programs
        assert columns(native, 0)["life"] == 17
        assert (history in native.nodes[0].programs) is reads_history

        rows = PolicyRows.from_input(native, space.settings.max_actions)
        prepared = on_device(rebound.prepare(rows), "cpu")
        assert isinstance(prepared, Prepared)
        graph, table = prepared.graph, prepared.programs
        first_words = table.words[
            table.pool_tokens[table.pool_offsets[graph.node_text]]
        ]
        history_row = rebound.vocabulary.catalog.words[history_word]
        # Keep the native decision and all other bindings fixed in the control.
        keep = (first_words != flag_row) & (first_words != history_row)
        control = replace(
            graph, node_text=graph.node_text[keep], text_node=graph.text_node[keep]
        )
        logits, value = rebound.forward_distribution(prepared)
        old_logits, old_value = rebound.forward_distribution(
            replace(prepared, graph=control)
        )
        if reads_history:
            assert not torch.equal(logits, old_logits)
            assert not torch.equal(value, old_value)
        else:
            torch.testing.assert_close(
                (logits, value), (old_logits, old_value), atol=0, rtol=0
            )


@torch.no_grad()
def test_policy_transformer_checkpoint_requires_rotary_architecture(
    tmp_path: Path,
) -> None:
    env = managym.Env(seed=609)
    env.reset(
        [
            managym.PlayerConfig("p0", {"Island": 12, "Octopus Form": 12}),
            managym.PlayerConfig("p1", {"Mountain": 12, "Firebending Lesson": 12}),
        ]
    )
    policy = Policy.from_config(PolicyConfig(30, 5, depth=1)).eval()
    space = policy.observation_space
    config = PolicyConfig(30, 5, depth=1)
    assert create_policy(space, config).config == policy.config == config
    assert config.encoder == "transformer" and not config.card_frames
    rows = PolicyRows.from_input(_policy_input(env), space.settings.max_actions)
    expected = policy.forward_distribution(on_device(policy.prepare(rows), "cpu"))
    path = tmp_path / "transformer.safetensors"
    BACKEND.save_policy(policy, space, path, player_configs=None)
    restored, _ = BACKEND.load_policy(path)
    assert isinstance(restored, Policy)
    assert restored.config == config
    torch.testing.assert_close(
        restored.forward_distribution(on_device(restored.prepare(rows), "cpu")),
        expected,
        atol=0,
        rtol=0,
    )

    arrays, metadata = read_safetensors(path)
    architecture = json.loads(metadata["architecture"])
    assert architecture.pop("program_encoder") == "rope_qk_norm"
    hypers = json.loads(metadata["hypers"])
    # Width 12 / 4 was supported by the padded Transformer and is invalid for RoPE.
    architecture.update(width=12, heads=4)
    hypers["agent_hypers"].update(width=12, heads=4)
    metadata.update(
        architecture=json.dumps(architecture),
        hypers=json.dumps(hypers),
        source=json.dumps({"commit": "b36ba3779c"}),
    )
    write_safetensors(path, arrays, metadata)
    with pytest.raises(
        UnsupportedPolicy, match="program Transformer.*written at revision b36ba3779c"
    ):
        BACKEND.load_policy(path)

    with pytest.raises(ValueError, match="even head width"):
        Policy(12, 4, encoder="transformer")


@torch.no_grad()
@pytest.mark.parametrize("backbone", ["layernorm_relu", "rmsnorm_swiglu"])
def test_policy_custom_transformer_checkpoint(
    tmp_path: Path, backbone: Backbone
) -> None:
    config = PolicyConfig(32, 4, 2, program_depth=4, mlp_mult=3, backbone=backbone)
    policy = create_policy(PolicySpace(), config).eval()
    assert policy.config == config
    assert len(policy.transformer) == 4
    assert len(policy.blocks) == 2
    if config.uses_swiglu:
        assert policy.blocks[0].mlp.w_gate.weight.shape == (64, 32)
        assert isinstance(policy.program_norm, torch.nn.RMSNorm)
        assert policy.program_norm.eps == 1e-5
    else:
        assert policy.blocks[0].mlp[0].weight.shape == (96, 32)
        assert isinstance(policy.program_norm, torch.nn.LayerNorm)
    for stack in (policy.transformer, policy.blocks):
        for block in stack:
            down = block.mlp.w_down if config.uses_swiglu else block.mlp[-1]
            for projection in (block.output, down):
                weight = projection.weight
                expected = torch.eye(config.width) / (2 * len(stack))
                torch.testing.assert_close(
                    weight @ weight.T, expected, atol=1e-6, rtol=1e-5
                )
    assert policy.blocks[0].forward_message.weight.count_nonzero() == 0
    assert policy.blocks[0].reverse_message.weight.count_nonzero() == 0
    torch.testing.assert_close(policy.value[-1].weight.norm(), torch.tensor(0.01))
    assert training_input(config, policy.vocabulary) != training_input(
        replace(config, program_depth=2), policy.vocabulary
    )
    implicit_mult = training_input(replace(config, mlp_mult=None), policy.vocabulary)
    assert implicit_mult == training_input(
        replace(config, mlp_mult=config.heads), policy.vocabulary
    )
    assert implicit_mult != training_input(config, policy.vocabulary)

    path = tmp_path / "custom.safetensors"
    BACKEND.save_policy(policy, policy.observation_space, path, player_configs=None)
    arrays, metadata = read_safetensors(path)
    architecture = json.loads(metadata["architecture"])
    assert architecture["actor"] == ("silu" if config.uses_swiglu else "relu")
    assert architecture["critic"] == f"count_weighted_{architecture['actor']}"
    restored, _ = BACKEND.load_policy(path)
    assert restored.config == config
    torch.testing.assert_close(
        restored.state_dict(), policy.state_dict(), atol=0, rtol=0
    )


@pytest.mark.parametrize(
    "field", ["backbone", "program_depth", "mlp_mult", "encoder", "card_frames"]
)
@pytest.mark.parametrize("missing_from", ["architecture", "hypers", "both"])
def test_implicit_architecture_requires_previous_reader(
    tmp_path: Path, field: str, missing_from: str
) -> None:
    from dataclasses import asdict

    from manabot.policy.checkpoint import (
        checkpoint_metadata,
        policy_architecture,
        read_policy_checkpoint,
    )

    model = PolicyConfig(16, 2, 1)
    architecture = policy_architecture(model)
    settings = asdict(model)
    if missing_from != "hypers":
        del architecture[field]
    if missing_from != "architecture":
        del settings[field]
    path = tmp_path / "implicit.safetensors"
    write_safetensors(
        path,
        {},
        checkpoint_metadata(
            {
                "policy_input": "scene",
                "architecture": architecture,
                "hypers": {"agent_hypers": settings, "observation_hypers": {}},
            }
        ),
    )
    with pytest.raises(UnsupportedPolicy, match=rf"{field}.*v0\.3\.4"):
        read_policy_checkpoint(path)
