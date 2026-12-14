"""Replayable native choices for capacity tests and frozen-policy inspection.

Collect model-independent authored-game prefixes, retain seed/action traces and
packed policy inputs, and select public action classes without arbitrary instance IDs.
This corpus contains no strategic labels and never trains a model.
"""

from collections import Counter, defaultdict
from dataclasses import dataclass, fields
from itertools import combinations, zip_longest
import json
from pathlib import Path
import random
import time

import numpy as np

from manabot.policy.rows import PackedInputs, PolicyRow, PolicyRows, PolicySpace
from manabot.sim.matchup import selected_decks
import managym

PACK = "ur-lessons-vs-gw-allies"
KEYWORDS = (
    "flying",
    "reach",
    "haste",
    "flash",
    "vigilance",
    "trample",
    "first_strike",
    "double_strike",
    "deathtouch",
    "lifelink",
    "defender",
    "menace",
    "hexproof",
)


@dataclass(frozen=True)
class Case:
    raw_json: str
    name: str
    seed: int
    swapped: bool
    trace: list[int]
    digest: str
    family: int
    groups: tuple[list[int], list[int]]
    signatures: list[str]
    rows: PolicyRows
    successors: tuple[str, str]

    def receipt(self) -> dict[str, object]:
        return {
            field.name: getattr(self, field.name)
            for field in fields(self)
            if field.name != "rows"
        }


def _keywords(value: managym.Keywords) -> list[bool]:
    return [bool(getattr(value, key)) for key in KEYWORDS]


def _signatures(raw: managym.Observation) -> list[str]:
    """Conservative observable classes; equal copies share probability mass.

    The descriptor is independent of the tensor encoder. Equal descriptors do
    not prove full game-theoretic equivalence; relational distinctions outside
    this descriptor are explicitly outside the search's coverage.
    """
    objects: dict[int, list[object]] = {
        raw.agent.id: ["player", "self"],
        raw.opponent.id: ["player", "opponent"],
    }
    for role, cards, permanents in (
        ("self", raw.agent_cards, raw.agent_permanents),
        ("opponent", raw.opponent_cards, raw.opponent_permanents),
    ):
        for card in cards:
            objects[card.id] = [
                "card",
                role,
                card.registry_key,
                int(card.zone),
                card.characteristics.power,
                card.characteristics.toughness,
                card.is_token,
                card.characteristics.is_ally,
                card.characteristics.is_lesson,
                card.characteristics.ward_cost,
                card.characteristics.kicker_cost,
                _keywords(card.characteristics.keywords),
            ]
        for permanent in permanents:
            objects[permanent.id] = [
                "permanent",
                role,
                permanent.registry_key,
                permanent.tapped,
                permanent.damage,
                permanent.is_summoning_sick,
                permanent.plus1_counters,
                permanent.cant_be_blocked_this_turn,
                permanent.characteristics.power,
                permanent.characteristics.toughness,
                permanent.is_animated,
                permanent.has_exile_link,
                _keywords(permanent.characteristics.keywords),
            ]
            if permanent.object_id is not None:
                objects[permanent.object_id] = objects[permanent.id]
    for item in raw.stack_objects:
        # Spell card ids and stack ids name the same public object.
        descriptor: list[object] = [
            "stack",
            "self" if item.controller_id == raw.agent.id else "opponent",
            int(item.kind),
            item.source_card_registry_key,
            item.ability_index,
            item.chosen_mode,
            item.announced_x,
            item.x,
            item.kicked,
            item.is_copy,
        ]
        objects[item.stack_object_id] = descriptor
        if item.object_id is not None:
            objects[item.object_id] = descriptor
    for card in raw.agent_sideboard:
        owner = "self" if card.owner_id == raw.agent.id else "opponent"
        objects[card.candidate_id] = ["outside", owner, card.registry_key]
    # Unknown references are errors, not labels derived from arbitrary IDs.
    return [
        json.dumps(
            [
                int(action.action_type),
                action.declared,
                action.mode_index,
                action.ability_index,
                [objects[index] for index in action.focus],
            ],
            separators=(",", ":"),
        )
        for action in raw.action_space.actions
    ]


def _write_json(path: Path, value: object) -> None:
    temporary = path.with_suffix(path.suffix + ".tmp")
    temporary.write_text(json.dumps(value, indent=2) + "\n")
    temporary.replace(path)


def _flatten(value: object) -> list[str]:
    if isinstance(value, list):
        return [part for item in value for part in _flatten(item)]
    return [repr(value)]


