"""Score a batch of policy graphs with shared program encodings.

Nodes attend within their own game. At every depth, committed and offered
edges exchange messages conditioned on their binding. The actor scores the
offered edges and the critic reads the board, viewer, and turn.
"""

from collections.abc import Callable, Sequence
from contextlib import nullcontext
from dataclasses import asdict, fields
from functools import cache
from math import sqrt
from typing import NamedTuple, Self, overload

import numpy as np
import torch
from torch import Tensor, nn
from torch.fx.experimental.dynamic_spec import (
    STATIC,
    ObjectSpec,
    SeqSpec,
    ShapesSpec,
    ShapeVar,
    TensorSpec,
)
from torch.nn import functional as F

from manabot.backends.torch.arrays import from_numpy, on_device, to_numpy
from manabot.backends.torch.compile import compilation_allowed, run_compiled_forward
from manabot.backends.torch.packed_gru import packed_gru
from manabot.backends.torch.precision import forward_precision
from manabot.backends.torch.rl import expected_outcome, outcome_probabilities
from manabot.infra.profiler import Profiler
from manabot.policy.config import Backbone, Encoder, PolicyConfig
from manabot.policy.input import (
    CardBatch,
    InputBatch,
    InputGraph,
    JaggedPrograms,
    PolicyInput,
    ProgramTable,
    pack_nodes,
    prepare,
    prepare_card_batch,
    prepare_rows,
    program_vocabulary,
)
from manabot.policy.prepare import Prepared
from manabot.policy.readings import input_width
from manabot.policy.rows import PolicyRow, PolicyRows, PolicySpace
from manabot.policy.value_head import SCALAR_VALUE_HEAD, ValueHeadConfig
from manabot.sim.registration import EvalPrecision
from managym._managym import _PolicyInput

__all__ = ["Policy"]


# Specs key compiled handles by identity. Specialize only the sequence-count
# branch in attend_packed, keeping all other packed lengths independent.
@cache
def _program_shapes_spec(*, single: bool) -> ShapesSpec:
    words = TensorSpec([ShapeVar("words", min=1)])
    gather = TensorSpec([ShapeVar("gather", min=1)])
    return ShapesSpec(
        {
            "words": words,
            "numbers": words,
            "gather": gather,
            "positions": gather,
            "offsets": TensorSpec([2 if single else ShapeVar("offsets", min=3)]),
            "max_length": ShapeVar("max_length", min=1),
        }
    )


@cache
def _board_shapes_spec(num_kinds: int, *, single: bool | None) -> ShapesSpec:
    assumptions = []
    if single is None:
        # Depth-zero boards never read offsets, so no relation can bind them.
        offsets = ShapeVar("offsets", min=2)
        batch = ShapeVar("batch", min=1)
    elif single:
        offsets, batch = 2, 1
    else:
        # Attention reads offsets before the readout binds the batch size.
        offsets = ShapeVar("offsets", min=3)
        batch = ShapeVar("batch", min=2)
        assumptions = [offsets == batch + 1]

    nodes = TensorSpec([ShapeVar("nodes", min=1)])
    text = TensorSpec([ShapeVar("text")])
    edges = TensorSpec([ShapeVar("edges")])
    # Even an empty column matrix shares its row count with its destinations.
    rows = [ShapeVar(f"kind_{k}") for k in range(num_kinds)]
    graph = ObjectSpec(
        {
            "node_text": text,
            "text_node": text,
            "node_kind": nodes,
            "node_count": nodes,
            "node_card": nodes,
            "node_games": nodes,
            "value_nodes": SeqSpec([TensorSpec([r]) for r in rows]),
            "node_values": SeqSpec([TensorSpec([r, STATIC]) for r in rows]),
            "edge_source": edges,
            "edge_target": edges,
            "edge_span": edges,
            "edge_label": edges,
            "edge_literal": edges,
            "edge_kind": edges,
            "edge_slot": edges,
            "edge_offered": edges,
            "offer_edges": TensorSpec([ShapeVar("offers")]),
            "node_offsets": TensorSpec([offsets]),
            "viewer_players": TensorSpec([batch]),
            "turns": TensorSpec([batch]),
        }
    )
    # Only the MPS path uses host lengths. Unspecified tensors default to static.
    expected = {field.name for field in fields(InputBatch)} - {"node_lengths"}
    if mismatch := expected.symmetric_difference(graph):
        raise ValueError(f"InputBatch shape spec mismatch: {sorted(mismatch)}")
    return ShapesSpec(
        {
            "graph": graph,
            "programs": TensorSpec([ShapeVar("programs", min=1), STATIC]),
            "max_nodes": ShapeVar("max_nodes", min=1),
        },
        assumptions=assumptions,
    )


