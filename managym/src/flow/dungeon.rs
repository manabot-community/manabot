//! Venturing into dungeons (CR 701.49) and their room abilities (CR 309.4).

use crate::cards::content_pack::default_content_pack;
use crate::flow::decision::Decision;
use crate::flow::game::Game;
use crate::state::ability::{Effect, InlineTrigger, TriggerCarrier};
use crate::state::dungeon::{DungeonId, PlayerDungeon};
use crate::state::game_object::PlayerId;
use crate::state::stack_object::StackObject;

/// CR 309.6. Only a marker on a room with no arrows can complete a dungeon.
pub(super) fn bottommost_dungeon(marker: PlayerDungeon) -> Option<DungeonId> {
    let (id, room) = marker.current?;
    default_content_pack()
        .dungeon_room(id, room)?
        .next
        .is_empty()
        .then_some(id)
}

impl Game {
    /// CR 701.49a: choose a dungeon, or the next room of the one the marker
    /// is in. A lone option needs no choice.
    pub(crate) fn venture(&mut self, player: PlayerId) -> Option<Decision> {
        // CR 701.49c: venturing from the bottommost room completes the dungeon
        // first, though that room's ability may still be on the stack.
        if bottommost_dungeon(self.state.players[player.0].dungeon).is_some() {
            self.state.dungeon_mut(player).complete();
        }
        let options = match self.state.players[player.0].dungeon.current {
            Some((dungeon, room)) => {
                let next = default_content_pack()
                    .dungeon_room(dungeon, room)?
                    .next
                    .as_slice();
                if let &[only] = next {
                    self.enter_room(player, dungeon, only);
                    return None;
                }
                next.iter()
                    .map(|&room| vec![Effect::EnterRoom { dungeon, room }])
                    .collect()
            }
            None => DungeonId::ALL
                .into_iter()
                .map(|dungeon| vec![Effect::EnterRoom { dungeon, room: 0 }])
                .collect(),
        };
        Some(Decision::ChooseOption { player, options })
    }

    /// CR 701.49b-c, 309.4: move the marker to the room; the room's ability
    /// triggers.
    pub(crate) fn enter_room(&mut self, player: PlayerId, dungeon: DungeonId, room: u8) {
        let Some(definition) = default_content_pack().dungeon_room(dungeon, room) else {
            return;
        };
        self.state.dungeon_mut(player).current = Some((dungeon, room));
        let inline = InlineTrigger::new(
            TriggerCarrier::DungeonRoom(dungeon, room),
            definition.effects.clone(),
        );
        self.enqueue_inline_trigger(None, player, inline, None);
    }

    /// CR 704.5t: a player whose marker is on the bottommost room completes the
    /// dungeon once none of its room abilities is on the stack or waiting.
    pub(crate) fn complete_dungeons(&mut self) -> bool {
        let mut completed = false;
        for seat in 0..self.state.players.len() {
            // CR 704.5t: only a room ability of this very dungeon card holds it.
            let Some(current) = bottommost_dungeon(self.state.players[seat].dungeon) else {
                continue;
            };
            let of_dungeon = |inline: &InlineTrigger| matches!(inline.event, TriggerCarrier::DungeonRoom(id, _) if id == current);
            let pending = self
                .state
                .pending_triggers
                .iter()
                .filter(|trigger| trigger.controller == PlayerId(seat))
                .filter_map(|trigger| trigger.inline.as_deref())
                .any(of_dungeon);
            let stacked = self.state.stack_objects.iter().any(|object| {
                matches!(object, StackObject::TriggeredAbility(trigger)
                    if trigger.controller == PlayerId(seat)
                        && trigger.inline.as_deref().is_some_and(of_dungeon))
            });
            if pending || stacked {
                continue;
            }
            self.state.dungeon_mut(PlayerId(seat)).complete();
            completed = true;
        }
        completed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::player::PlayerConfig;
    use std::collections::BTreeMap;

    fn game() -> Game {
        let deck = BTreeMap::from([("Mountain".to_string(), 40)]);
        let mut game = Game::new(
            vec![
                PlayerConfig::new("p0", deck.clone()),
                PlayerConfig::new("p1", deck),
            ],
            701_49,
            false,
        );
        game.keep_opening_hands();
        game
    }

    /// CR 701.49a: with no marker the player chooses among all three dungeons.
    #[test]
    fn first_venture_offers_every_dungeon() {
        let mut game = game();
        let me = PlayerId(0);
        let decision = game.venture(me);
        let Some(Decision::ChooseOption { options, .. }) = decision else {
            panic!("expected a dungeon choice, got {decision:?}");
        };
        assert_eq!(options.len(), 3);
        assert!(options
            .iter()
            .all(|option| matches!(option.as_slice(), [Effect::EnterRoom { room: 0, .. }])));
    }

    /// CR 701.49b: a marker with one arrow moves without a choice, and the
    /// room's ability triggers (CR 309.4).
    #[test]
    fn venturing_down_a_single_arrow_enters_without_a_choice() {
        let mut game = game();
        let me = PlayerId(0);
        game.state.dungeon_mut(me).current = Some((DungeonId::DungeonOfTheMadMage, 0));
        assert!(game.venture(me).is_none());
        assert_eq!(
            game.state.players[0].dungeon.current,
            Some((DungeonId::DungeonOfTheMadMage, 1))
        );
        assert_eq!(game.state.pending_triggers.len(), 1);
    }

    /// CR 701.49c: venturing while on the bottommost room completes that
    /// dungeon before entering the next one, even with its ability pending.
    #[test]
    fn venturing_from_the_bottommost_room_completes_it_first() {
        let mut game = game();
        let me = PlayerId(0);
        game.enter_room(me, DungeonId::LostMineOfPhandelver, 6);
        assert!(game.venture(me).is_some());
        let dungeon = game.state.players[0].dungeon;
        assert_eq!(dungeon.current, None);
        assert!(dungeon.has_completed(DungeonId::LostMineOfPhandelver));
        assert_eq!(game.state.pending_triggers.len(), 1);
    }

    /// CR 704.5t: an opponent's room ability never delays your completion.
    #[test]
    fn an_opponents_room_ability_does_not_block_completion() {
        let mut game = game();
        game.enter_room(PlayerId(1), DungeonId::LostMineOfPhandelver, 0);
        game.state.dungeon_mut(PlayerId(0)).current = Some((DungeonId::TombOfAnnihilation, 4));
        assert!(game.complete_dungeons());
        assert!(game.state.players[0]
            .dungeon
            .has_completed(DungeonId::TombOfAnnihilation));
        assert!(game.state.players[1].dungeon.current.is_some());
    }

    /// CR 704.5t: the dungeon is completed only after the bottommost room's
    /// ability has left the pending and stacked abilities.
    #[test]
    fn dungeon_completes_after_the_bottommost_room_ability_is_done() {
        let mut game = game();
        let me = PlayerId(0);
        game.enter_room(me, DungeonId::LostMineOfPhandelver, 6);
        assert!(!game.complete_dungeons());
        assert!(game.state.players[0].dungeon.current.is_some());
        game.state.pending_triggers_mut().clear();
        assert!(game.complete_dungeons());
        let dungeon = game.state.players[0].dungeon;
        assert_eq!(dungeon.current, None);
        assert!(dungeon.has_completed(DungeonId::LostMineOfPhandelver));
        assert!(!game.complete_dungeons());
    }
}
