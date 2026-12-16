use std::collections::BTreeMap;

use crate::{
    agent::observation::{visible_sideboard, visit_visible_cards},
    state::{
        game_object::{ObjectId, PlayerId},
        stack_object::StackObject,
        zone::ZoneType,
    },
    Env, Game,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Hand,
    Basic,
    Sideboard,
    Upgrade,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    pub seat: usize,
    pub section: Section,
    pub index: usize,
}

// Starting Conspiracies enter in submission order. Turning one face up leaves
// it in place, so count private entries too, even for terminal carryover.
pub(super) fn upgrade_slots(game: &Game) -> BTreeMap<ObjectId, Slot> {
    let mut slots = BTreeMap::new();
    if game.state.format.is_some() {
        for seat in 0..2 {
            let objects = game
                .state
                .zones
                .zone_objects(ZoneType::Command, PlayerId(seat));
            let conspiracies = objects
                .iter()
                .copied()
                .filter(|&id| game.state[id].retained_base().1.types.is_conspiracy());
            for (index, id) in conspiracies.enumerate() {
                slots.insert(
                    id,
                    Slot {
                        seat,
                        section: Section::Upgrade,
                        index,
                    },
                );
            }
        }
    }
    slots
}

/// Resolve a whole viewer board at once. Sideboard indices follow the
/// canonical PlayerConfig order. All other indices follow SeatBuild.
pub fn submitted_slots(env: &Env, viewer: usize) -> BTreeMap<i32, Slot> {
    let mut slots = BTreeMap::new();
    let Some(game) = env.game.as_ref().filter(|_| viewer < 2) else {
        return slots;
    };
    let Some(format) = &game.state.format else {
        return slots;
    };
    let viewer = PlayerId(viewer);
    let mut roster = BTreeMap::new();
    for (seat, start) in format.seats.iter().enumerate() {
        let player = &game.state.players[seat];
        // Invert setup's canonical main-deck order, preserving the deal
        // order of repeated basics. CR 400.7 changes objects, never CardId.
        let mut main = Vec::new();
        for (section, entries) in [
            (Section::Hand, &start.hand_order),
            (Section::Basic, &start.battlefield),
        ] {
            for (index, key) in entries.iter().enumerate() {
                main.push((
                    key,
                    Slot {
                        seat,
                        section,
                        index,
                    },
                ));
            }
        }
        main.sort_by_key(|&(key, _)| key);
        for (&card, (_, slot)) in player.deck.iter().zip(main) {
            roster.insert(card, slot);
        }
        for (index, &card) in player.sideboard.iter().enumerate() {
            roster.insert(
                card,
                Slot {
                    seat,
                    section: Section::Sideboard,
                    index,
                },
            );
        }
    }
    let physical = |id: ObjectId| {
        let object = &game.state[id];
        if object.is_face_down() || game.is_face_down_in_exile(id) {
            return None;
        }
        roster.get(&game.state.card_id(id)?).copied()
    };
    let upgrades = upgrade_slots(game);
    visit_visible_cards(game, &game.visible_objects(viewer), |id, zone| {
        let object = &game.state[id];
        let slot = if zone == ZoneType::Command {
            upgrades.get(&id).copied()
        } else {
            physical(id)
        };
        if let Some(slot) = slot {
            slots.insert(object.id.0 as i32, slot);
        }
    });
    for owner in [PlayerId(0), PlayerId(1)] {
        for id in game.iter_battlefield_including_phased_out(owner) {
            if let Some(permanent) = &game.state.permanents[id] {
                if let Some(slot) = physical(permanent.object) {
                    slots.insert(permanent.id.0 as i32, slot);
                }
            }
        }
    }
    for item in &game.state.stack_objects {
        if let StackObject::Spell(spell) = item {
            if let Some(slot) = physical(spell.object) {
                slots.insert(game.observed_object_id(spell.object).0 as i32, slot);
            }
        }
    }
    for card in visible_sideboard(game, viewer) {
        if let Some(&slot) = roster.get(&card) {
            slots.insert(game.state.cards[card].public_id.0 as i32, slot);
        }
    }
    slots
}