def _pair(groups: dict[str, list[int]], closest: bool) -> tuple[list[int], list[int]]:
    keys = sorted(groups)
    if not closest:
        return groups[keys[0]], groups[keys[-1]]

    fields = {key: _flatten(json.loads(key)) for key in keys}

    def distance(pair: tuple[str, str]) -> tuple[bool, int]:
        left, right = fields[pair[0]], fields[pair[1]]
        # Prefer the same verb, then the fewest differing public fields.
        # Registry keys are categorical identities, never a numeric distance.
        return left[0] != right[0], sum(a != b for a, b in zip_longest(left, right))

    left, right = min(combinations(keys, 2), key=distance)
    return groups[left], groups[right]


def choice_setup(space: PolicySpace, swapped: bool = False) -> managym.GameSetup:
    settings = space.settings
    return managym.GameSetup(
        [
            managym.authored_deck_setup(PACK, key)
            for key in selected_decks(2 if swapped else 0)
        ],
        mana_payment=(settings.mana_payment,) * 2,
        mana_floats=(settings.mana_floats,) * 2,
    )


def _audit(rows: PolicyRows, raw: managym.Observation, chooser: int | None) -> None:
    """Check the chooser, the full action metadata and each answer edge binding."""
    (row,) = rows.inputs
    if row.viewer != chooser or raw.agent.id != chooser:
        raise ValueError("policy input and observation must belong to the chooser")
    actions = raw.action_space.actions
    expected = [[int(a.action_type), int(bool(a.declared))] for a in actions]
    if row.action_metadata.tolist() != expected:
        raise ValueError(
            "policy action metadata differs from the complete legal offers"
        )
    slots = row.edges["offered"]
    if sorted(slots[slots >= 0]) != list(range(len(actions))):
        raise ValueError("expected one answer edge per legal offer")
    for endpoint in ("source", "target"):
        indexes = row.edges[endpoint]
        if ((indexes < 0) | (indexes >= row.node_count)).any():
            raise ValueError(f"unresolved policy edge {endpoint}")


def collect_choices(
    out: Path,
    round_index: int,
    deadline: float,
    *,
    space: PolicySpace,
    closest: bool = False,
) -> tuple[list[Case], Counter[str], list[dict[str, object]]]:
    rng = random.Random(50_000 + round_index)
    buckets: dict[int, list[Case]] = defaultdict(list)
    counts: Counter[str] = Counter()
    findings: list[dict[str, object]] = []
    # Eight whole-game prefixes per round; both seats are visited naturally.
    for game in range(8):
        seed = 50_000 + round_index * 8 + game
        swapped = bool(game % 2)
        env = managym.Env(seed=seed)
        raw, _ = env.reset(choice_setup(space, swapped))
        trace: list[int] = []
        for step in range(1200):
            if time.perf_counter() >= deadline:
                break
            actions = raw.action_space.actions
            if not actions or raw.game_over:
                counts["terminal_games"] += 1
                break
            family = int(raw.action_space.action_space_type)
            counts[f"visited_family_{family}"] += 1
            if len(actions) > 1:
                try:
                    signatures = _signatures(raw)
                    groups: dict[str, list[int]] = defaultdict(list)
                    for index, signature in enumerate(signatures):
                        groups[signature].append(index)
                    if len(groups) > 1:
                        rows = space.encode(env)
                        _audit(rows, raw, env.current_agent_index())
                        counts[f"audited_family_{family}"] += 1
                        # Reservoir sampling within each family avoids priority dominance.
                        seen = counts[f"audited_family_{family}"]
                        slot = rng.randrange(seen)
                        if len(buckets[family]) < 6 or slot < 6:
                            selected = _pair(groups, closest)
                            root = env.state_digest()
                            left, right = env.clone_env(), env.clone_env()
                            left.step(selected[0][0])
                            right.step(selected[1][0])
                            if env.state_digest() != root:
                                raise ValueError("clone mutated root")
                            case = Case(
                                raw_json=raw.toJSON(),
                                name=f"{seed}-{step}",
                                seed=seed,
                                swapped=swapped,
                                trace=trace.copy(),
                                digest=root,
                                family=family,
                                groups=selected,
                                signatures=signatures,
                                rows=rows,
                                successors=(left.state_digest(), right.state_digest()),
                            )
                            if len(buckets[family]) < 6:
                                buckets[family].append(case)
                            else:
                                buckets[family][slot] = case
                except Exception as error:
                    finding = {
                        "stage": "native_audit",
                        "seed": seed,
                        "swapped": swapped,
                        "trace": trace.copy(),
                        "family": family,
                        "error": f"{type(error).__name__}: {error}",
                        "raw": raw.toJSON(),
                    }
                    findings.append(finding)
                    # Keep the first 20 detailed errors per round; count every occurrence.
                    counts["native_errors"] += 1
                    if len(findings) > 20:
                        findings.pop()
            # Encourage spell/combat exposure without using an expert or hidden state.
            weights = [4 if int(a.action_type) in {0, 1, 6} else 1 for a in actions]
            index = rng.choices(range(len(actions)), weights=weights, k=1)[0]
            trace.append(index)
            try:
                raw, _, done, truncated, _ = env.step(index)
            except Exception as error:
                findings.append(
                    {
                        "stage": "native_step",
                        "seed": seed,
                        "swapped": swapped,
                        "trace": trace.copy(),
                        "error": f"{type(error).__name__}: {error}",
                    }
                )
                break
            if done or truncated:
                counts["terminal_games"] += int(done)
                break
        else:
            counts["step_capped_games"] += 1
    # Round-robin families so rare decision types get shared-fit slots.
    cases = [
        bucket[index]
        for index in range(6)
        for _, bucket in sorted(buckets.items())
        if index < len(bucket)
    ][:32]
    out.mkdir(parents=True, exist_ok=True)
    _write_json(out / "cases.json", [case.receipt() for case in cases])
    _write_json(out / "native-findings.json", findings)
    np.savez(
        out / "observations.npz",
        **{
            f"{case.name}/{key}": np.frombuffer(data, np.uint8)
            for case in cases
            for key, data in case.rows.tables().items()
        },
    )
    return cases, counts, findings


