//! Complete continuous-effect payloads and exact memberships.
//!
//! This is a viewer projection of public effects (resolved records and static
//! player protection), not a second rules store. Equal complete payloads share
//! storage; every original entry retains an ordered membership, including
//! duplicates. No timestamps are coalesced.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use smallvec::SmallVec;

use crate::{
    agent::observation::ContinuousEffectData,
    flow::game::Game,
    state::{
        effect::{Affected, ContinuousEffect, EffectDuration},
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
                        .all(|viewer| !game.view_for_seat(viewer).hides_exiled_card(object)))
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

pub(super) fn player_effects(
    game: &Game,
    player: PlayerId,
    shared: &[SharedEffectData],
) -> Vec<ContinuousEffectData> {
    let target = EffectObject::player(game, player);
    let native = game.state.effects.iter().len();
    let mut entries = SmallVec::<[(usize, &ContinuousEffectData); 4]>::new();
    for group in shared {
        for member in &group.members {
            if member.target == target {
                entries.push((member.order, &group.effect));
            }
        }
    }
    // Static protections follow native records. Only their presence calls for
    // timestamp ordering, with original record order breaking ties.
    if entries.iter().any(|(order, _)| *order >= native) {
        entries.sort_unstable_by_key(|(order, effect)| (effect.timestamp, *order));
    } else {
        entries.sort_unstable_by_key(|(order, _)| *order);
    }
    entries
        .iter()
        .map(|(_, effect)| (*effect).clone())
        .collect()
}

fn same_payload(a: &ContinuousEffect, b: &ContinuousEffect) -> bool {
    let same_subject = match (a.affected, b.affected) {
        (Affected::Player(_), Affected::Player(_))
        | (Affected::Object(_), Affected::Object(_))
        | (Affected::NextSpell(_), Affected::NextSpell(_)) => true,
        (Affected::NextSpellOfType(_, x), Affected::NextSpellOfType(_, y)) => x == y,
        _ => false,
    };
    same_subject
        && a.source == b.source
        && a.duration == b.duration
        && a.modification == b.modification
}

/// Both viewers may see every effect on a public permanent/player.
/// Source-dependent expiry is derived from the native ObjectId, never a name.
pub fn project(game: &Game) -> Vec<SharedEffectData> {
    let statics: Vec<_> = [PlayerId(0), PlayerId(1)]
        .into_iter()
        .flat_map(|player| game.static_player_protections(player))
        .collect();
    let count = game.state.effects.iter().len() + statics.len();
    let mut shared: Vec<SharedEffectData> = Vec::with_capacity(count);
    // Timestamp is part of equality, but one entry can grant multiple effects.
    // Keep only indices here so both payloads and memberships stay in record order.
    // Small batches cost less to scan than to index.
    let mut by_timestamp =
        (count > 16).then(|| HashMap::<i32, SmallVec<[usize; 2]>>::with_capacity(count));
    // Keep a bounded window of representative records. Repeated grants
    // alternate on Treasure boards, while unrelated effects can all be unique.
    let mut templates = SmallVec::<[(&ContinuousEffect, usize); 4]>::new();
    for (order, record) in game.state.effects.iter().chain(&statics).enumerate() {
        let template = templates
            .iter()
            .find(|(other, _)| same_payload(record, other));
        let effect = if let Some((_, index)) = template {
            let mut effect = shared[*index].effect.clone();
            effect.timestamp = record.timestamp.0 as i32;
            effect
        } else {
            ContinuousEffectData::observed(game, record)
        };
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
        let matches = |payload: &SharedEffectData| {
            payload.effect.timestamp == effect.timestamp
                && payload.effect == effect
                && payload.controller_id == controller_id
                && payload.source == source
        };
        let existing = if let Some(index) = &mut by_timestamp {
            let candidates = index.entry(effect.timestamp).or_default();
            let found = candidates.iter().copied().find(|&i| matches(&shared[i]));
            if found.is_none() {
                candidates.push(shared.len());
            }
            found
        } else {
            shared.iter().position(matches)
        };
        if template.is_none() {
            if templates.len() == templates.inline_size() {
                templates.remove(0);
            }
            templates.push((record, existing.unwrap_or(shared.len())));
        }
        if let Some(index) = existing {
            shared[index].members.push(membership);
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
