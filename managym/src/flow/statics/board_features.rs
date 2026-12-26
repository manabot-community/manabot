//! Cold-board filters for rules checked at every instruction or turn boundary.
//! The catalog face can rule a mechanic out even when another write has
//! invalidated its layered view. Positive matches still go through the layers.

use super::{Game, LayerBoard, LibraryTopAccess};
use crate::{
    cards::content_pack::default_content_pack,
    flow::{
        event::EventKind,
        triggers::{indexed_condition_kinds, EventMask},
    },
    state::{
        ability::{PlayerSelector, TriggeredAbility},
        card::{
            CardType, Keyword, Keywords, PrintedCharacteristics, ReplacementEffect, StaticAbility,
            StaticScope,
        },
        effect::Modification,
        game_object::{Object, PlayerId},
        zone::ZoneType,
    },
};
use strum::EnumCount;

#[derive(Clone, Copy, PartialEq, Eq, EnumCount)]
pub(in crate::flow) enum BoardFeature {