def reverse_offers(rows: PolicyRows) -> PolicyRows:
    """Reverse legal slots and metadata together, leaving graph traversal unchanged."""
    (row,) = rows.inputs
    edges = row.edges.copy()
    slots = edges["offered"]
    live = slots >= 0
    slots[live] = row.action_count - 1 - slots[live]
    packed = PackedInputs.from_tables(
        rows.tables()
        | {"edges": edges.tobytes(), "actions": row.action_metadata[::-1].tobytes()}
    )
    return PolicyRows((packed.row(0),), rows.action_capacity)


def reverse_nodes(rows: PolicyRows) -> PolicyRows:
    """Relabel the graph, including both roots. Program and value offsets travel with each node."""
    (row,) = rows.inputs
    inputs = row.batch.inputs.copy()
    edges = row.edges.copy()
    last = row.node_count - 1
    for field in ("turn", "holder"):
        inputs[field] = last - inputs[field]
    for field in ("source", "target"):
        edges[field] = last - edges[field]
    packed = PackedInputs.from_tables(
        rows.tables()
        | {
            "scenes": inputs.tobytes(),
            "edges": edges.tobytes(),
            "nodes": row.nodes[::-1].tobytes(),
        }
    )
    return PolicyRows((packed.row(0),), rows.action_capacity)


@dataclass(frozen=True)
class NodeInput:
    kind: tuple[int, int]
    definition: int
    count: float
    values: bytes
    programs: bytes


@dataclass(frozen=True)
class ActionInput:
    source: NodeInput
    target: NodeInput
    features: tuple[int, ...]


def action_inputs(row: PolicyRow) -> list[ActionInput]:
    """Compare answer edges within one decision, ignoring storage and action indexes.

    Programs (including answer literals) are interned by content in this batch.
    Resolve node payloads so equal copies in different slots compare equal.
    """

    def node(index: int) -> NodeInput:
        item = row.nodes[index]
        return NodeInput(
            (int(item["kind"]), int(item["value"])),
            int(item["definition"]),
            float(item["count"]),
            row.batch.values[item["value_start"] : item["value_end"]].tobytes(),
            row.batch.node_programs[
                item["program_start"] : item["program_end"]
            ].tobytes(),
        )

    offers = row.edges[row.edges["offered"] >= 0]
    return [
        ActionInput(
            node(edge["source"]),
            node(edge["target"]),
            tuple(
                int(edge[k])
                for k in (
                    "kind",
                    "value",
                    "slot",
                    "program",
                    "start",
                    "end",
                    "label_kind",
                    "label_value",
                    "literal",
                )
            ),
        )
        for edge in offers[np.argsort(offers["offered"])]
    ]


def input_collisions(row: PolicyRow, signatures: list[str]) -> list[list[int]]:
    """Different public choices receiving identical modeled inputs are findings."""
    groups: dict[ActionInput, list[int]] = defaultdict(list)
    for index, fingerprint in enumerate(action_inputs(row)):
        groups[fingerprint].append(index)
    return [
        group for group in groups.values() if len({signatures[i] for i in group}) > 1
    ]