def layer_init(
    layer: nn.Module, gain: float = 1.0, bias_const: float = 0.0
) -> nn.Module:
    torch.nn.init.orthogonal_(layer.weight, gain)
    if layer.bias is not None:
        torch.nn.init.constant_(layer.bias, bias_const)
    return layer


class ProjectionLayer(nn.Module):
    def __init__(self, input_dim: int, output_dim: int):
        super().__init__()
        self.projection = nn.Sequential(
            layer_init(nn.Linear(input_dim, output_dim)),
            nn.ReLU(),
            layer_init(nn.Linear(output_dim, output_dim)),
        )

    def forward(self, x: torch.Tensor) -> torch.Tensor:
        return self.projection(x)


def forward_inference(
    forward: Callable[[Prepared[torch.Tensor]], tuple[torch.Tensor, torch.Tensor]],
    batch: Prepared[torch.Tensor],
    precision: EvalPrecision,
    device: torch.device,
    profiler: Profiler,
) -> tuple[torch.Tensor, torch.Tensor]:
    """Run a frozen forward on device and leave readback to the caller."""
    with profiler.track("model"), forward_precision(precision, device):
        return forward(batch)


def qk_rms_norm(q: Tensor, k: Tensor, scale: float) -> tuple[Tensor, Tensor]:
    """Normalize features within each head in float32 and scale only queries."""
    q32, k32 = q.float(), k.float()
    q32 = q32 * torch.rsqrt(q32.square().mean(-1, keepdim=True) + 1e-6)
    k32 = k32 * torch.rsqrt(k32.square().mean(-1, keepdim=True) + 1e-6)
    return (q32 * scale).to(q.dtype), k32.to(k.dtype)


def attend_jagged(
    q: torch.Tensor,
    k: torch.Tensor,
    v: torch.Tensor,
    offsets: torch.Tensor,
    max_length: int,
) -> torch.Tensor:
    """Self-attention on consecutive sequences with a host-known length bound."""
    # View each [L,H,d] projection as [B,H,{j},d].
    jagged = (
        torch.nested.nested_tensor_from_jagged(
            part.contiguous(),
            offsets,
            # Player rows keep sequences nonempty. CUDA backward also
            # requires the upper bound to fit in the entire packed batch.
            min_seqlen=1,
            max_seqlen=min(max_length, q.shape[0]),
        ).transpose(1, 2)
        for part in (q, k, v)
    )
    return F.scaled_dot_product_attention(*jagged).transpose(1, 2).values()


class _IndexAdd(torch.autograd.Function):
    """`index_add` that retains only `index` for backward.

    Native `IndexAddBackward0` also keeps the [E,W] float32 source, which its
    unit-alpha gradient never reads.
    """

    @staticmethod
    def forward(ctx, target: Tensor, index: Tensor, source: Tensor) -> Tensor:
        ctx.save_for_backward(index)
        return target.index_add(0, index, source)

    @staticmethod
    def backward(ctx, grad: Tensor) -> tuple[Tensor, None, Tensor]:
        (index,) = ctx.saved_tensors
        return grad, None, grad.index_select(0, index)


def _index_add(target: Tensor, index: Tensor, source: Tensor) -> Tensor:
    # Compiled inference runs without gradients and traces the native op.
    if not torch.is_grad_enabled():
        return target.index_add(0, index, source)
    return _IndexAdd.apply(target, index, source)


class Edges(NamedTuple):
    source: Tensor
    target: Tensor
    binding: Tensor
    forward_weight: Tensor
    reverse_weight: Tensor


class EncodedBoard(NamedTuple):
    nodes: Tensor
    bindings: Tensor


def message_weights(
    destinations: Tensor, senders: Tensor, offered: Tensor, counts: Tensor
) -> Tensor:
    """Normalize each node's incoming messages by edge status and direction."""
    # Two degree entries per receiver keep wide offers from diluting committed
    # messages. A repeated sender contributes its multiplicity to both sums.
    group = 2 * destinations + offered
    weight = counts[senders]
    degree = counts.new_zeros(2 * len(counts)).index_add(0, group, weight)
    return (weight * degree[group].clamp_min(torch.finfo(weight.dtype).tiny).rsqrt())[
        :, None
    ]


def multiplicity_keys(
    q: Tensor, k: Tensor, v: Tensor, log_count: Tensor
) -> tuple[Tensor, Tensor, Tensor]:
    """Add log multiplicity to each key's scaled logit without an SDPA mask."""
    width = q.shape[-1]
    # Fused jagged SDPA takes equal, 8-aligned head widths. With its default
    # scale, the extra dot-product term is exactly log_count.
    padded = (width + 8) // 8 * 8
    extra = padded - width - 1
    ones = torch.full_like(q[..., :1], padded**0.5)
    bias = log_count.to(k.dtype)[:, None, None].expand_as(k[..., :1])
    q = F.pad(torch.cat((q * (padded / width) ** 0.5, ones), dim=-1), (0, extra))
    k = F.pad(torch.cat((k, bias), dim=-1), (0, extra))
    return q, k, F.pad(v, (0, extra + 1))


