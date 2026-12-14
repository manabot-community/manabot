"""Live library search and historical effect-execution captures."""

import json
from pathlib import Path

from pydantic import BaseModel, JsonValue, TypeAdapter

from manabot.semantic.text_observation import render_decision
from manabot.verify.text_observation import priority_root
import managym
from managym._managym import _policy_input
from tests.fixtures.scene_nodes import (
    answer,
    ask_text,
    columns,
    offer_edges,
    seeded_policy,
    word,
)

SELECTION_OBLIGATION = 28


class ExecutionEvidence(BaseModel):
    case: str
    choice: int
    capture: dict[str, JsonValue]


def _evidence() -> list[ExecutionEvidence]:
    return TypeAdapter(list[ExecutionEvidence]).validate_json(
        (Path(__file__).parents[1] / "fixtures/effect-execution-v8.json").read_text()
    )


def test_real_fetch_search_encodes_its_pending_selection_frame() -> None:
    env = priority_root((), ("Fabled Passage", "Mountain"))
    observation = env.scenario_refresh()
    activate = next(
        index
        for index, action in enumerate(observation.action_space.actions)
        if action.action_type == managym.ActionEnum.PRIORITY_ACTIVATE_ABILITY
    )
    observation, *_ = env.step(activate)
    for _ in range(8):
        if any(
            frame.decision == SELECTION_OBLIGATION for frame in observation.continuation
        ):
            break
        passing = next(
            index
            for index, action in enumerate(observation.action_space.actions)
            if action.action_type == managym.ActionEnum.PRIORITY_PASS_PRIORITY
        )
        observation, *_ = env.step(passing)
    else:
        raise AssertionError("fetch search not reached")
    [ability] = observation.stack_objects
    assert ability.kind == managym.StackObjectKindEnum.ACTIVATED_ABILITY
    graph = _policy_input(env)
    [ability_row] = [
        e.target
        for e in graph.edges
        if e.source == graph.ask.holder and answer(e, "ability")
    ]
    assert columns(graph, ability_row)["stack_depth"] == 1
    assert word("variant", "ZoneType::Library") in ask_text(graph)
    offers = offer_edges(graph)
    assert len(offers) == len(observation.action_space.actions)
    assert word("variant", "Action::Decline") in offers[-1].literal
    assert all(
        columns(graph, e.target)["zone"] == int(managym.ZoneEnum.LIBRARY) + 1
        for e in offers[:-1]
    )
    model = seeded_policy()
    logits, value = model(model.prepare(graph))
    assert (
        logits.shape == (len(offers),) and logits.isfinite().all() and value.isfinite()
    )


def test_retained_effect_execution_pairs_render_distinct_text() -> None:
    records = _evidence()
    for start in range(0, len(records), 2):
        texts: list[str] = []
        for record in records[start : start + 2]:
            capture_json = json.dumps(record.capture)
            text = render_decision(capture_json).text
            assert "effect execution:" in text
            assert "effect execution: effect execution:" not in text
            texts.append(text)
        assert texts[0] != texts[1], records[start].case
