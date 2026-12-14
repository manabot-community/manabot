"""Elemental combat setup through live rules, belief and learning readers."""

from copy import deepcopy
import json

import pytest

from manabot.backends.torch.policy import Policy
from manabot.belief.tracker import BeliefTracker
from manabot.policy.rows import PackedInputs
from manabot.semantic.learning import BoundSemanticPack, ContentPackBindingError
from manabot.verify.text_observation import keep_opening_hands
import managym
from managym._managym import _policy_input
from managym.decision import Command, DecisionFrame, SemanticTransition
from managym.experience_projection import describe_actions

PACK = "elemental-combat-v1"


def _engine() -> tuple[managym.Env, managym.Observation]:
    engine = managym.Env(seed=161, skip_trivial=False)
    obs, _ = engine.reset(
        [
            managym.authored_deck_setup(PACK, key)
            for key in ("elemental_right", "elemental_left")
        ]
    )
    obs = keep_opening_hands(engine, obs)
    for _ in range(20):
        if int(obs.turn.step) == 3:
            break
        action = next(
            a for a in describe_actions(obs) if a["type"] == "PRIORITY_PASS_PRIORITY"
        )
        obs, *_ = engine.step(action["index"])
    else:
        pytest.fail("main phase was not reached")
    for player in (0, 1):
        engine.scenario_clear_hand(player)
    engine.scenario_force_card_in_hand(0, "Shared Roots")
    engine.scenario_force_card_in_hand(1, "Lightning Strike")
    for name in ("Forest", "Forest"):
        engine.scenario_force_battlefield(0, name, True)
    return engine, engine.scenario_refresh()


def test_search_reaches_belief_and_public_history_consumers() -> None:
    engine, obs = _engine()
    pack = BoundSemanticPack.from_env(engine)
    assert pack.schema.raw["schema_version"] == 10
    assert len(pack.definition_row_by_card_def_id) == managym.CARD_DEFINITION_COUNT
    wrong = deepcopy(engine.content_pack_manifest())
    wrong["content_digest"] = "0" * 64
    with pytest.raises(ContentPackBindingError):
        BoundSemanticPack.bind(wrong)
    cast = next(
        a for a in describe_actions(obs) if a["description"] == "Cast Shared Roots"
    )
    obs, *_ = engine.step(cast["index"])
    for _ in range(10):
        if any(a["type"] == "SELECT_CARD" for a in describe_actions(obs)):
            break
        action = next(
            a for a in describe_actions(obs) if a["type"] == "PRIORITY_PASS_PRIORITY"
        )
        obs, *_ = engine.step(action["index"])
    else:
        pytest.fail("search was not offered")
    viewer = int(obs.agent.player_index)
    assert viewer == 0
    tracker = BeliefTracker.from_engine(
        engine, viewer=viewer, likelihood=None, epsilon=0.0
    )
    frame = DecisionFrame.from_json(engine.semantic_decision_frame_json())
    root = engine.state_digest()
    command = Command("elemental-search", frame.revision, int(frame.offers[0]["id"]))
    result = SemanticTransition.from_json(
        engine.execute_semantic_command_json(command.to_json())
    )
    tracker.observe(engine, acting=viewer, transition=result)
    assert tracker.stats.updates == 1
    assert tracker.posterior.normalization_error < 1e-12
    assert engine.state_digest() != root
    history = json.loads(engine.observation_for_player(viewer).toJSON())[
        "policy_history"
    ]
    assert history
    graph = _policy_input(engine, viewer=viewer)
    sibling = engine.clone_env()
    sibling.determinize(16101, perspective=viewer)
    assert (
        json.loads(sibling.observation_for_player(viewer).toJSON())["policy_history"]
        == history
    )
    assert (
        PackedInputs.from_inputs(
            [_policy_input(sibling, viewer=viewer)]
        ).handle.tables()
        == PackedInputs.from_inputs([graph]).handle.tables()
    )

    agent = Policy(16, 2, depth=1)
    logits, value = agent(agent.prepare(_policy_input(engine)))
    assert logits.shape == (engine.action_count(),)
    assert logits.isfinite().all() and value.isfinite().all()
    value.sum().backward()
    assert (
        agent.words.weight.grad is not None and agent.words.weight.grad.abs().sum() > 0
    )