def attend_packed(
    q: Tensor,
    k: Tensor,
    v: Tensor,
    offsets: Tensor,
    max_length: int,
    mps_lengths: tuple[int, ...],
) -> Tensor:
    """Attend within each sequence in packed [tokens, heads, head width] coordinates."""
    if offsets.shape[0] == 2:
        return (
            F.scaled_dot_product_attention(
                *(part.transpose(0, 1).unsqueeze(0) for part in (q, k, v))
            )
            .squeeze(0)
            .transpose(0, 1)
        )
    if q.device.type == "mps":
        # Jagged SDPA is unavailable on MPS.
        return torch.cat(
            [
                F.scaled_dot_product_attention(
                    a.transpose(0, 1), b.transpose(0, 1), c.transpose(0, 1)
                ).transpose(0, 1)
                for a, b, c in zip(
                    q.split(mps_lengths),
                    k.split(mps_lengths),
                    v.split(mps_lengths),
                    strict=True,
                )
            ]
        )
    return attend_jagged(q, k, v, offsets, max_length)


def apply_rope(q: Tensor, k: Tensor, cos: Tensor, sin: Tensor) -> tuple[Tensor, Tensor]:
    """Rotate split-half pairs in float32, then restore the attention dtype."""

    def rotate(projection: Tensor) -> Tensor:
        first, second = projection.float().chunk(2, dim=-1)
        return torch.cat(
            (first * cos - second * sin, second * cos + first * sin), dim=-1
        ).to(projection.dtype)

    return rotate(q), rotate(k)


def _trunk_norm(config: PolicyConfig) -> nn.Module:
    if config.uses_swiglu:
        return nn.RMSNorm(config.width, eps=1e-5)
    return nn.LayerNorm(config.width)


class SwiGLU(nn.Module):
    def __init__(self, width: int, hidden: int, output_gain: float) -> None:
        super().__init__()
        self.w_gate = layer_init(nn.Linear(width, hidden, bias=False))
        self.w_up = layer_init(nn.Linear(width, hidden, bias=False))
        self.w_down = layer_init(nn.Linear(hidden, width, bias=False), gain=output_gain)

    def forward(self, tokens: Tensor) -> Tensor:
        return self.w_down(F.silu(self.w_gate(tokens)) * self.w_up(tokens))


def _feedforward(config: PolicyConfig, hidden: int, output_gain: float) -> nn.Module:
    width = config.width
    if config.uses_swiglu:
        return SwiGLU(width, hidden, output_gain)
    return nn.Sequential(
        layer_init(nn.Linear(width, hidden)),
        nn.ReLU(),
        layer_init(nn.Linear(hidden, width), gain=output_gain),
    )


class GraphAttention(nn.Module):
    """Attention projections shared by both blocks, with checkpoint keys at block scope."""

    def __init__(self, config: PolicyConfig, output_gain: float) -> None:
        super().__init__()
        width = config.width
        self.heads = config.heads
        self.attention_norm = _trunk_norm(config)
        self.qkv = nn.Linear(width, 3 * width)
        self.output = layer_init(nn.Linear(width, width), gain=output_gain)
        # Match MultiheadAttention's initialization for the packed Q/K/V map.
        nn.init.xavier_uniform_(self.qkv.weight)
        nn.init.zeros_(self.qkv.bias)

    def project_qkv(self, tokens: Tensor) -> tuple[Tensor, Tensor, Tensor]:
        q, k, v = (
            self.qkv(self.attention_norm(tokens))
            .unflatten(-1, (3, self.heads, -1))
            .unbind(1)
        )
        q, k = qk_rms_norm(q, k, 1.3)
        return q, k, v


class ProgramBlock(GraphAttention):
    """Contextualize each program with pre-norm attention and feed-forward layers."""

    def __init__(self, config: PolicyConfig) -> None:
        output_gain = 1 / sqrt(2 * config.program_depth)
        super().__init__(config, output_gain)
        self.mlp_norm = _trunk_norm(config)
        self.mlp = _feedforward(config, config.program_feedforward_dim, output_gain)

    def forward(
        self,
        tokens: Tensor,
        offsets: Tensor,
        max_length: int,
        mps_lengths: tuple[int, ...],
        cos: Tensor,
        sin: Tensor,
    ) -> Tensor:
        q, k, v = self.project_qkv(tokens)
        q, k = apply_rope(q, k, cos, sin)
        attention = attend_packed(q, k, v, offsets, max_length, mps_lengths)
        tokens = tokens + self.output(attention.reshape_as(tokens))
        return tokens + self.mlp(self.mlp_norm(tokens))


