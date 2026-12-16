//! Venturing into dungeons (CR 701.49) and their room abilities (CR 309.4).

use crate::flow::decision::{Decision, EffectFrame};
use crate::flow::game::Game;
use crate::state::ability::{
    CastFrom, CastWindow, Condition, Effect, EffectValue, InlineTrigger, ObjectSelector,
    PlayerQuantity, PlayerSelector, TargetSpec, TriggerCarrier,
};
use crate::state::card::CardType;
use crate::state::card::{Restriction, StaticAbility, StaticRestriction, StaticScope};
use crate::state::dungeon::DungeonId;
use crate::state::effect::{EffectDuration, Modification};
use crate::state::game_object::PlayerId;
use crate::state::permanent::CounterKind;
use crate::state::permission::PlayDuration;
use crate::state::predicate::CardPredicate;
use crate::state::stack_object::StackObject;

fn token(key: &str) -> Effect {
    Effect::CreateToken {
        token: key.into(),
        count: EffectValue::Fixed(1),
        tapped_and_attacking: false,
        tapped: false,
        base_pt: None,
        attach_to: None,
    }
}

/// "Target creature" followed by what happens to it.
fn target_creature(effects: Vec<Effect>) -> Vec<Effect> {
    vec![Effect::TargetClause {
        requirement: Box::new(crate::state::ability::TargetRequirement::one(
            TargetSpec::creature(),
        )),
        effects,
    }]
}

fn on_target(modification: Modification<EffectValue>) -> Effect {
    Effect::ApplyContinuous {
        affected: ObjectSelector::Target(None),
        modification,
        duration: EffectDuration::UntilYourNextTurn,
    }
}

fn each_player(effects: Vec<Effect>) -> Effect {
    Effect::ForPlayer {
        player: PlayerSelector::EachPlayer,
        effects,
    }
}

fn lose_life(amount: i32) -> Effect {
    Effect::LoseLife {
        player: PlayerSelector::You,
        amount: EffectValue::Fixed(amount),
    }
}

fn artifact_creature_or_land() -> CardPredicate {
    CardPredicate {
        card_types_any: vec![CardType::Artifact, CardType::Creature, CardType::Land],
        ..Default::default()
    }
}

/// The instructions a room's ability performs (CR 309.4).
pub(crate) fn room_program(dungeon: DungeonId, room: u8) -> Vec<Effect> {
    use DungeonId::*;
    match (dungeon, room) {
        (LostMineOfPhandelver, 0) | (DungeonOfTheMadMage, 1) => vec![Effect::scry(1)],
        (LostMineOfPhandelver, 1) => vec![token("token.goblin_1_1_r")],
        (LostMineOfPhandelver, 2) | (DungeonOfTheMadMage, 2) => vec![token("token.treasure")],
        (LostMineOfPhandelver, 3) => target_creature(vec![Effect::PutCounters {
            on: ObjectSelector::Target(None),
            kind: CounterKind::PlusOnePlusOne,
            amount: EffectValue::Fixed(1),
        }]),
        (LostMineOfPhandelver, 5) => target_creature(vec![on_target(Modification::ModifyPt {
            power: EffectValue::Fixed(-4),
            toughness: EffectValue::Fixed(0),
        })]),
        (DungeonOfTheMadMage, 3) => target_creature(vec![on_target(Modification::GrantStatic(
            Box::new(StaticAbility::Restriction(StaticRestriction {
                scope: StaticScope::This,
                kind: Restriction::CantAttack,
                unless: None,
            })),
        ))]),
        (DungeonOfTheMadMage, 6) => {
            vec![token("token.skeleton_1_1_b"), token("token.skeleton_1_1_b")]
        }
        (LostMineOfPhandelver, 4) => vec![
            Effect::LoseLife {
                player: PlayerSelector::EachOpponent,
                amount: EffectValue::Fixed(1),
            },
            Effect::gain_life(1),
        ],
        (LostMineOfPhandelver, 6) => vec![Effect::draw_cards(EffectValue::Fixed(1))],
        (DungeonOfTheMadMage, 0) => vec![Effect::gain_life(1)],
        (DungeonOfTheMadMage, 4) => vec![Effect::scry(2)],
        (TombOfAnnihilation, 0) => vec![Effect::LoseLife {
            player: PlayerSelector::EachPlayer,
            amount: EffectValue::Fixed(1),
        }],
        // "Each player loses 2 life unless they discard a card."
        (TombOfAnnihilation, 1) => vec![each_player(vec![Effect::If {
            condition: Box::new(Condition::at_least(
                EffectValue::player(PlayerSelector::You, PlayerQuantity::CardsInHand),
                1,
            )),
            then: vec![Effect::ChooseOne {
                options: vec![vec![Effect::discard()], vec![lose_life(2)]],
            }],
            otherwise: vec![lose_life(2)],
        }])],
        // "Discard a card and sacrifice a creature, an artifact, and a land."
        (TombOfAnnihilation, 2) => vec![
            Effect::discard(),
            Effect::sacrifice(CardPredicate::card_type(CardType::Creature)),
            Effect::sacrifice(CardPredicate::card_type(CardType::Artifact)),
            Effect::sacrifice(CardPredicate::card_type(CardType::Land)),
        ],
        // "Each player loses 2 life unless they sacrifice an artifact, creature, or land."
        (TombOfAnnihilation, 3) => vec![each_player(vec![
            Effect::may_sacrifice(artifact_creature_or_land(), false),
            Effect::If {
                condition: Box::new(Condition::not(Condition::Moved)),
                then: vec![lose_life(2)],
                otherwise: Vec::new(),
            },
        ])],
        // CR 309.4: "Exile the top two cards of your library. You may play them."
        (DungeonOfTheMadMage, 5) => Effect::exile_top_to_play(2, PlayDuration::WhileInZone),
        (DungeonOfTheMadMage, 7) => vec![Effect::scry(3)],
        // "Draw three cards and reveal them. You may cast one of them without paying its mana cost."
        (DungeonOfTheMadMage, 8) => vec![
            Effect::draw_cards(EffectValue::Fixed(3)),
            Effect::Reveal {
                what: ObjectSelector::Moved,
            },
            Effect::MayCast(Box::new(
                CastWindow::new(CastFrom::Objects(ObjectSelector::Moved)).free(),
            )),
        ],
        (TombOfAnnihilation, 4) => vec![token("token.the_atropal")],
        _ => Vec::new(),
    }
}

