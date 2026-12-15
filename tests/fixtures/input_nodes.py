"""Read the native policy input columns in directed game positions."""

from collections.abc import Sequence
from dataclasses import dataclass
from typing import Protocol, cast

import numpy as np
import torch
from torch import Tensor, nn

from manabot.backends.torch.policy import Policy
from manabot.policy.input import PolicyInput, ProgramTable
from manabot.policy.rows import PackedInputs, PolicyRows
from manabot.semantic.learning import TOKEN_KINDS
from manabot.verify.modal_spells import choose, pay
from manabot.verify.text_observation import priority_root
import managym
from managym._managym import _policy_input, _PolicyInput
from managym.decision import DecisionFrame
from managym.experience_projection import definition_names

type Word = tuple[int, int]


def board_nodes(
    policy: Policy, graphs: Sequence[PolicyInput[Tensor]], programs: Tensor
) -> tuple[Tensor, ...]:
    """Keep node indices local to each board when comparing edited inputs."""
    batch = policy._pack_inputs(graphs)
    states = policy.encode_batch(batch, programs, max(batch.node_lengths))
    return states.nodes.split(batch.node_lengths)


def tokens_in_program(table: ProgramTable[Tensor], row: int) -> Tensor:
    start, end = table.pool_offsets[row : row + 2].tolist()
    return table.pool_tokens[start:end]


def replace_packed(packed: PackedInputs, **tables: np.ndarray) -> PackedInputs:
    """Rebuild test fixtures with edited native tables."""
    return PackedInputs.from_tables(
        packed.handle.tables()
        | {name: table.tobytes() for name, table in tables.items()}
    )


def reordered_opt_rows(*, card_frames: bool = False) -> PolicyRows:
    """Alternate two native buffers in post-cast, opening order."""
    env = priority_root(("Opt", "Unsummon"), ("Island", "Island", "Hill Giant"))
    opening = PolicyRows.from_input(_policy_input(env, card_frames=card_frames), 64)
    opening_offers = DecisionFrame.from_json(env.semantic_decision_frame_json()).offers
    opt = next(
        offer["id"]
        for offer in opening_offers
        if offer.get("public_commitment") == {"kind": "cast", "card": "Opt"}
    )
    env.step(opt)
    for offer in DecisionFrame.from_json(env.semantic_decision_frame_json()).offers:
        if offer["verb"] == "pay_cost":
            env.step(offer["id"])
            break
    after_cast = PolicyRows.from_input(_policy_input(env, card_frames=card_frames), 64)
    retained = PolicyRows.concatenate((opening, after_cast))
    return retained.select(np.tile([1, 0], 8))


class Span(Protocol):
    text: int
    start: int
    end: int


class Edge(Protocol):
    kind: Word
    source: int
    target: int
    literal: list[Word]
    span: Span | None
    label: Word | None
    slot: int

    @property
    def offered(self) -> int | None: ...


class OfferedEdge(Edge, Protocol):
    @property
    def offered(self) -> int: ...


def word(kind: str, name: str) -> Word:
    if kind in ("NodeKind", "EventWord"):
        name = f"Scene::{kind}::{name}"
        kind = "variant"
    return TOKEN_KINDS[kind], managym.catalog_token_value(name)


def relation(edge: Edge, kind: str) -> bool:
    return edge.offered is None and edge.kind == word("variant", f"Edge::{kind}")


def answer(edge: Edge, label: str) -> bool:
    return relation(edge, "Answers") and edge.label == word("field", label)


def about(graph: _PolicyInput) -> int:
    if graph.ask.holder == graph.turn:
        top = [
            edge.target
            for edge in graph.edges
            if edge.source == graph.turn and answer(edge, "target")
        ]
        if top:
            return top[0]
    return graph.ask.holder


def ask_text(graph: _PolicyInput) -> list[Word]:
    span = graph.ask.span
    return graph.nodes[graph.ask.holder].programs[span.text][span.start : span.end]


def ask_terms(graph: _PolicyInput) -> list[Word]:
    return ask_text(graph)[1:]


def offer_edges(graph: _PolicyInput) -> list[OfferedEdge]:
    offers = [
        cast(OfferedEdge, edge) for edge in graph.edges if edge.offered is not None
    ]
    assert [edge.offered for edge in offers] == list(range(len(offers)))
    return offers


def focused_target(edge: Edge) -> int:
    assert edge.target != edge.source
    return edge.target


def amount_on(edge: Edge) -> int | None:
    return next(
        (value for kind, value in edge.literal if kind == TOKEN_KINDS["integer"]), None
    )


@dataclass(frozen=True)
class LiteralPart:
    word: Word | None
    text: list[Word]


BARE_TERMS = {word("variant", name) for name in ("Action::Decline", "Effect::Tap")} | {
    word("field", name)
    for name in ("counters_on_decline", "once_each_turn", "revealed")
}


def pile_members(graph: _PolicyInput, offer: Edge) -> list[int]:
    return [
        edge.target
        for edge in graph.edges
        if edge.source == offer.target and answer(edge, "cards")
    ]


def literal_parts(edge: Edge) -> list[LiteralPart]:
    marker = word("field", "answer_term")
    separator = word("field", "next_answer_term")
    terms: list[list[Word]] = [[]]
    for token in edge.literal:
        if token == separator:
            terms.append([])
        else:
            terms[-1].append(token)
    return [
        LiteralPart(term[1], term[2:])
        if term and term[0] == marker
        else LiteralPart(term[0], [])
        if len(term) == 1
        and term[0][0] in (TOKEN_KINDS["field"], TOKEN_KINDS["variant"])
        and term[0] in BARE_TERMS
        else LiteralPart(None, term)
        for term in terms
    ]