class BoardBlock(GraphAttention):
    def __init__(self, config: PolicyConfig) -> None:
        width = config.width
        output_gain = 1 / sqrt(2 * config.depth)
        super().__init__(config, output_gain)
        self.message_norm = _trunk_norm(config)
        self.source = nn.Linear(width, width, bias=False)
        self.target = nn.Linear(width, width, bias=False)
        self.binding = nn.Linear(width, width)
        self.forward_message = nn.Linear(width, width, bias=False)
        self.reverse_message = nn.Linear(width, width, bias=False)
        nn.init.zeros_(self.forward_message.weight)
        nn.init.zeros_(self.reverse_message.weight)
        self.mlp_norm = _trunk_norm(config)
        self.mlp = _feedforward(config, config.feedforward_dim, output_gain)

    def forward(
        self,
        nodes: Tensor,
        edges: Edges,
        offsets: Tensor,
        max_nodes: int,
        mps_lengths: tuple[int, ...],
        log_count: Tensor,
    ) -> Tensor:
        q, k, v = self.project_qkv(nodes)
        head_width = v.shape[-1]
        q, k, v = multiplicity_keys(q, k, v, log_count)
        attention = attend_packed(q, k, v, offsets, max_nodes, mps_lengths)
        nodes = nodes + self.output(attention[..., :head_width].reshape_as(nodes))
        state = self.message_norm(nodes)
        message = F.gelu(
            self.source(state)[edges.source]
            + self.target(state)[edges.target]
            + self.binding(edges.binding)
        )
        incoming = self.forward_message(message) * edges.forward_weight
        outgoing = self.reverse_message(message) * edges.reverse_weight
        nodes = _index_add(nodes, edges.target, incoming.to(nodes.dtype))
        nodes = _index_add(nodes, edges.source, outgoing.to(nodes.dtype))
        return nodes + self.mlp(self.mlp_norm(nodes))