impl Game {
    /// CR 701.49a: choose a dungeon, or the next room of the one the marker
    /// is in. A lone option needs no choice.
    pub(crate) fn venture(&mut self, frame: &EffectFrame) -> Option<Decision> {
        let player = frame.controller;
        // CR 701.49c: venturing from the bottommost room completes the dungeon
        // first, though that room's ability may still be on the stack.
        if self.state.players[player.0].dungeon.on_bottommost_room() {
            self.state.dungeon_mut(player).complete();
        }
        let marker = self.state.players[player.0].dungeon.current;
        let options: Vec<Effect> = match marker {
            Some((dungeon, room)) if !self.state.players[player.0].dungeon.on_bottommost_room() => {
                dungeon
                    .room(room)?
                    .next
                    .iter()
                    .map(|&next| Effect::EnterRoom {
                        dungeon,
                        room: next,
                    })
                    .collect()
            }
            _ => DungeonId::ALL
                .iter()
                .map(|&dungeon| Effect::EnterRoom { dungeon, room: 0 })
                .collect(),
        };
        if let [only] = options.as_slice() {
            if let Effect::EnterRoom { dungeon, room } = only {
                self.enter_room(player, *dungeon, *room);
            }
            return None;
        }
        Some(Decision::ChooseOption {
            player,
            options: options.into_iter().map(|option| vec![option]).collect(),
        })
    }

    /// CR 701.49b-c, 309.4: move the marker to the room; the room's ability
    /// triggers.
    pub(crate) fn enter_room(&mut self, player: PlayerId, dungeon: DungeonId, room: u8) {
        self.state.dungeon_mut(player).current = Some((dungeon, room));
        let program = room_program(dungeon, room);
        if !program.is_empty() {
            let inline = InlineTrigger::new(TriggerCarrier::DungeonRoom(dungeon, room), program);
            self.enqueue_inline_trigger(None, player, inline, None);
        }
    }

    /// CR 704.5t: a player whose marker is on the bottommost room completes the
    /// dungeon once none of its room abilities is on the stack or waiting.
    pub(crate) fn complete_dungeons(&mut self) -> bool {
        let mut completed = false;
        for seat in 0..self.state.players.len() {
            if !self.state.players[seat].dungeon.on_bottommost_room() {
                continue;
            }
            // CR 704.5t: only a room ability of this very dungeon card holds it.
            let Some((current, _)) = self.state.players[seat].dungeon.current else {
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
    use crate::flow::decision::EffectFrame;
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
        let decision = game.venture(&EffectFrame::new(me, Vec::new()));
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
        assert!(game.venture(&EffectFrame::new(me, Vec::new())).is_none());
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
        assert!(game.venture(&EffectFrame::new(me, Vec::new())).is_some());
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
