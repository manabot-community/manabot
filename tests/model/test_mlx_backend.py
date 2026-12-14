"""Portable Torch policies score the same native decisions on Apple Metal."""

from dataclasses import replace
from pathlib import Path
from unittest.mock import patch

import numpy as np
import pytest
import torch

from manabot.backends.torch.arrays import on_device
from manabot.backends.torch.checkpoint import save_policy
from manabot.backends.torch.scene_policy import ScenePolicy
from manabot.eval.agent_loader import mlx_available
from manabot.infra.profiler import Profiler
from manabot.policy.checkpoint import (
    read_metadata,
)
from manabot.policy.config import PolicyConfig
from manabot.policy.rows import PolicyRows
from manabot.scene.checkpoint import read_policy_checkpoint
from manabot.verify.text_observation import priority_root
from managym._managym import _policy_input
from tests.fixtures.scene_nodes import enable_messages, reordered_opt_rows
from tests.model.scene_reference import ProgramRanges


@pytest.fixture(autouse=True)
def metal() -> None:
    if not mlx_available():
        pytest.skip("requires Apple Silicon and the MLX extra")


@torch.inference_mode()
@pytest.mark.parametrize(
    "config",
    [
        PolicyConfig(30, 5, 2, encoder=encoder, card_frames=frames)
        for encoder in ("transformer", "gru", "separate-gru")
        for frames in (False, True)
    ]
    + [
        PolicyConfig(160, 5, 8, card_frames=True),
        PolicyConfig(64, 2, 2, program_depth=4, mlp_mult=4),
        PolicyConfig(64, 2, 2, program_depth=4, mlp_mult=4, backbone="rmsnorm_swiglu"),
    ],
)
def test_metal_scene_matches_torch_on_native_rows(
    tmp_path: Path,
    config: PolicyConfig,
) -> None:
    from manabot.backends.mlx.checkpoint import MLXBackend
    from manabot.backends.mlx.scene_policy import MLXScenePolicy

    torch.manual_seed(609)
    reference = ScenePolicy.from_config(config).eval()
    enable_messages(reference)
    rows = reordered_opt_rows(card_frames=config.card_frames).select(slice(0, 3))
    prepared = reference.prepare(rows, inference=True)
    assert len(set(prepared.graph.node_lengths)) == 2
    assert len(set(rows.action_counts)) == 2
    assert (prepared.graph.node_count > 1).any()
    assert prepared.programs.schedule is not None
    expected_logits, expected_values = reference.scene_inference().forward_distribution(
        on_device(prepared, "cpu")
    )
    path = tmp_path / "scene.safetensors"
    save_policy(
        reference, reference.observation_space, path, player_configs=None, extra=None
    )
    for precision, atol, rtol in (("float32", 1e-4, 1e-4), ("bfloat16", 3e-3, 3e-2)):
        policy, space = MLXBackend(precision).load_policy(path)
        assert isinstance(policy, MLXScenePolicy)
        assert policy.config == config
        assert space == reference.observation_space
        assert policy.world_binding == read_metadata(path)["world_binding"]
        run = policy.host_forward(Profiler(enabled=False))
        batch = policy.prepare(rows)
        logits, values = run(batch, True)
        assert values is not None and values.dtype == np.float32
        assert logits.dtype == np.float32 and logits.shape == batch.legal.shape
        np.testing.assert_allclose(
            logits, expected_logits.numpy(), atol=atol, rtol=rtol
        )
        np.testing.assert_allclose(
            values, expected_values[:, 0].numpy(), atol=atol, rtol=rtol
        )

        for i in range(len(rows)):
            single_logits, single_values = run(
                policy.prepare(rows.select(slice(i, i + 1))), True
            )
            np.testing.assert_allclose(
                single_logits, logits[i : i + 1], atol=atol, rtol=rtol
            )
            np.testing.assert_allclose(
                single_values, values[i : i + 1], atol=atol, rtol=rtol
            )


