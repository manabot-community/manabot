//! Complete continuous-effect payloads and exact memberships.
//!
//! This is a viewer projection of public effects (resolved records and static
//! player protection), not a second rules store. Equal complete payloads share
//! storage; every original entry retains an ordered membership, including
//! duplicates. No timestamps are coalesced.

use serde::{Deserialize, Serialize};

use crate::{
    agent::observation::ContinuousEffectData,
    flow::game::Game,
    state::{
        effect::{Affected, EffectDuration},
        game_object::{ObjectId, PlayerId},
        zone::ZoneType,
    },
};

/// A current public join plus its exact rules identity. Players have no incarnation.
/// Source joins follow a cast only through its recorded announcement origin.
/// Private physical-card storage indexes never enter this public projection.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "python", pyo3::pyclass(get_all, frozen))]
#[serde(deny_unknown_fields)]
pub struct EffectObject {
    pub object_id: Option<i32>,
    pub incarnation: Option<u32>,
}

impl EffectObject {
    fn object(game: &Game, object: ObjectId) -> Self {
        Self {
            object_id: game
                .lookup_current_permanent(object)
                .ok()
                .map(|id| {
                    game.state.permanents[id]
                        .as_ref()
                        .expect("current permanent")
                        .id
                        .0 as i32
                })
                .or_else(|| game.spell_on_stack(object).map(|spell| spell.id.0 as i32))
                .or_else(|| {
                    (matches!(
                        game.state.zones.zone_of(object),
                        Some(ZoneType::Graveyard | ZoneType::Exile)
                    ) && [PlayerId(0), PlayerId(1)]
                        .into_iter()
                        .all(|viewer| !game.hides_face_down_exile(object, viewer)))
                    .then(|| game.state[object].id.0 as i32)
                }),
            incarnation: Some(
                game.object_event_ref(object)
                    .map_or(object.generation(), |event| event.incarnation),
            ),
        }
    }

    fn source(game: &Game, object: ObjectId, duration: EffectDuration) -> Option<Self> {
        let source = Self::object(game, object);
        if duration != EffectDuration::UntilSourceCastFromExile || source.object_id.is_some() {
            return Some(source);
        }

        let spell = pending_exile_cast(game, object)?;
        let reference = game.object_event_ref(spell)?;
        Some(Self {
            object_id: Some(reference.entity.0 as i32),
            incarnation: Some(reference.incarnation),
        })
    }

    fn player(game: &Game, player: PlayerId) -> Self {
        Self {
            object_id: Some(game.state.players[player.0].id.0 as i32),
            incarnation: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "python", pyo3::pyclass(get_all, frozen))]
#[serde(deny_unknown_fields)]
pub struct EffectMembership {
    pub target: EffectObject,
    /// Original position in EffectRecords, allowing exact ordered expansion.
    /// Static player protection continues the numbering after the records.
    pub order: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SharedEffectData {
    pub effect: ContinuousEffectData,
    pub controller_id: i32,
    pub source: Option<EffectObject>,
    pub members: Vec<EffectMembership>,
}

/// CR 601.2a, i: the exiled appearance is gone during payment, but its
/// grant lasts until this exact announcement becomes a cast.
pub(crate) fn pending_exile_cast(game: &Game, source: ObjectId) -> Option<ObjectId> {
    let (spell, cast) = game.pending_spell_cast()?;
    let origin = cast.origin?;
    (origin.object == source && origin.zone == Some(ZoneType::Exile)).then_some(spell)
}

/// Both viewers may see every effect on a public permanent/player.
/// Source-dependent expiry is derived from the native ObjectId, never a name.
pub fn project(game: &Game) -> Vec<SharedEffectData> {
    let mut shared: Vec<SharedEffectData> = Vec::new();
    let statics: Vec<_> = [PlayerId(0), PlayerId(1)]
        .into_iter()
        .flat_map(|player| game.static_player_protections(player))
        .collect();
    for (order, record) in game.state.effects.iter().chain(&statics).enumerate() {
        let mut effect = ContinuousEffectData::new(record);
        effect.name_chosen_source(game, record);
        let controller_id = game.state.players[record.controller.0].id.0 as i32;
        let source = record
            .source_object
            .and_then(|object| EffectObject::source(game, object, record.duration));
        let target = match record.affected {
            Affected::Player(player)
            | Affected::NextSpell(player)
            | Affected::NextSpellOfType(player, _) => EffectObject::player(game, player),
            Affected::Object(object) => EffectObject::object(game, object),
        };
        let membership = EffectMembership { target, order };
        if let Some(payload) = shared.iter_mut().find(|payload| {
            payload.effect == effect
                && payload.controller_id == controller_id
                && payload.source == source
        }) {
            payload.members.push(membership);
        } else {
            shared.push(SharedEffectData {
                effect,
                controller_id,
                source,
                members: vec![membership],
            });
        }
    }
    shared
}