class Node(Protocol):
    kind: Word
    values: list[int]


POOL_ZONE = int(managym.ZoneEnum.COMMAND) + 2


def object_in(node: Node, location: str) -> bool:
    if node.kind != word("NodeKind", "Object"):
        return False
    # The native Object columns start with the viewer-safe zone.
    zone = node.values[0]
    if location == "permanent":
        return zone == int(managym.ZoneEnum.BATTLEFIELD) + 1
    if location == "spell":
        return zone == int(managym.ZoneEnum.STACK) + 1
    if location == "pool":
        return zone == POOL_ZONE
    return zone not in (
        POOL_ZONE,
        int(managym.ZoneEnum.BATTLEFIELD) + 1,
        int(managym.ZoneEnum.STACK) + 1,
    )


def known_library(graph: _PolicyInput, seat_row: int) -> dict[int, int]:
    facts = {}
    for row, node in enumerate(graph.nodes):
        if not object_in(node, "card"):
            continue
        data = columns(graph, row)
        if (
            data["zone"] == int(managym.ZoneEnum.LIBRARY) + 1
            and data["viewer_owns"] == (seat_row == 0)
            and data["rank"]
        ):
            assert node.definition is not None and node.count == 1
            assert data["rank"] - 1 not in facts
            facts[data["rank"] - 1] = node.definition
    return facts


def hand_counts(env: managym.Env, graph: _PolicyInput) -> dict[str | None, float]:
    """A viewer's read of opposing hand mass, including unnamed backs."""
    names = definition_names(env)
    counts: dict[str | None, float] = {}
    for i, node in enumerate(graph.nodes):
        if not object_in(node, "card"):
            continue
        fields = columns(graph, i)
        if (
            fields["zone"] == int(managym.ZoneEnum.HAND) + 1
            and not fields["viewer_owns"]
        ):
            name = None if node.definition is None else names[node.definition]
            counts[name] = counts.get(name, 0) + node.count
    return counts


def columns(graph: _PolicyInput, index: int) -> dict[str, int]:
    node = graph.nodes[index]
    schema = dict(graph.columns(graph.card_frames))[node.kind]
    return dict(zip((field[0] for field in schema), node.values, strict=True))


def mana_remaining(graph: _PolicyInput) -> int:
    (balance,) = [
        program
        for index, node in enumerate(graph.nodes)
        if node.kind == word("NodeKind", "Player") and columns(graph, index)["payer"]
        for program in node.programs
        if program[:1] == [word("field", "remaining")]
    ]
    kind, amount = balance[balance.index(word("field", "mana_value")) + 1]
    assert kind == TOKEN_KINDS["integer"]
    return amount


def printing(names: dict[int, str], graph: _PolicyInput, node: int) -> str:
    definition = graph.nodes[node].definition
    assert definition is not None
    return names[definition]


def resolve(env: managym.Env) -> None:
    pay(env)
    for _ in range(2):
        choose(env, "Pass priority")


def dreadknight_graveyard() -> managym.Env:
    knight = "Mosswood Dreadknight"
    env = priority_root(
        ("Lightning Bolt",), (knight, "Mountain", "Forest", "Forest", "Swamp", "Swamp")
    )
    choose(env, "Lightning Bolt")
    choose(env, knight)
    resolve(env)  # Bolt
    resolve(env)  # Dreadknight's death trigger
    return env


def small_policy(card_frames: bool) -> Policy:
    with torch.random.fork_rng(devices=[]):
        torch.manual_seed(609)
        return Policy(16, 2, depth=1, card_frames=card_frames).eval()


def seeded_policy() -> Policy:
    with torch.random.fork_rng(devices=[]):
        torch.manual_seed(609)
        return Policy(32, 4).eval()


def enable_messages(policy: Policy) -> None:
    """Exercise learned edge paths with nonzero weights, without fitting the policy."""
    for block in policy.blocks:
        nn.init.xavier_uniform_(block.forward_message.weight)
        nn.init.xavier_uniform_(block.reverse_message.weight)


def read_priority(
    policy: Policy, position: PolicyInput[Tensor], pending: int
) -> tuple[Tensor, Tensor, Tensor]:
    """Return turn, actor-diff, and critic features; verify head gradients at pending."""
    inputs: list[Tensor] = []
    prompts: list[Tensor] = []
    actor_inputs: list[Tensor] = []
    critic_inputs: list[Tensor] = []

    def capture_input(module: nn.Module, args: tuple[Tensor, ...]) -> None:
        inputs.append(args[0])

    def capture_prompt(
        module: nn.Module, args: tuple[Tensor, ...], output: Tensor
    ) -> None:
        prompts.append(output[position.turn].detach())

    def capture_actor(module: nn.Module, args: tuple[Tensor, ...]) -> None:
        actor_inputs.append(args[0].detach())

    def capture_critic(module: nn.Module, args: tuple[Tensor, ...]) -> None:
        critic_inputs.append(args[0].detach())

    with (
        policy.blocks[0].register_forward_pre_hook(capture_input),
        policy.norm.register_forward_hook(capture_prompt),
        policy.score.register_forward_pre_hook(capture_actor),
        policy.value.register_forward_pre_hook(capture_critic),
    ):
        logits, value = policy(position)
    counter_minus_pass = logits[0] - logits[1]
    for head in (counter_minus_pass, value):
        (gradient,) = torch.autograd.grad(
            head, inputs[0], retain_graph=head is counter_minus_pass
        )
        assert gradient[pending].norm() > 0
    counter, pass_priority = actor_inputs[0]
    return prompts[0], counter - pass_priority, critic_inputs[0]