class BoardEncoder(nn.Module):
    """The policy's board and card-program layers, independent of the readout."""

    def __init__(self, config: PolicyConfig, space: PolicySpace | None = None) -> None:
        super().__init__()
        self.config = config
        self._compile_programs = False
        width, heads, depth = config.width, config.heads, config.depth
        encoder, program_depth = config.encoder, config.program_depth
        card_frames = config.card_frames
        self.observation_space = space or PolicySpace(card_frames=card_frames)
        if self.observation_space.card_frames != card_frames:
            raise ValueError(
                "Policy space and encoder have different card frame layouts"
            )
        self.vocabulary = program_vocabulary(card_frames)
        self.words = nn.Embedding(len(self.vocabulary.catalog.words), width)
        self.number = nn.Linear(1, width, bias=False)
        self.gru = (
            None if encoder == "transformer" else nn.GRU(width, width, batch_first=True)
        )
        self.transformer = nn.ModuleList(
            ProgramBlock(self.config)
            for _ in range(program_depth if encoder == "transformer" else 0)
        )
        self.program_norm = (
            _trunk_norm(self.config) if encoder == "transformer" else None
        )
        if self.program_norm is not None:
            head_width = width // heads
            self.register_buffer(
                "rope_frequencies",
                10000.0
                ** (-torch.arange(0, head_width, 2, dtype=torch.float32) / head_width),
                persistent=False,
            )
        self.columns = nn.ModuleList(
            ProjectionLayer(sum(map(input_width, readings)), width)
            for readings in self.vocabulary.columns.values()
        )
        # Zero input denotes an absent text stream, even after training.
        self.printed_norm = nn.LayerNorm(width, bias=False)
        self.text_norm = nn.LayerNorm(width, bias=False)
        self.column_norm = nn.LayerNorm(width)
        self.operand = nn.Linear(1, width, bias=False)
        self.offered = nn.Embedding(2, width)
        self.edge_norm = nn.LayerNorm(width)
        self.blocks = nn.ModuleList(BoardBlock(self.config) for _ in range(depth))
        self.norm = _trunk_norm(self.config)

    def encode_programs(
        self,
        table: ProgramTable[Tensor],
        inference: "CardRulesCache[BoardEncoder] | None" = None,
    ) -> Tensor:
        compiled = inference is not None and inference.compiled
        pooled = self._pool_programs(
            table, self._encode_program_tokens(table, compiled=compiled)
        )
        if table.card_definitions:
            cards = (
                self.encode_card_rules(table.card_definitions, batch=table.card_batch)
                if inference is None
                else inference.encode_card_rules(table.card_definitions)
            )
            pooled = pooled.index_copy(0, table.card_rows, cards.to(pooled.dtype))
        return pooled

    def _encode_program_tokens(
        self, table: ProgramTable[Tensor], *, compiled: bool = False
    ) -> Tensor:
        schedule = table.schedule
        if isinstance(schedule, JaggedPrograms):
            if (
                (compiled or self._compile_programs)
                and table.words.is_cuda
                and torch.is_autocast_enabled("cuda")
                and torch.get_autocast_dtype("cuda") == torch.bfloat16
                and compilation_allowed()
            ):
                return self._run_compiled_program_tokens(table, schedule)
            return self._encode_jagged_program_tokens(
                table.words,
                table.numbers,
                schedule.gather,
                schedule.offsets,
                schedule.positions,
                max(schedule.lengths),
                schedule.lengths if table.words.device.type == "mps" else (),
            )
        numbers = table.numbers.to(self.number.weight.dtype)
        tokens = self.words(table.words) + self.number(numbers.unsqueeze(-1))
        if schedule is None:
            return tokens
        assert self.gru is not None
        hidden, _ = packed_gru(self.gru, tokens[schedule.gather], schedule.sizes)
        return tokens.index_copy(0, schedule.gather, hidden)

    def _encode_jagged_program_tokens(
        self,
        words: Tensor,
        numbers: Tensor,
        gather: Tensor,
        offsets: Tensor,
        positions: Tensor,
        max_length: int,
        mps_lengths: tuple[int, ...] = (),
    ) -> Tensor:
        """Contextualize long programs from tensors and one host length (compilable)."""
        assert self.program_norm is not None
        numbers = numbers.to(self.number.weight.dtype)
        tokens = self.words(words) + self.number(numbers.unsqueeze(-1))
        hidden = tokens[gather]
        angles = positions[:, None].float() * self.rope_frequencies
        cos, sin = angles.cos()[:, None, :], angles.sin()[:, None, :]
        for layer in self.transformer:
            hidden = layer(hidden, offsets, max_length, mps_lengths, cos, sin)
        hidden = self.program_norm(hidden).to(tokens.dtype)
        return tokens.index_copy(0, gather, hidden)

    def _run_compiled_program_tokens(
        self, table: ProgramTable[Tensor], schedule: JaggedPrograms[Tensor]
    ) -> Tensor:
        return run_compiled_forward(
            self,
            BoardEncoder._encode_jagged_program_tokens,
            table.words,
            table.numbers,
            schedule.gather,
            schedule.offsets,
            schedule.positions,
            max(schedule.lengths),
            dynamic_shapes=_program_shapes_spec(single=schedule.offsets.shape[0] == 2),
        )

    @staticmethod
    def _pool_programs(table: ProgramTable[Tensor], states: Tensor) -> Tensor:
        occurrences = states[table.pool_tokens]
        if states.device.type == "mps":
            # MPS uses the same scatter reduction as the rest of the graph.
            rows = torch.arange(len(table.divisor), device=states.device)
            rows = rows.repeat_interleave(
                table.pool_offsets.diff(), output_size=len(occurrences)
            )
            pooled = states.new_zeros((len(table.divisor), states.shape[-1]))
            return pooled.index_add(0, rows, occurrences) / table.divisor[:, None]
        pooled = F.embedding_bag(
            torch.arange(len(occurrences), device=states.device),
            occurrences,
            table.pool_offsets,
            mode="sum",
            include_last_offset=True,
        )
        return pooled / table.divisor[:, None]

    def encode_card_rules(
        self,
        definitions: tuple[int, ...],
        *,
        batch: CardBatch[Tensor] | None = None,
        compiled: bool = False,
    ) -> Tensor:
        """Encode distinct card-rules programs in one batch.

        Changing which cards share a batch can change floating-point rounding.
        """
        if not definitions:
            return self.words.weight.new_zeros((0, self.config.width))
        if batch is None:
            device = self.words.weight.device
            batch = prepare_card_batch(
                definitions,
                self.vocabulary.catalog,
                lambda array: from_numpy(array, device),
                self.config.encoder,
            )
        programs = self._pool_programs(
            batch.programs,
            self._encode_program_tokens(batch.programs, compiled=compiled),
        )
        cards = programs.new_zeros((len(definitions), self.config.width))
        return cards.index_add(0, batch.card_slots, programs[batch.program_rows])

    def _encode_nodes(self, graph: InputGraph[Tensor], programs: Tensor) -> Tensor:
        nodes = self.words(graph.node_kind)
        cards = self.printed_norm(programs[graph.node_card])
        text = nodes.new_zeros(nodes.shape).index_add(
            0, graph.text_node, programs[graph.node_text]
        )
        # Each kind projects only its own columns; attention sees all nodes together.
        # Regrouping changes the row count and CUDA BF16 rounding of each projection.
        column_precision = (
            torch.autocast("cuda", enabled=False)
            if nodes.is_cuda and torch.is_autocast_enabled("cuda")
            else nullcontext()
        )
        with column_precision:
            columns = torch.cat(
                [
                    layer(values)
                    for layer, values in zip(
                        self.columns, graph.node_values, strict=True
                    )
                ]
            )
        return (nodes + cards + self.text_norm(text)).index_add(
            0, torch.cat(graph.value_nodes), self.column_norm(columns).to(nodes.dtype)
        )

    def encode_batch(
        self,
        graph: InputBatch[Tensor],
        programs: Tensor,
        max_nodes: int,
    ) -> EncodedBoard:
        nodes = self._encode_nodes(graph, programs)
        offered = graph.edge_offered.long()
        bindings = self.edge_norm(
            self.words(graph.edge_kind)
            + programs[graph.edge_span]
            + programs[graph.edge_label]
            + programs[graph.edge_literal]
            + self.operand(graph.edge_slot[:, None])
            + self.offered(offered)
        )
        source, target = graph.edge_source, graph.edge_target
        counts = graph.node_count
        edges = Edges(
            source,
            target,
            bindings,
            message_weights(target, source, offered, counts),
            message_weights(source, target, offered, counts),
        )
        log_count = counts.log()
        mps_lengths = graph.node_lengths if nodes.device.type == "mps" else ()
        for block in self.blocks:
            nodes = block(
                nodes, edges, graph.node_offsets, max_nodes, mps_lengths, log_count
            )
        return EncodedBoard(self.norm(nodes), bindings)

    @staticmethod
    def pool_nodes(graph: InputBatch[Tensor], live: Tensor) -> Tensor:
        """Average over occurrences, weighting each node by its multiplicity."""
        count = graph.node_count.float()
        games = graph.viewer_players.shape[0]
        totals = count.new_zeros(games).index_add(0, graph.node_games, count)
        return (
            live.new_zeros((games, live.shape[1])).index_add(
                0, graph.node_games, live * count[:, None]
            )
            / totals[:, None]
        )


