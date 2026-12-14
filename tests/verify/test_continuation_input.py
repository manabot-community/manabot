"""The actual policy input separates native pending choices and survives storage."""

from dataclasses import replace
from hashlib import sha256
import json
from pathlib import Path

from pydantic import BaseModel, JsonValue, TypeAdapter
import pytest
import torch

from manabot.backends.torch.checkpoint import load_policy, save_policy
from manabot.policy.rows import PolicySpace
from manabot.semantic.decision_contract import SemanticDecisionContract
from manabot.semantic.learning import TOKEN_KINDS
from manabot.semantic.text_observation import render_decision
from manabot.verify.text_observation import native_fixtures, target_payment_branches
import managym
from managym._managym import _policy_input
from managym.decision_capture import DecisionInput
from tests.fixtures.scene_nodes import (
    answer,
    columns,
    enable_messages,
    offer_edges,
    seeded_policy,
)
from tests.fixtures.trigger_order import ordering_root


@pytest.fixture
def agent():
    with torch.random.fork_rng(devices=[]):
        torch.manual_seed(37)
        policy = seeded_policy()
        enable_messages(policy)
    return policy


def test_native_continuations_separate_policy_inputs_and_model_outputs(agent) -> None:
    branches = target_payment_branches()
    observations = [
        env.observation_for_player(env.current_agent_index()) for env in branches
    ]
    left, right = (json.loads(obs.toJSON()) for obs in observations)
    assert left.keys() == right.keys()
    assert [key for key in left if left[key] != right[key]] == ["stack_objects"]
    graphs = [_policy_input(env) for env in branches]
    targets = []
    for graph in graphs:
        [target] = [e.target for e in graph.edges if answer(e, "target")]
        targets.append(columns(graph, target)["viewer_controls"])
    assert sorted(targets) == [0, 1]
    (scores_a, value_a), (scores_b, value_b) = agent.forward_many(
        agent.prepare_many(graphs)
    )
    assert not torch.equal(scores_a, scores_b)
    assert not torch.equal(value_a, value_b)
    (value_a - value_b).backward()
    assert any(
        block.forward_message.weight.grad is not None
        and block.forward_message.weight.grad.abs().sum() > 0
        for block in agent.blocks
    )


def test_native_fixture_mana_outputs_and_other_viewer_safety() -> None:
    for name, env in native_fixtures().items():
        actor = env.current_agent_index()
        assert actor is not None
        for viewer in (actor, 1 - actor):
            observation = env.observation_for_player(viewer)
            offers = offer_edges(_policy_input(env, viewer=viewer))
            assert len(offers) == len(observation.action_space.actions)
            if name == "mana_color" and viewer == actor:
                outputs = [
                    output
                    for frame in observation.continuation
                    for output in frame.mana_outputs
                ]
                assert len(outputs) == 5
                assert {tuple(output.mana) for output in outputs} == {
                    tuple(int(index == color) for index in range(6))
                    for color in range(5)
                }
                assert all(not any(output.lesson) for output in outputs)
                assert [
                    [v for k, v in e.literal if k == TOKEN_KINDS["integer"]]
                    for e in offers
                ] == [list(output.mana) for output in outputs]
            if viewer != actor:
                assert all(frame.kind <= 3 for frame in observation.continuation)
    left, right = target_payment_branches()
    viewer = 1 - left.current_agent_index()
    for env in (left, right):
        [frame] = env.observation_for_player(viewer).continuation
        assert frame.kind == 1  # The public spell, without its private payment frame.
        assert len(frame.targets) == 1
    assert (
        left.observation_for_player(viewer).continuation[0].targets[0].reference.object
        != right.observation_for_player(viewer)
        .continuation[0]
        .targets[0]
        .reference.object
    )


def test_restored_policy_scores_pending_payment_on_both_branches(
    tmp_path: Path,
    agent,
) -> None:
    space = agent.observation_space
    path = tmp_path / "pending.safetensors"
    save_policy(agent, space, path, player_configs=None)
    restored, restored_space = load_policy(path)
    assert space == restored_space
    for env in target_payment_branches():
        graph = _policy_input(env)
        torch.testing.assert_close(
            restored(restored.prepare(graph)), agent(agent.prepare(graph))
        )


def test_stack_targets_remain_distinct_after_the_same_committed_cost() -> None:
    branches = target_payment_branches()
    for env in branches:
        contract = SemanticDecisionContract.from_env(env)
        contract.apply(env, contract.frame.find_verb("select_card")["id"])
    observations = [
        env.observation_for_player(env.current_agent_index()) for env in branches
    ]
    assert all(
        any(frame.kind == 1 for frame in obs.continuation) for obs in observations
    )
    space = PolicySpace()
    left, right = [space.encode(env).tables() for env in branches]
    assert left["edges"] != right["edges"]


