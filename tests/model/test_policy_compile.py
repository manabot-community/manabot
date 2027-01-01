"""Check the policy compile boundary without renting a CUDA worker."""

from collections.abc import Iterator
from contextlib import contextmanager
from copy import deepcopy
from dataclasses import fields, replace
import os
from unittest.mock import patch

import pytest
import torch
from torch._subclasses.fake_tensor import FakeTensorMode
from torch.fx.experimental.dynamic_spec import ShapesSpec
from torch.nn.attention import SDPBackend

from manabot.backends.torch.arrays import on_device
from manabot.backends.torch.collection import CollectionSession
from manabot.backends.torch.compile import eager_forward
from manabot.backends.torch.compile_cache import cache_key
from manabot.backends.torch.learner import Learner
from manabot.backends.torch.policy import (
    Inference,
    Policy,
    _program_shapes_spec,
    attend_packed,
)
from manabot.policy.config import Backbone
from manabot.policy.input import InputBatch, JaggedPrograms
from manabot.policy.prepare import Prepared
from manabot.semantic.learning import TOKEN_KINDS
from manabot.training.learning import Precision
from tests.fixtures.input_nodes import reordered_opt_rows
from tests.model.input_reference import ProgramRanges


def _cpu_packed_attention(q, k, v, offsets, _max_length):
    # The CPU jagged fallback cannot run under FakeTensor. Dense attention
    # with the same sequence boundaries exercises the multi-game board trace.
    positions = torch.arange(q.shape[0], device=q.device)
    game = torch.searchsorted(offsets[1:], positions, right=True)
    return (
        torch.nn.functional.scaled_dot_product_attention(
            *(part.transpose(0, 1).unsqueeze(0) for part in (q, k, v)),
            attn_mask=game[:, None] == game[None, :],
        )
        .squeeze(0)
        .transpose(0, 1)
    )


def test_frozen_cpu_attention_keeps_ragged_sequences_separate() -> None:
    lengths = (5, 2, 7)
    offsets = torch.tensor([0, 5, 7, 14])
    generator = torch.Generator().manual_seed(609)
    projections = [torch.randn(14, 2, 8, generator=generator) for _ in range(3)]
    expected = _cpu_packed_attention(*projections, offsets, max(lengths))
    with (
        torch.inference_mode(),
        patch("manabot.backends.torch.policy.attend_jagged") as nested,
    ):
        actual = attend_packed(*projections, offsets, max(lengths), lengths)
        nested.assert_not_called()
    torch.testing.assert_close(actual, expected)