class Policy(BoardEncoder):
    @staticmethod
    def normalize_logits(logits: np.ndarray, *, double: bool = False) -> np.ndarray:
        tensor = torch.from_numpy(logits)
        if double:
            tensor = tensor.double()
        return to_numpy(torch.softmax(tensor, dim=-1))

    @classmethod
    def from_config(
        cls, config: PolicyConfig, *, space: PolicySpace | None = None
    ) -> Self:
        """Build the policy with its saved architecture and decision settings."""
        return cls(**asdict(config), space=space)

    def __init__(
        self,
        width: int = 160,
        heads: int | None = None,
        *,
        depth: int = 8,
        encoder: Encoder = PolicyConfig.encoder,
        card_frames: bool = PolicyConfig.card_frames,
        program_depth: int = PolicyConfig.program_depth,
        mlp_mult: int | None = PolicyConfig.mlp_mult,
        backbone: Backbone = PolicyConfig.backbone,
        space: PolicySpace | None = None,
    ) -> None:
        if heads is None:
            head_width = next(d for d in (64, 32, 16, 8, 4, 2, 1) if width % d == 0)
            heads = width // head_width
        config = PolicyConfig(
            width,
            heads,
            depth,
            encoder=encoder,
            card_frames=card_frames,
            program_depth=program_depth,
            mlp_mult=mlp_mult,
            backbone=backbone,
        )
        super().__init__(config, space)
        self.world_binding: dict | None = None
        self.value_semantic = "signed_outcome"
        activation = nn.SiLU if self.config.uses_swiglu else nn.ReLU
        self.score = nn.Sequential(
            layer_init(nn.Linear(4 * width, width)),
            activation(),
            layer_init(nn.Linear(width, 1), gain=0.01),
        )
        self.value_node = layer_init(nn.Linear(width, width))
        self.value_node_activation = activation()
        self._value_head: ValueHeadConfig = SCALAR_VALUE_HEAD
        self.value = self._build_value_mlp(1)

    def _build_value_mlp(self, output_dim: int) -> nn.Sequential:
        width = self.config.width
        activation = nn.SiLU if self.config.uses_swiglu else nn.ReLU
        return nn.Sequential(
            layer_init(nn.Linear(3 * width, width)),
            activation(),
            layer_init(nn.Linear(width, output_dim), gain=0.01),
        )

    def _configure_value_head(self, value_head: ValueHeadConfig) -> None:
        if value_head == self._value_head:
            return
        device = self.words.weight.device
        dtype = self.words.weight.dtype
        self._value_head = value_head
        self.value = self._build_value_mlp(value_head.output_dim).to(
            device=device, dtype=dtype
        )

    def _expected_value(self, values: Tensor) -> Tensor:
        fp32 = values.float()
        if self._value_head.kind == "categorical_wdl":
            return expected_outcome(outcome_probabilities(fp32))
        return fp32[:, 0] if fp32.ndim == 2 else fp32

    @property
    def device_type(self) -> str:
        return self.words.weight.device.type

    @property
    def parameter_count(self) -> int:
        return sum(parameter.numel() for parameter in self.parameters())

    @overload
    def prepare(self, graph: _PolicyInput) -> PolicyInput[Tensor]: ...

    @overload
    def prepare(
        self,
        graph: PolicyRows,
        *,
        inference: bool = False,
        allow_empty_actions: bool = False,
    ) -> Prepared[np.ndarray]: ...

    def prepare(
        self,
        graph: _PolicyInput | PolicyRows,
        *,
        inference: bool = False,
        allow_empty_actions: bool = False,
    ) -> PolicyInput[Tensor] | Prepared[np.ndarray]:
        if isinstance(graph, PolicyRows):
            return prepare_rows(
                graph,
                self.vocabulary,
                encoder=self.config.encoder,
                prepare_cards=not inference,
                allow_empty_actions=allow_empty_actions,
            )
        return self.prepare_many([graph])[0]

    @torch.no_grad()
    def evaluate(self, batch: Prepared[np.ndarray]) -> tuple[np.ndarray, np.ndarray]:
        """Run one admitted input batch without gradients and return host arrays."""
        inputs = on_device(batch, self.words.weight.device)
        logits, values = self.forward_distribution(inputs)
        logits = logits.masked_fill(~inputs.legal, -1e8)
        return to_numpy(logits), to_numpy(self._expected_value(values))

    def check_observation(self, rows: PolicyRows) -> None:
        if not isinstance(rows, PolicyRows):
            raise TypeError("Policy requires native policy rows")
        rows.check_action_support()

    def prepare_admitted(
        self,
        rows: PolicyRows,
    ) -> Prepared[np.ndarray]:
        return prepare_rows(
            rows,
            self.vocabulary,
            encoder=self.config.encoder,
        )

    def open_inference(self) -> "Inference":
        """Cache card rules for fixed weights. Close before changing the policy."""
        return Inference(self)

    def prepare_many(
        self, graphs: Sequence[_PolicyInput | PolicyRow]
    ) -> list[PolicyInput[Tensor]]:
        device = self.words.weight.device
        return prepare(
            graphs,
            self.vocabulary,
            lambda array: from_numpy(array, device),
            encoder=self.config.encoder,
            prepare_cards=torch.is_grad_enabled(),
        )

    def forward(self, graph: PolicyInput[Tensor]) -> tuple[Tensor, Tensor]:
        return self.forward_many([graph])[0]

    def forward_many(
        self, graphs: Sequence[PolicyInput[Tensor]]
    ) -> list[tuple[Tensor, Tensor]]:
        """Evaluate graphs prepared together, with one differentiable program table per update."""
        table = graphs[0].programs
        if any(graph.programs is not table for graph in graphs):
            raise ValueError("Policy minibatch must be prepared together")
        logits, values = self._score_batch(self._pack_inputs(graphs), table)
        return list(
            zip(
                logits.split([len(s.offer_edges) for s in graphs]),
                values.unbind(),
                strict=True,
            )
        )

    def forward_distribution(
        self, obs: Prepared[Tensor], *, inference: "Inference | None" = None
    ) -> tuple[Tensor, Tensor]:
        logits, values = self._score_batch(obs.graph, obs.programs, inference)
        scores = logits.new_zeros(obs.legal.numel()).index_copy(
            0, obs.offer_slots, logits
        )
        return scores.view_as(obs.legal), (
            values[:, None] if values.ndim == 1 else values
        )

    def _forward_distribution_with_board(
        self, obs: Prepared[Tensor]
    ) -> tuple[Tensor, Tensor, EncodedBoard]:
        programs = self.encode_programs(obs.programs, None)
        encoded = self.encode_batch(obs.graph, programs, max(obs.graph.node_lengths))
        logits, values = self._readout(obs.graph, encoded)
        scores = logits.new_zeros(obs.legal.numel()).index_copy(
            0, obs.offer_slots, logits
        )
        return (
            scores.view_as(obs.legal),
            values[:, None] if values.ndim == 1 else values,
            encoded,
        )

    def _score_batch(
        self,
        graph: InputBatch[Tensor],
        table: ProgramTable[Tensor],
        inference: "Inference | None" = None,
    ) -> tuple[Tensor, Tensor]:
        programs = self.encode_programs(table, inference)
        max_nodes = max(graph.node_lengths)
        if (
            inference is not None
            and inference.compiled
            and programs.is_cuda
            and compilation_allowed()
        ):
            return inference.score_board(graph, programs, max_nodes)
        return self._score_board(graph, programs, max_nodes)

    def _score_board(
        self,
        graph: InputBatch[Tensor],
        programs: Tensor,
        max_nodes: int,
    ) -> tuple[Tensor, Tensor]:
        # CUDA traces tensor shapes and packed offsets, never Python row lengths.
        encoded = self.encode_batch(graph, programs, max_nodes)
        return self._readout(graph, encoded)

    def _pack_inputs(self, graphs: Sequence[PolicyInput[Tensor]]) -> InputBatch[Tensor]:
        device = self.words.weight.device
        return pack_nodes(graphs, torch.cat, lambda array: from_numpy(array, device))

    def _readout(
        self, graph: InputBatch[Tensor], encoded: EncodedBoard
    ) -> tuple[Tensor, Tensor]:
        offers = graph.offer_edges
        source = encoded.nodes[graph.edge_source[offers]]
        target = encoded.nodes[graph.edge_target[offers]]
        binding = encoded.bindings[offers]
        logits = self.score(
            torch.cat((source, target, binding, source * binding), dim=1)
        )
        # Apply the nonlinearity per occurrence before multiplying by its
        # equivalence-class size. Both reductions accumulate in fp32.
        live = self.value_node_activation(self.value_node(encoded.nodes)).float()
        pooled = self.pool_nodes(graph, live)
        value_input = torch.cat(
            (
                pooled,
                encoded.nodes[graph.viewer_players],
                encoded.nodes[graph.turns],
            ),
            dim=1,
        )
        # Keep the final MLP in FP32 so BF16 rounding here cannot amplify
        # differences between card-rules batches in the rollout targets.
        with torch.autocast(value_input.device.type, enabled=False):
            value = self.value(value_input)
        return logits.squeeze(-1), (
            value.squeeze(-1) if self._value_head.kind == "scalar" else value
        )


