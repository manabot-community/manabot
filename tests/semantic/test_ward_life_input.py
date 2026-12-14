"""A printed ward life payment survives catalog binding and viewer capture."""

from manabot.semantic.learning import TOKEN_KINDS
from manabot.semantic.text_observation import capture_text_decision
from manabot.verify.text_observation import priority_root
import managym
from managym._managym import _policy_input
from tests.fixtures.input_nodes import object_in


def test_sire_of_seven_deaths_ward_is_life_in_policy_json_and_text() -> None:
    env = priority_root(("Forest",), ("Sire of Seven Deaths", "Forest"))
    owner = env.current_agent_index()
    assert owner is not None
    catalog = managym.catalog_tokens()
    definition = catalog["registry_names"].index("Sire of Seven Deaths")
    start, end = catalog["definition_offsets"][definition : definition + 2]
    printed = list(
        zip(
            catalog["token_kind"][start:end],
            catalog["token_value"][start:end],
            strict=True,
        )
    )
    for viewer in (owner, 1 - owner):
        obs = env.observation_for_player(viewer)
        permanents = (
            obs.agent_permanents if viewer == owner else obs.opponent_permanents
        )
        sire = next(
            permanent.characteristics
            for permanent in permanents
            if permanent.characteristics.name == "Sire of Seven Deaths"
        )
        # No mana value states this ward; the life price is its own fact.
        assert (sire.ward_cost, sire.ward_life) == (0, 7)
        program = sire.ward_program
        assert program[1] == (TOKEN_KINDS["integer"], 7)
        graph = _policy_input(env, viewer=viewer)
        assert (
            sum(
                node.definition == definition and object_in(node, "permanent")
                for node in graph.nodes
            )
            == 1
        )
        assert any(
            printed[i : i + len(program)] == program for i in range(len(printed))
        )

        # The JSON boundary keeps the price.
        restored = managym.Observation.from_json(obs.toJSON())
        restored_permanents = (
            restored.agent_permanents
            if viewer == owner
            else restored.opponent_permanents
        )
        assert any(
            permanent.characteristics.ward_life == 7
            and permanent.characteristics.ward_program == program
            for permanent in restored_permanents
        )

    assert "ward: pay 7 life" in capture_text_decision(env).text
