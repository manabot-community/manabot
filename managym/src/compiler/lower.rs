use std::{any::Any, sync::Arc};

use super::CompiledFace;
use crate::{
    cards::ContentError,
    state::{
        ability::{Effect, ObjectSelector},
        card::{ObjectDefinition, PrintedCharacteristics, StaticAbility},
        walk::{Visitor, Walk},
    },
};

/// Ward, vanishing and fading supply their triggers once, in printed order.
pub(crate) fn lower(definition: &mut ObjectDefinition) -> Result<CompiledFace, ContentError> {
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
    analyze_face(&definition.printed)
}

#[derive(Default)]
struct Analysis {
    runtime_op: Option<&'static str>,
    accesses_outside_game: bool,
}

impl Visitor for Analysis {
    fn node(&mut self, node: &dyn Any) {
        if let Some(effect) = node.downcast_ref::<Effect>() {
            match effect {
                // compatibility: move to RuntimeOp in Phase 5
                Effect::BindColor { .. } => self.runtime_op = Some("BindColor"),
                Effect::RestoreController(_) => self.runtime_op = Some("RestoreController"),
                Effect::EnterRoom { .. } => self.runtime_op = Some("EnterRoom"),
                Effect::ChooseRingBearer { .. } => self.runtime_op = Some("ChooseRingBearer"),
                Effect::Enlist => self.runtime_op = Some("Enlist"),
                Effect::Learn => self.accesses_outside_game = true,
                _ => {}
            }
        } else if let Some(ObjectSelector::OutsideGame) = node.downcast_ref() {
            self.accesses_outside_game = true;
        }
    }
}

pub(crate) fn analyze_face(face: &PrintedCharacteristics) -> Result<CompiledFace, ContentError> {
    let mut analysis = Analysis::default();
    face.walk(&mut analysis);
    if let Some(op) = analysis.runtime_op {
        return Err(ContentError(format!(
            "{} contains runtime-only Effect::{op}",
            face.name
        )));
    }
    Ok(CompiledFace {
        as_cast: face.as_cast_condition().map(Box::new),
        #[cfg(any(feature = "python", test))]
        accesses_outside_game: analysis.accesses_outside_game,
    })
}

#[test]
fn runtime_ops_in_nested_triggers_fail_registration() {
    use crate::state::{ability::TriggeredAbility, dungeon::DungeonId, game_object::PlayerId};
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
        assert!(lower(&mut definition)
            .err()
            .unwrap()
            .0
            .starts_with("Test contains runtime-only Effect::"));
    }
}