class CardRulesCache[P: BoardEncoder]:
    """Own detached card-rules vectors for one fixed policy, device and precision."""

    def __init__(self, policy: P, *, compiled: bool = False) -> None:
        self.policy = policy
        self.compiled = compiled
        self.card_vectors: dict[int, Tensor] = {}
        self.card_vector_hits = 0
        self.card_vector_misses = 0

    def close(self) -> None:
        self.card_vectors.clear()
        self.card_vector_hits = 0
        self.card_vector_misses = 0

    @torch.no_grad()
    def encode_card_rules(self, definitions: tuple[int, ...]) -> Tensor:
        if not definitions:
            return self.policy.words.weight.new_zeros((0, self.policy.config.width))
        missing = tuple(
            dict.fromkeys(d for d in definitions if d not in self.card_vectors)
        )
        self.card_vector_misses += len(missing)
        self.card_vector_hits += len(definitions) - len(missing)
        if missing:
            encoded = self.policy.encode_card_rules(missing, compiled=self.compiled)
            self.card_vectors.update(zip(missing, encoded.unbind(), strict=True))
        return torch.stack(
            [self.card_vectors[definition] for definition in definitions]
        )


class Inference(CardRulesCache[Policy]):
    def score_board(
        self, graph: InputBatch[Tensor], programs: Tensor, max_nodes: int
    ) -> tuple[Tensor, Tensor]:
        return run_compiled_forward(
            self.policy,
            Policy._score_board,
            graph,
            programs,
            max_nodes,
            dynamic_shapes=_board_shapes_spec(
                len(self.policy.columns),
                single=graph.node_offsets.shape[0] == 2 if self.policy.blocks else None,
            ),
        )

    @torch.no_grad()
    def forward_distribution(self, obs: Prepared[Tensor]) -> tuple[Tensor, Tensor]:
        return self.policy.forward_distribution(obs, inference=self)

    @torch.inference_mode()
    def predict_rows(self, rows: PolicyRows) -> tuple[Tensor, Tensor]:
        """Return masked offer logits and signed values on the policy device."""
        inputs = on_device(
            self.policy.prepare(rows, inference=True), self.policy.words.weight.device
        )
        logits, values = self.forward_distribution(inputs)
        logits = logits.float().masked_fill(~inputs.legal, -torch.inf)
        return logits, self.policy._expected_value(values)

    @torch.inference_mode()
    def evaluate_rows(self, rows: PolicyRows) -> tuple[np.ndarray, np.ndarray]:
        logits, values = self.predict_rows(rows)
        return to_numpy(logits), to_numpy(values)

    @torch.inference_mode()
    def sample_rows(
        self,
        rows: PolicyRows,
        *,
        deterministic: bool,
        temperature: float = 1.0,
        execution_rows: int | None = None,
    ) -> np.ndarray:
        """Bound each forward, then draw once on the policy device for the whole batch."""
        width = execution_rows or len(rows)
        scores = []
        for start in range(0, len(rows), width):
            chunk = rows.select(slice(start, start + width))
            logits, _ = self.predict_rows(chunk)
            scores.append(logits)
        logits = torch.cat(scores) if len(scores) > 1 else scores[0]
        actions = (
            logits.argmax(-1)
            if deterministic
            else torch.multinomial(
                torch.softmax(logits / temperature, dim=-1), 1
            ).squeeze(-1)
        )
        return to_numpy(actions).astype(np.int64)


def fixed_inference(policy: Policy, device: torch.device, precision: str) -> Inference:
    """Open training inference, compiled where CUDA BF16 forwards allow it."""
    compiled = device.type == "cuda" and precision == "bf16" and compilation_allowed()
    return Inference(policy, compiled=compiled)
