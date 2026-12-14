"""Focused test fixtures for belief contracts; production demos use managym."""

from manabot.belief.encoding import (
    HAND_ZONE_ID,
    LIBRARY_ZONE_ID,
    OPPONENT_OWNER_ROLE_ID,
    BeliefEncodingSchema,
    BeliefRow,
)
from manabot.belief.state import ViewerHistory
from managym.decision import SEMANTIC_DECISION_VERSION, Observation
from managym.possible_worlds import PossibleWorldSpace


def fixture_history() -> ViewerHistory:
    return ViewerHistory.from_observation(
        Observation(
            schema_version=SEMANTIC_DECISION_VERSION,
            revision=17,
            viewer=0,
            viewer_state_hash="retained-viewer-state-17",
            viewer_state={},
            events=("opening-priority",),
            decision=None,
        )
    )


def fixture_space(history: ViewerHistory | None = None) -> PossibleWorldSpace:
    history = history or fixture_history()
    return PossibleWorldSpace.from_fixture(
        viewer=history.viewer,
        source_revision=history.current_revision,
        source_viewer_state_hash=history.current_viewer_state_hash,
        pool={"Counterspell": 2, "Lightning Bolt": 2, "Mountain": 1},
        hands=(
            ({"Counterspell": 2}, 1),
            ({"Counterspell": 1, "Lightning Bolt": 1}, 4),
            ({"Counterspell": 1, "Mountain": 1}, 2),
            ({"Lightning Bolt": 2}, 1),
            ({"Lightning Bolt": 1, "Mountain": 1}, 2),
        ),
    )


def fixture_schema(space: PossibleWorldSpace) -> BeliefEncodingSchema:
    card_ids = {name: index for index, (name, _) in enumerate(space.pool)}
    return BeliefEncodingSchema(
        schema_identity="manabot.belief-tensor/test-v1",
        world_schema_identity=space.world_schema_identity,
        content_manifest_identity=space.content_manifest_identity,
        rows=tuple(
            sorted(
                BeliefRow(
                    owner_role_id=OPPONENT_OWNER_ROLE_ID,
                    hidden_zone_id=zone_id,
                    card_def_id=card_ids[name],
                    card_name=name,
                )
                for name, _ in space.pool
                for zone_id in (LIBRARY_ZONE_ID, HAND_ZONE_ID)
            )
        ),
        count_buckets=3,
    )