class EligibilityEvidence(BaseModel):
    legal: bool
    capture: dict[str, JsonValue]


def _eligibility_evidence() -> list[EligibilityEvidence]:
    """Native directed captures; no invented continuation or reconstructed legality."""
    path = (
        Path(__file__).parents[1]
        / "fixtures/resolution-eligibility-captures-v4-w15.json"
    )
    return TypeAdapter(list[EligibilityEvidence]).validate_json(path.read_text())


def test_retained_eligibility_renders_as_text() -> None:
    texts: list[str] = []
    for record in _eligibility_evidence():
        capture_json = json.dumps(record.capture)
        text = render_decision(capture_json).text
        assert f"Legal when resolution began: {'yes' if record.legal else 'no'}" in text
        texts.append(text)
    assert texts[0] != texts[1] and texts[2] != texts[3]


def test_historical_capture_eligibility_is_unknown_and_invalid_facts_fail_closed() -> (
    None
):
    record = _eligibility_evidence()[1]
    payload = record.capture
    payload["capture_version"] = 3
    frames = payload["frames"]
    assert isinstance(frames, list)
    for frame in frames:
        assert isinstance(frame, dict) and isinstance(frame["targets"], list)
        for target in frame["targets"]:
            assert isinstance(target, dict)
            del target["legal_at_resolution_start"]
    del payload["digest"]
    payload["digest"] = sha256(
        json.dumps(
            payload, sort_keys=True, ensure_ascii=False, separators=(",", ":")
        ).encode()
    ).hexdigest()
    capture = DecisionInput.model_validate_json(json.dumps(payload))
    assert all(
        t.legal_at_resolution_start is None for f in capture.frames for t in f.targets
    )
    assert (
        "Legal when resolution began: unknown"
        in render_decision(json.dumps(payload)).text
    )
    for bad in (0, "true", [], {}):
        fresh = _eligibility_evidence()[0].capture
        fresh["frames"][1]["targets"][0]["legal_at_resolution_start"] = bad
        with pytest.raises(ValueError):
            DecisionInput.model_validate_json(json.dumps(fresh))
    fresh = _eligibility_evidence()[0].capture
    fresh["capture_version"] = 3
    with pytest.raises(ValueError, match="capture v3"):
        DecisionInput.model_validate_json(json.dumps(fresh))
    fresh = _eligibility_evidence()[0].capture
    fresh["frames"][0]["targets"][0]["legal_at_resolution_start"] = True
    with pytest.raises(ValueError, match="frame relationship"):
        DecisionInput.model_validate_json(json.dumps(fresh))


@torch.no_grad()
def test_trigger_scores_follow_occurrences_through_offer_reordering(agent) -> None:
    env, _ = ordering_root()
    prepared = agent.prepare(_policy_input(env))
    logits, value = agent(prepared)
    assert len(logits) == 2 and logits[0] != logits[1]
    reordered = replace(
        prepared,
        offer_edges=prepared.offer_edges.flip(0),
        actions=prepared.actions[::-1],
    )
    torch.testing.assert_close(agent(reordered), (logits.flip(0), value))


def test_retained_capture_schema_cannot_admit_current_name_references() -> None:
    payload = _eligibility_evidence()[0].capture
    payload["observation"]["viewer_state"]["action_space"]["actions"][0].update(
        name_index=0, name_definition=0
    )
    with pytest.raises(ValueError):
        DecisionInput.model_validate_json(json.dumps(payload))
    fresh = _eligibility_evidence()[0].capture
    fresh["capture_version"] = 5
    with pytest.raises(ValueError, match="noncanonical semantic observation"):
        DecisionInput.model_validate_json(json.dumps(fresh))


def test_exported_observation_round_trips_continuation() -> None:
    for env in target_payment_branches():
        actor = env.current_agent_index()
        assert actor is not None
        observation = env.observation_for_player(actor)
        assert observation.continuation
        exported = managym.Observation.from_json(
            observation.toJSON(), continuation_json=observation.continuation_json()
        )
        assert exported.toJSON() == observation.toJSON()
        assert exported.continuation_json() == observation.continuation_json()
        frames = json.loads(observation.continuation_json())
        frames[0]["kind"] = 99
        with pytest.raises(ValueError, match="continuation"):
            managym.Observation.from_json(
                observation.toJSON(), continuation_json=json.dumps(frames)
            )