def test_metal_scene_caches_card_rules_across_games_and_skips_critic(
    tmp_path: Path,
) -> None:
    from manabot.backends.mlx import scene_policy
    from manabot.backends.mlx.checkpoint import MLXBackend

    reference = ScenePolicy(16, 2, depth=1)
    path = tmp_path / "scene.safetensors"
    save_policy(
        reference, reference.observation_space, path, player_configs=None, extra=None
    )
    policy, _ = MLXBackend().load_policy(path)
    assert isinstance(policy, scene_policy.MLXScenePolicy)
    run = policy.host_forward(Profiler(enabled=False))
    batches = [
        policy.prepare(
            PolicyRows.from_input(
                _policy_input(priority_root((name,), ("Island",))), 64
            )
        )
        for name in ("Opt", "Unsummon")
    ]
    definitions = [batch.programs.card_definitions for batch in batches]
    assert set(definitions[0]) & set(definitions[1])
    second_misses = tuple(d for d in definitions[1] if d not in definitions[0])
    assert second_misses

    with (
        patch.object(
            scene_policy, "prepare_card_batch", wraps=scene_policy.prepare_card_batch
        ) as prepare_cards,
        patch.object(
            scene_policy.MLXScenePolicy,
            "_values",
            side_effect=AssertionError("actor invoked critic"),
        ),
    ):
        first_logits, critic = run(batches[0], False)
        assert critic is None
        run(batches[1], False)
        warm_logits, _ = run(batches[0], False)
        np.testing.assert_allclose(warm_logits, first_logits, atol=1e-6, rtol=1e-5)
        policy.clear_cache()
        run(batches[0], False)
    assert [call.args[0] for call in prepare_cards.call_args_list] == [
        definitions[0],
        second_misses,
        definitions[0],
    ]


def test_metal_scene_reuses_board_traces_across_graph_shapes(tmp_path: Path) -> None:
    import mlx.core as mx

    from manabot.backends.inference import load_evaluator
    from manabot.backends.mlx.scene_policy import Board, MLXScenePolicy

    torch.manual_seed(609)
    reference = ScenePolicy(30, 5, depth=2)
    enable_messages(reference)
    path = tmp_path / "scene.safetensors"
    save_policy(
        reference, reference.observation_space, path, player_configs=None, extra=None
    )
    cast = reordered_opt_rows().select(slice(0, 2))
    opening = PolicyRows.from_input(
        _policy_input(
            priority_root(
                ("Opt", "Unsummon", "Consider"), ("Island", "Island", "Hill Giant")
            )
        ),
        64,
    )
    rows = PolicyRows.concatenate((cast, opening))

    compile_board = mx.compile
    traces = []

    def count_traces(score_board):
        def trace(board: Board, values: bool):
            traces.append((*board.counts.shape, board.binding.shape[0], values))
            return score_board(board, values)

        return compile_board(trace)

    with patch.object(mx, "compile", side_effect=count_traces):
        evaluator = load_evaluator(path, "float32", device="mlx")
    assert evaluator.execution.compiled
    assert isinstance(evaluator.policy, MLXScenePolicy)
    with patch.object(mx, "compile", side_effect=lambda score: score):
        eager = evaluator.policy.host_forward(Profiler(enabled=False))

    batches = [
        evaluator.policy.prepare(rows.select(selection))
        for selection in ([0, 1], [1, 2], [0, 1, 2], [1, 1], [0, 1], [0, 1] * 4)
    ]
    first, second, *_ = batches
    assert first.graph.node_lengths != second.graph.node_lengths
    assert len(first.graph.edge_source) != len(second.graph.edge_source)
    assert len(first.graph.offer_edges) != len(second.graph.offer_edges)
    assert tuple(map(len, first.graph.value_nodes)) != tuple(
        map(len, second.graph.value_nodes)
    )
    for batch in batches:
        scores, critic = evaluator.run(batch, True)
        expected_scores, expected_critic = eager(batch, True)
        np.testing.assert_allclose(scores, expected_scores, atol=1e-4, rtol=1e-4)
        np.testing.assert_allclose(critic, expected_critic, atol=1e-4, rtol=1e-4)

    assert traces == [
        (2, 32, 8, True),
        (4, 32, 16, True),
        (2, 16, 8, True),
        (8, 24, 24, True),
    ]