def test_policy_collection_stays_eager_on_cpu(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    model = Policy(16, 2, depth=1)
    session = CollectionSession(device="cpu", seed=609, precision="bf16")
    monkeypatch.setenv("MANABOT_TORCH_COMPILE", "1")
    rows = reordered_opt_rows().select(slice(0, 2))
    with (
        session.scope(model) as collection,
        patch.object(Inference, "score_board") as compiled,
    ):
        assert isinstance(collection.inference, Inference)
        assert not collection.inference.compiled
        obs = collection._prepare(rows)
        actual = collection.inference.forward_distribution(obs)
        with eager_forward():
            expected = collection.inference.forward_distribution(obs)
        compiled.assert_not_called()
    torch.testing.assert_close(actual, expected)


@pytest.mark.parametrize("device_name", ("cuda", "mps"))
def test_policy_board_compile_default_respects_precision_and_overrides(
    monkeypatch: pytest.MonkeyPatch, device_name: str
) -> None:
    monkeypatch.delenv("MANABOT_TORCH_COMPILE", raising=False)
    model = Policy(16, 2, depth=1)
    device = torch.device(device_name)
    session = CollectionSession(device="cpu", seed=609, precision="bf16")
    # Exercise dispatch without allocating CUDA or MPS buffers.
    session.device = device
    with patch("manabot.backends.torch.collection.device_of", return_value=device):
        with session.scope(model) as collection:
            assert isinstance(collection.inference, Inference)
            assert collection.inference.compiled == (device_name == "cuda")
        with eager_forward(), session.scope(model) as collection:
            assert isinstance(collection.inference, Inference)
            assert not collection.inference.compiled
        monkeypatch.setenv("MANABOT_TORCH_COMPILE", "0")
        with session.scope(model) as collection:
            assert isinstance(collection.inference, Inference)
            assert not collection.inference.compiled
        monkeypatch.delenv("MANABOT_TORCH_COMPILE")
        session.precision = "float32"
        with session.scope(model) as collection:
            assert isinstance(collection.inference, Inference)
            assert not collection.inference.compiled


@pytest.mark.parametrize(
    ("device", "precision", "compile_forward", "expected"),
    [
        ("cuda", "bf16", True, True),
        ("cuda", "bf16", False, False),
        ("cuda", "float32", True, False),
        ("mps", "bf16", True, False),
        ("cpu", "float32", True, False),
    ],
)
def test_policy_learner_compile_default(
    device: str, precision: Precision, compile_forward: bool, expected: bool
) -> None:
    model = Policy(16, 2, depth=1)
    with (
        patch.object(model, "to", return_value=model),
        patch("torch.cuda.is_bf16_supported", return_value=True),
    ):
        learner = Learner(
            model,
            device,
            minibatch_rows=1,
            precision=precision,
            compile_forward=compile_forward,
        )
    assert learner.agent._compile_programs is expected


def test_policy_learner_opt_in_still_runs_eager_on_cpu() -> None:
    model = Policy(16, 2, depth=1)
    obs = on_device(model.prepare_admitted(reordered_opt_rows()), "cpu")
    assert isinstance(obs, Prepared)
    assert isinstance(obs.programs.schedule, JaggedPrograms)
    model._compile_programs = True
    with (
        torch.autocast("cpu", dtype=torch.bfloat16),
        patch.object(model, "_run_compiled_program_tokens") as compiled,
    ):
        actual = model._encode_program_tokens(obs.programs)
        with eager_forward():
            expected = model._encode_program_tokens(obs.programs)
    compiled.assert_not_called()
    torch.testing.assert_close(actual, expected)


@contextmanager
def _trace_forwards(*, attention: bool = True) -> Iterator[None]:
    """Keep the production compile options and count handles as well as graphs."""
    torch._dynamo.reset()
    compile = torch.compile
    graphs = []

    def record_graph(graph: torch.fx.GraphModule, _inputs: list[object]):
        graphs.append(graph)
        return graph.forward

    def trace(body, *, backend, **options):
        assert backend == "inductor"
        assert options["fullgraph"] and options["isolate_recompiles"]
        assert isinstance(options["dynamic_shapes"], ShapesSpec)
        return compile(body, backend=record_graph, **options)

    with (
        patch.dict(os.environ, MANABOT_COMPILE_CACHE="1"),
        patch("torch.compile", side_effect=trace) as compiled,
        patch("manabot.backends.torch.compile.load_cache", return_value=0) as load,
        patch.object(torch.compiler, "save_cache_artifacts") as save,
        patch("manabot.backends.torch.policy.attend_jagged", _cpu_packed_attention),
        torch._dynamo.config.patch(recompile_limit=1, fail_on_recompile_limit_hit=True),
    ):
        yield
        assert torch.fx.experimental._config.use_duck_shape
        expected = 2 if attention else 1
        assert compiled.call_count == len(graphs) == load.call_count == expected
        assert load.call_args_list == [load.call_args] * expected
        save.assert_not_called()
        for graph in graphs:
            assert ("scaled_dot_product_attention" in graph.code) == attention


def _board_variants(
    graph: InputBatch[torch.Tensor],
) -> Iterator[InputBatch[torch.Tensor]]:
    # Reassign existing nodes to the otherwise absent kind, without
    # changing the topology, games, or offered-action count.
    assert len(graph.node_values[2]) == 0
    for count in (0, 1, 8, 0):
        destinations = list(graph.value_nodes)
        values = list(graph.node_values)
        destinations[2], destinations[1] = (
            destinations[1][:count].clone(),
            destinations[1][count:].clone(),
        )
        values[2], values[1] = (
            values[2].new_ones((count, values[2].shape[1])),
            values[1][count:].clone(),
        )
        yield replace(
            graph,
            value_nodes=tuple(destinations),
            node_values=tuple(values),
            node_lengths=(),
        )

    # Exercise empty and singleton text, edge and offer axes independently
    # of the number of nodes. Keep only the selected offered edges.
    for count in (0, 1):
        edges = graph.offer_edges[:count]
        yield replace(
            graph,
            node_text=graph.node_text[:count],
            text_node=graph.text_node[:count],
            offer_edges=torch.arange(count),
            **{
                field.name: getattr(graph, field.name)[edges]
                for field in fields(graph)
                if field.name.startswith("edge_")
            },
        )


@pytest.mark.parametrize("backbone", ["layernorm_relu", "rmsnorm_swiglu"])
@pytest.mark.parametrize("card_frames", [False, True])
def test_compiled_board_traces_without_owning_weights(
    backbone: Backbone,
    card_frames: bool,
) -> None:
    model = Policy(16, 2, depth=1, backbone=backbone, card_frames=card_frames)
    rows = reordered_opt_rows(card_frames=card_frames)
    original = deepcopy(model.state_dict())
    parameters = tuple(model.parameters())
    optimizer = torch.optim.Adam(parameters)
    with torch.no_grad(), _trace_forwards():
        for size in (1, 2, 3):
            obs = on_device(model.prepare_admitted(rows.select(slice(0, size))), "cpu")
            assert isinstance(obs, Prepared)
            inference = Inference(model, compiled=True)
            programs = model.encode_programs(obs.programs, inference)
            max_nodes = max(obs.graph.node_lengths)
            for graph in _board_variants(obs.graph):
                torch.testing.assert_close(
                    inference.score_board(graph, programs, max_nodes),
                    model._score_board(graph, programs, max_nodes),
                )
    assert all(
        prior is current
        for prior, current in zip(
            optimizer.param_groups[0]["params"], model.parameters(), strict=True
        )
    )
    torch.testing.assert_close(model.state_dict(), original)
    ema = deepcopy(model)
    assert ema.load_state_dict(original, strict=True).missing_keys == []
    assert all(
        prior is not copied
        for prior, copied in zip(parameters, ema.parameters(), strict=True)
    )


def test_depth_zero_board_needs_no_attention_split() -> None:
    model = Policy(16, 2, depth=0)
    inference = Inference(model, compiled=True)
    rows = reordered_opt_rows()
    with torch.no_grad(), _trace_forwards(attention=False):
        for size in (1, 2, 3):
            obs = on_device(model.prepare_admitted(rows.select(slice(0, size))), "cpu")
            programs = model.encode_programs(obs.programs, inference)
            args = obs.graph, programs, max(obs.graph.node_lengths)
            torch.testing.assert_close(
                inference.score_board(*args), model._score_board(*args)
            )


def test_policy_megacache_keys_bind_architecture_and_mode() -> None:
    shallow = Policy(16, 2, depth=1)
    deep = Policy(16, 2, depth=2)
    framed = Policy(16, 2, depth=1, card_frames=True)
    device = torch.device("cpu")

    def key(policy: Policy):
        return cache_key(policy, device)

    original = key(shallow)
    with torch.inference_mode():
        inference = key(shallow)
    with torch.no_grad():
        assert original == key(shallow)
    assert original == key(deepcopy(shallow))
    assert (
        len(
            {
                original.digest,
                inference.digest,
                key(deep).digest,
                key(framed).digest,
                key(Policy(16, 2, depth=1, program_depth=1)).digest,
                key(Policy(16, 2, depth=1, backbone="rmsnorm_swiglu")).digest,
            }
        )
        == 6
    )


@pytest.mark.parametrize("backbone", ["layernorm_relu", "rmsnorm_swiglu"])
def test_compiled_programs_trace_two_graphs_across_lengths(
    backbone: Backbone,
) -> None:
    """Program encoding captures dense and jagged graphs, whatever `max_length` is."""
    model = Policy(16, 2, depth=1, backbone=backbone)
    kind = TOKEN_KINDS["integer"]
    with _trace_forwards():
        # Short programs add words without adding positions to the attention input.
        for lengths in ((3,), (3, 5), (8, 1), (4, 9, 3, 2), (7, 7), (5, 3, 3, 4)):
            ranges = ProgramRanges("transformer", model.vocabulary.catalog)
            for i, length in enumerate(lengths):
                ranges.reference(((kind, i),) * length)
            table = ranges.table(torch.from_numpy)
            assert isinstance(table.schedule, JaggedPrograms)
            actual = model._run_compiled_program_tokens(table, table.schedule)
            torch.testing.assert_close(actual, model._encode_program_tokens(table))
            actual.sum().backward()


@pytest.mark.parametrize(
    "backend", [SDPBackend.FLASH_ATTENTION, SDPBackend.EFFICIENT_ATTENTION]
)
def test_jagged_program_attention_traces_backward(backend: SDPBackend) -> None:
    """Trace the real nested attention operators without executing CUDA kernels."""
    model = Policy(16, 2, depth=1, program_depth=1)
    body = torch.compile(
        Policy._encode_jagged_program_tokens,
        backend="aot_eager",
        fullgraph=True,
        dynamic_shapes=_program_shapes_spec(single=False),
        isolate_recompiles=True,
    )
    with (
        FakeTensorMode(allow_non_fake_inputs=True),
        patch(
            "torch.nested._internal.sdpa._select_sdp_backend", return_value=backend
        ) as select,
        torch.autocast("cpu", dtype=torch.bfloat16),
    ):
        output = body(
            model,
            torch.arange(10),
            torch.randn(10),
            torch.arange(8),
            torch.tensor([0, 3, 8]),
            torch.arange(8),
            5,
        )
        output.sum().backward()
        select.assert_called()
        assert model.transformer[0].qkv.weight.grad is not None
