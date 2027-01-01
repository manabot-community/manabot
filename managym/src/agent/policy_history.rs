//! Bounded public learning projection maintained at the authoritative event append.
//! Observation reads share the immutable suffix: no ledger replay, no permanent
//! slot reconstruction. Native zone moves expire links before recording arrivals.

use crate::{
    flow::{
        event::{DamageTarget, GameEvent},
        game::Game,
    },
    state::{
        game_object::{ObjectId, PlayerId, PublicId, Target},
        zone::ZoneType,
    },
};
use std::{collections::VecDeque, sync::Arc};

pub const HISTORY_LIMIT: usize = 32;
pub type HistoryWindow = Arc<VecDeque<HistoryEvent>>;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum HistoryReference {
    Unavailable,
    Player(PlayerId),
    Card {
        definition: Option<u32>,
        owner: PlayerId,
        zone: Option<ZoneType>,
        context_id: Option<i32>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[repr(u8)]
pub enum HistoryKind {
    Arrival,
    Damage,
    Life,
    Cast,
    Resolved,
    Countered,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct HistoryEvent {
    pub kind: HistoryKind,
    pub amount: i32,
    pub source: HistoryReference,
    pub target: HistoryReference,
}

fn public(zone: ZoneType) -> bool {
    matches!(
        zone,
        ZoneType::Battlefield
            | ZoneType::Stack
            | ZoneType::Graveyard
            | ZoneType::Exile
            | ZoneType::Command
    )
}

fn object_reference(game: &Game, object: ObjectId) -> HistoryReference {
    let Some(zone) = game
        .state
        .zones
        .zone_of(object)
        .filter(|zone| public(*zone))
    else {
        return HistoryReference::Unavailable;
    };
    if game.is_face_down_in_exile(object) {
        return HistoryReference::Unavailable;
    }
    let data = &game.state[object];
    HistoryReference::Card {
        definition: data.definition_id.catalog_id().map(|id| id.0),
        owner: data.owner,
        zone: Some(zone),
        context_id: Some(game.observed_object_id(object).0 as i32),
    }
}

// Damage and counter-source payloads name a physical card, not the exact
// originating incarnation. A delayed effect must not route to a returned object.
// Retain only a definition currently public at emission; hidden sources and
// causal source zone/incarnation remain unavailable.
fn source_reference(game: &Game, source: Option<ObjectId>) -> HistoryReference {
    let mut reference = source
        .map(|object| object_reference(game, object))
        .unwrap_or(HistoryReference::Unavailable);
    if let HistoryReference::Card {
        zone, context_id, ..
    } = &mut reference
    {
        *zone = None;
        *context_id = None;
    }
    reference
}

fn target_reference(game: &Game, target: Target) -> HistoryReference {
    match target {
        Target::Player(player) => HistoryReference::Player(player),
        Target::StackSpell(object_id) => object_reference(game, object_id),
        Target::StackAbility(id) => game
            .stack_ability_source(id)
            .map(|object_id| object_reference(game, object_id))
            .unwrap_or(HistoryReference::Unavailable),
        Target::GraveyardCard(object) | Target::ExiledCard(object) => {
            object_reference(game, object)
        }
        Target::Permanent(id) => game
            .permanent_object(id)
            .map(|exact| object_reference(game, exact))
            .unwrap_or(HistoryReference::Unavailable),
    }
}

/// A departed appearance keeps its historical definition and zone. Its live
/// object link cannot follow the physical card or its battlefield alias.
pub(crate) fn expire_links(game: &mut Game, id: PublicId, battlefield_alias: Option<PublicId>) {
    let matches = |reference: &HistoryReference| {
        matches!(reference, HistoryReference::Card { context_id: Some(context), .. }
            if *context == id.0 as i32 || battlefield_alias.is_some_and(|alias| *context == alias.0 as i32))
    };
    if game
        .policy_history
        .iter()
        .any(|row| matches(&row.source) || matches(&row.target))
    {
        for row in Arc::make_mut(&mut game.policy_history) {
            for reference in [&mut row.source, &mut row.target] {
                if matches(reference) {
                    if let HistoryReference::Card { context_id, .. } = reference {
                        *context_id = None;
                    }
                }
            }
        }
    }
}

/// Update the derived suffix at the same append that owns the committed ledger.
/// Work is bounded by 4*HISTORY_LIMIT reference comparisons plus the current
/// event's target count, independent of game length. Clones share
/// this copy-on-write projection; it never executes or reconstructs rules.
pub(crate) fn record(game: &mut Game, event: &GameEvent) {
    use HistoryKind::*;
    if let GameEvent::CardMoved {
        object_id: object,
        departed,
        ..
    } = event
    {
        let id = game.state[*object].id;
        let alias = departed
            .and_then(|id| game.object_lki(id))
            .map(|lki| lki.presentation_id);
        expire_links(game, id, alias);
    }
    let unknown = HistoryReference::Unavailable;
    let (kind, amount, source, targets) = match event {
        GameEvent::CardMoved {
            object_id: object,
            to,
            face_down,
            ..
        } if public(*to) => {
            // A face-down arrival is public, but not which card it was.
            let source = if *face_down {
                unknown.clone()
            } else {
                object_reference(game, *object)
            };
            (Arrival, 0, source, vec![unknown])
        }
        GameEvent::DamageDealt {
            source,
            target,
            amount,
            ..
        } => {
            let target = match target {
                DamageTarget::Player(id) => Target::Player(*id),
                DamageTarget::Permanent(id) => Target::Permanent(*id),
            };
            (
                Damage,
                *amount as i32,
                source_reference(game, *source),
                vec![target_reference(game, target)],
            )
        }
        GameEvent::LifeChanged {
            player, old, new, ..
        } => (
            Life,
            new - old,
            unknown,
            vec![HistoryReference::Player(*player)],
        ),
        GameEvent::SpellCast {
            object_id: object,
            targets,
            ..
        } => (
            Cast,
            0,
            object_reference(game, *object),
            if targets.is_empty() {
                vec![unknown]
            } else {
                targets
                    .iter()
                    .map(|target| target_reference(game, *target))
                    .collect()
            },
        ),
        GameEvent::SpellResolved { object_id: object } => {
            (Resolved, 0, object_reference(game, *object), vec![unknown])
        }
        GameEvent::SpellCountered {
            object_id: object,
            by,
        } => (
            Countered,
            0,
            source_reference(game, *by),
            vec![object_reference(game, *object)],
        ),
        // The countered ability is gone; its source card stands for it.
        GameEvent::AbilityCountered {
            source_object, by, ..
        } => (
            Countered,
            0,
            source_reference(game, *by),
            vec![source_reference(game, *source_object)],
        ),
        _ => return,
    };
    let history = Arc::make_mut(&mut game.policy_history);
    for target in targets {
        if history.len() == HISTORY_LIMIT {
            history.pop_front();
        }
        history.push_back(HistoryEvent {
            kind,
            amount,
            source: source.clone(),
            target,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{agent::observation::Observation, state::player::PlayerConfig};

    fn game() -> Game {
        Game::new(
            vec![
                PlayerConfig::new(
                    "a",
                    [("Mountain".into(), 20), ("Lightning Bolt".into(), 20)].into(),
                ),
                PlayerConfig::new(
                    "b",
                    [("Forest".into(), 20), ("Llanowar Elves".into(), 20)].into(),
                ),
            ],
            111,
            false,
        )
    }

    #[test]
    fn history_survives_drain_departure_reentry_and_hidden_reassignment() {
        let mut game = game();
        let objects: Vec<_> = game.state.zones.latest().collect();
        let (object, other) = (objects[0], objects[40]);
        let object = game.move_object(object, ZoneType::Stack);
        let other = game.move_object(other, ZoneType::Battlefield);
        let target = game.state.permanent_of(other).unwrap();
        game.emit(GameEvent::SpellCast {
            object_id: object,
            targets: vec![Target::Permanent(target)],
            caster: PlayerId(0),
            spend_before: 0,
            spend_after: 0,
        });
        let initial = Observation::for_player(&game, PlayerId(0));
        let cast = initial.policy_history.back().unwrap();
        assert!(matches!(
            cast.source,
            HistoryReference::Card {
                context_id: Some(_),
                ..
            }
        ));
        assert!(matches!(
            cast.target,
            HistoryReference::Card {
                context_id: Some(_),
                ..
            }
        ));
        game.take_observation_events();
        assert_eq!(
            initial.policy_history,
            Observation::for_player(&game, PlayerId(0)).policy_history
        );
        let object = game.move_object(object, ZoneType::Hand);
        let other = game.move_object(other, ZoneType::Graveyard);
        game.move_object(other, ZoneType::Battlefield);
        let projected = Observation::for_player(&game, PlayerId(0));
        let cast = projected
            .policy_history
            .iter()
            .find(|event| event.kind == HistoryKind::Cast)
            .unwrap();
        assert!(matches!(
            cast.source,
            HistoryReference::Card {
                context_id: None,
                ..
            }
        ));
        assert!(matches!(
            cast.target,
            HistoryReference::Card {
                context_id: None,
                ..
            }
        ));
        // Future hidden placement cannot rewrite a previously public identity.
        game.state
            .place_object(object, PlayerId(0), ZoneType::Library);
        assert_eq!(
            projected.policy_history,
            Observation::for_player(&game, PlayerId(0)).policy_history
        );
        assert!(self::game().policy_history.is_empty());
    }

    #[test]
    fn both_viewers_share_bounded_public_history() {
        let mut game = game();
        // Private hand movements must not consume the public history budget.
        for index in 0..40 {
            game.emit(GameEvent::LifeChanged {
                player: PlayerId(1),
                old: 20,
                new: 20 - index,
                gain_ordinal: 0,
            });
            let object = game.state.zones.latest().nth(index as usize).unwrap();
            game.move_object(object, ZoneType::Hand);
        }
        let first = Observation::for_player(&game, PlayerId(0));
        let second = Observation::for_player(&game, PlayerId(1));
        assert_eq!(first.policy_history.len(), HISTORY_LIMIT);
        assert_eq!(first.policy_history, second.policy_history);
        for (index, event) in first.policy_history.iter().enumerate() {
            assert_eq!(event.kind, HistoryKind::Life);
            assert_eq!(event.amount, -((40 - HISTORY_LIMIT + index) as i32));
            assert_eq!(event.source, HistoryReference::Unavailable);
            assert_eq!(event.target, HistoryReference::Player(PlayerId(1)));
        }
        game.scenario_set_life(PlayerId(0), 12);
        assert!(game.policy_history.is_empty());
    }
    #[test]
    fn observations_share_bounded_suffix_and_forks_isolate_it() {
        let mut game = game();
        game.create_token("token.ally", PlayerId(0));
        let token = game.state.zones.latest().last().unwrap();
        let permanent = game.state.permanent_of(token).unwrap();
        game.emit(GameEvent::DamageDealt {
            source: Some(token),
            target: DamageTarget::Permanent(permanent),
            amount: 1,
            combat: false,
            only_target: false,
            excess: 0,
            recipient_toughness: None,
        });
        let root = game.policy_history.clone();
        for _ in 0..2048 {
            game.emit(GameEvent::TurnStarted {
                player: PlayerId(0),
                turn_number: 1,
            });
        }
        assert!(game.state.events.len() > 2048);
        for _ in 0..8 {
            let obs = Observation::for_player(&game, PlayerId(0));
            assert!(Arc::ptr_eq(&root, &obs.policy_history));
            assert_eq!(obs.policy_history.len(), 2);
        }
        assert!(matches!(
            root.back().unwrap().source,
            HistoryReference::Card {
                zone: None,
                context_id: None,
                ..
            }
        ));
        let target = &root.back().unwrap().target;
        assert!(matches!(
            target,
            HistoryReference::Card {
                context_id: Some(_),
                ..
            }
        ));
        let mut fork = game.clone();
        assert!(Arc::ptr_eq(&root, &fork.policy_history));
        fork.move_object(token, ZoneType::Graveyard);
        assert_ne!(fork.policy_history, root);
        assert!(Arc::ptr_eq(&root, &game.policy_history));
    }
    #[test]
    fn physical_card_slots_are_only_routing() {
        let root = |source: usize, destination: usize| {
            let mut game = game();
            let objects: Vec<_> = game.state.zones.latest().collect();
            let (source, destination) = (objects[source], objects[destination]);
            game.scenario_clear_hand(PlayerId(0));
            game.scenario_clear_hand(PlayerId(1));
            let (source, _) = game
                .announce_spell_on_stack(PlayerId(0), source, Default::default())
                .unwrap();
            let destination = game.move_object(destination, ZoneType::Battlefield);
            let target = game.state.permanent_of(destination).unwrap();
            game.emit(GameEvent::SpellCast {
                object_id: source,
                targets: vec![Target::Permanent(target)],
                caster: PlayerId(0),
                spend_before: 0,
                spend_after: 0,
            });
            let obs = Observation::for_player(&game, PlayerId(0));
            let input =
                crate::policy_input::project_for_player(&game, PlayerId(0), usize::MAX, false)
                    .unwrap()
                    .admit()
                    .unwrap();
            (
                obs.stack_objects[0].spell.as_ref().unwrap().object_id,
                input,
            )
        };
        // Identical public definitions instantiated in different physical slots.
        let first = root(0, 40);
        let second = root(1, 41);
        assert_ne!(first.0, second.0);
        assert_eq!(first.1, second.1);
    }
}