def test_metal_scene_rebinds_words_and_rejects_invalid_weights(tmp_path: Path) -> None:
    from manabot.backends.mlx.arrays import to_numpy
    from manabot.backends.mlx.checkpoint import assemble

    reference = ScenePolicy(16, 2, depth=1, encoder="gru")
    path = tmp_path / "scene.safetensors"
    save_policy(
        reference, reference.observation_space, path, player_configs=None, extra=None
    )
    saved = read_policy_checkpoint(path)
    name = "words.weight"
    weights = saved.parameters[name]
    # Reverse the saved word table and omit one row to model a new runtime key.
    vocabulary = saved.vocabulary.model_copy(
        update={"words": saved.vocabulary.words[:0:-1]}
    )
    rebound = assemble(
        replace(
            saved,
            vocabulary=vocabulary,
            parameters={**saved.parameters, name: weights[:0:-1].copy()},
        )
    )
    expected = weights.copy()
    expected[0] = 0
    np.testing.assert_array_equal(to_numpy(rebound.words.weight), expected)

    parameters = dict(saved.parameters)
    weight = parameters.pop("score.0.weight")
    with pytest.raises(KeyError, match=r"score\.layers\.0\.weight"):
        assemble(replace(saved, parameters=parameters))
    parameters["score.0.weight"] = weight[:-1]
    with pytest.raises(ValueError, match=r"score\.layers\.0\.weight: canonical .* MLX"):
        assemble(replace(saved, parameters=parameters))


def test_metal_scene_scores_without_runtime_text_or_printed_rules() -> None:
    from manabot.backends.mlx.scene_policy import MLXScenePolicy

    reference = ScenePolicy(16, 2, depth=1)
    policy = MLXScenePolicy(reference.config, reference.observation_space)
    policy.prepare_inference()
    rows = PolicyRows.from_input(
        _policy_input(priority_root(("Opt",), ("Island",))), 64
    )
    batch = policy.prepare(rows)
    graph = batch.graph
    empty = replace(
        batch,
        programs=ProgramRanges("transformer", policy.vocabulary.catalog).table(
            np.asarray
        ),
        graph=replace(
            graph,
            node_text=graph.node_text[:0],
            text_node=graph.text_node[:0],
            node_card=np.zeros_like(graph.node_card),
            edge_span=np.zeros_like(graph.edge_span),
            edge_label=np.zeros_like(graph.edge_label),
            edge_literal=np.zeros_like(graph.edge_literal),
        ),
    )
    logits, critic = policy.host_forward(Profiler(enabled=False))(empty, True)
    assert np.isfinite(logits[empty.legal]).all()
    assert critic is not None and np.isfinite(critic).all()


def test_hosted_default_matches_torch_on_a_live_decision(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Exercise the actual published bytes on both readers, including vocabulary binding."""
    from urllib.error import HTTPError, URLError

    from manabot.backends.inference import load_evaluator
    from manabot.sim.policy_provider import _ensure_hosted_artifact, _fetch_hosted_index

    monkeypatch.setenv("ACADEMY_HOSTED_POLICIES", "1")
    monkeypatch.delenv("ACADEMY_POLICIES_URL", raising=False)
    index = _fetch_hosted_index()
    if index is None:
        pytest.skip(
            "hosted policy index unavailable at https://policies.manabot.gg/index.json"
        )
    entry = next(p for p in index["policies"] if p["id"] == index["default_policy"])
    try:
        path = _ensure_hosted_artifact(
            entry["url"], entry["sha256"], entry.get("size_bytes")
        )
    except HTTPError:
        raise
    except (URLError, TimeoutError) as error:
        pytest.skip(f"hosted checkpoint unavailable at {entry['url']} ({error})")

    env = priority_root(("Lightning Bolt",), ("Mountain",))
    reference = load_evaluator(path, "float32", device="cpu")
    space = reference.policy.observation_space
    rows = space.encode(env)
    expected = reference.forward(reference.prepare(rows))
    candidate = load_evaluator(path, "float32", device="mlx")
    assert candidate.policy.observation_space == space
    scores, values = candidate.forward(candidate.prepare(rows))
    assert np.isfinite(scores[0, : env.action_count()]).all()
    np.testing.assert_allclose(scores, expected[0], atol=1e-4, rtol=1e-4)
    np.testing.assert_allclose(values, expected[1], atol=1e-4, rtol=1e-4)
