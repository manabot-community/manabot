use super::{analyze_face, CatalogQueries, CompiledFace};
use crate::{
    cards::ContentError,
    state::card::{ObjectDefinition, StaticAbility},
};
use std::sync::Arc;

/// Ward, vanishing and fading supply their triggers once, in printed order.
pub(crate) fn lower(
    definition: &mut ObjectDefinition,
    catalog: &mut CatalogQueries,
) -> Result<CompiledFace, ContentError> {
    let triggers: Vec<_> = definition
        .statics
        .iter()
        .flat_map(StaticAbility::keyword_triggers)
        .collect();
    if !triggers.is_empty() {
        Arc::make_mut(&mut definition.printed)
            .abilities
            .extend(triggers);
    }
    analyze_face(&definition.printed, Some(catalog))
}

#[test]
fn runtime_ops_in_nested_triggers_fail_registration() {
    use crate::state::{
        ability::{Effect, ObjectSelector, TriggeredAbility},
        card::PrintedCharacteristics,
        dungeon::DungeonId,
        game_object::PlayerId,
    };
    for effect in [
        Effect::BindColor {
            color: None,
            iterating: true,
        },
        Effect::RestoreController(PlayerId(0)),
        Effect::EnterRoom {
            dungeon: DungeonId::LostMineOfPhandelver,
            room: 0,
        },
        Effect::ChooseRingBearer {
            what: ObjectSelector::This,
        },
        Effect::Enlist,
    ] {
        let mut definition = ObjectDefinition::face(PrintedCharacteristics {
            name: "Test".into(),
            abilities: vec![TriggeredAbility::enters(vec![Effect::ForEachColor {
                effects: vec![effect],
            }])],
            ..Default::default()
        });
        assert!(lower(&mut definition, &mut CatalogQueries::default())
            .err()
            .unwrap()
            .0
            .starts_with("Test contains runtime-only Effect::"));
    }
}
