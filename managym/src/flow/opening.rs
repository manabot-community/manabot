//! London mulligans. All declarations precede redraws in each round.
use crate::{
    agent::action::{Action, ActionSpace, ActionSpaceKind, AgentError},
    decision_view::{OpeningSeat, OpeningStatus, OpeningStep},
    flow::{
        card_capture::CaptureMode,
        decision::{EffectFrame, FrameCompletion},
        game::{Game, GameProcedure},
        knowledge::Audience,
        proposed_event::{EventBinding, ZoneEntry},
        trigger::{DelayedEffects, DelayedTrigger, DelayedTriggerEvent},
    },
    state::{
        ability::{DelayedExpiry, DelayedFrequency, Program, TriggerCondition},
        card::StaticAbility,
        game_object::{AbilitySource, ObjectId, PlayerId},
        permanent::CounterKind,
        player::Companion,
        zone::ZoneType,
    },
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub(crate) enum Stage {
    #[default]
    Declare,
    Bottom,
    Enter,
    /// Paying the "exile a card from your hand" of the card just begun with.
    Exile,
    /// CR 103.2b: choose a companion before shuffling or dealing.
    Companion,
}

/// Meaning of one published opening action in its current stage.
pub(crate) enum OpeningChoice {
    Keep,
    Mulligan,
    Bottom(ObjectId),
    Enter(ObjectId),
    Reveal(ObjectId),
    Exile(ObjectId),
    Finish,
    Companion(Option<ObjectId>),
}

#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct OpeningHands {
    pub(crate) kept: [bool; 2],
    pub(crate) mulligans: [u8; 2],
    seat: u8,
    pub(crate) stage: Stage,
    bottomed: u8,
    #[serde(skip)]
    capture: Option<CaptureMode>,
    #[serde(skip)]
    statistics: bool,
    /// CR 103.6: each opening-hand card may supply its action once.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(serialize_with = "crate::state::game_object::exact")]
    pub(crate) revealed: Option<Box<Vec<ObjectId>>>,
}

impl OpeningHands {
    #[cfg(any(test, feature = "python"))]
    pub(super) fn external(seat: PlayerId, count: u8, bottom: bool) -> Self {
        let mut opening = Self {
            seat: seat.0 as u8,
            ..Default::default()
        };
        opening.mulligans[seat.0] = count;
        if bottom {
            opening.stage = Stage::Bottom;
            opening.kept = [true; 2];
        }
        opening
    }

    pub(crate) fn seat(&self, seat: usize) -> OpeningSeat {
        let acting = seat == usize::from(self.seat);
        OpeningSeat {
            mulligans: usize::from(self.mulligans[seat]),
            status: match (self.stage, acting, self.kept[seat]) {
                (Stage::Companion, true, _) => OpeningStatus::ChoosingCompanion,
                (Stage::Enter, true, _) => OpeningStatus::Entering,
                (Stage::Exile, true, _) => OpeningStatus::Exiling,
                (_, _, true) => OpeningStatus::Kept,
                (Stage::Bottom, true, _) => OpeningStatus::Bottoming,
                (Stage::Declare, true, _) => OpeningStatus::Deciding,
                _ => OpeningStatus::Waiting,
            },
            to_bottom: (self.stage == Stage::Bottom && acting)
                .then(|| usize::from(self.remaining_to_bottom())),
        }
    }

    /// What `seat` must do now; nothing once it has kept or while it waits.
    pub(crate) fn step(&self, seat: usize) -> Option<OpeningStep> {
        let seat = self.seat(seat);
        match seat.status {
            OpeningStatus::ChoosingCompanion => Some(OpeningStep::Companion),
            OpeningStatus::Entering => Some(OpeningStep::Entry),
            OpeningStatus::Exiling => Some(OpeningStep::Exile),
            OpeningStatus::Bottoming => Some(OpeningStep::Bottom {
                remaining: seat.to_bottom?,
            }),
            OpeningStatus::Deciding => Some(OpeningStep::KeepOrMulligan {
                mulligans: seat.mulligans,
            }),
            OpeningStatus::Kept | OpeningStatus::Waiting => None,
        }
    }

    pub(crate) fn instruction(&self) -> (&'static str, &'static str) {
        match self.stage {
            Stage::Companion => ("opening_companion", "Reveal a companion, or decline."),
            Stage::Declare => ("opening_hand", "Keep your hand or take a mulligan."),
            Stage::Bottom => (
                "opening_bottom",
                "Choose cards for the bottom of your library, deepest first.",
            ),
            Stage::Enter => ("opening_entry", "Take an opening-hand action, or finish."),
            Stage::Exile => ("opening_exile", "Exile a card from your hand."),
        }
    }
    pub(crate) fn choice(&self, game: &Game, action: &Action) -> Option<OpeningChoice> {
        Some(match (self.stage, action) {
            (Stage::Companion, Action::SelectCard { object, .. }) => {
                OpeningChoice::Companion(Some(*object))
            }
            (Stage::Companion, Action::Decline { .. }) => OpeningChoice::Companion(None),
            (Stage::Declare, Action::ChooseMode { mode: 0, .. }) => OpeningChoice::Keep,
            (Stage::Declare, Action::ChooseMode { mode: 1, .. }) => OpeningChoice::Mulligan,
            (Stage::Bottom, Action::SelectCard { object, .. }) => OpeningChoice::Bottom(*object),
            (Stage::Enter, Action::SelectCard { object, .. }) => {
                if game.opening_reveal(*object).is_some() {
                    OpeningChoice::Reveal(*object)
                } else {
                    OpeningChoice::Enter(*object)
                }
            }
            (Stage::Enter, Action::Decline { .. }) => OpeningChoice::Finish,
            (Stage::Exile, Action::SelectCard { object, .. }) => OpeningChoice::Exile(*object),
            _ => return None,
        })
    }

    pub(crate) fn action_description(&self, game: &Game, action: &Action) -> Option<String> {
        Some(match self.choice(game, action)? {
            OpeningChoice::Companion(Some(object)) => {
                format!("Reveal {} as your companion", game.state[object].name)
            }
            OpeningChoice::Companion(None) => "Decline companion".into(),
            OpeningChoice::Keep => "Keep hand".into(),
            OpeningChoice::Mulligan => "Mulligan".into(),
            OpeningChoice::Bottom(object) => {
                format!("Bottom {} (deepest first)", game.state[object].name)
            }
            OpeningChoice::Enter(object) => {
                format!("Begin with {} on the battlefield", game.state[object].name)
            }
            OpeningChoice::Reveal(object) => {
                format!("Reveal {} from your opening hand", game.state[object].name)
            }
            OpeningChoice::Exile(object) => format!("Exile {}", game.state[object].name),
            OpeningChoice::Finish => "Finish opening-hand actions".into(),
        })
    }

    pub(crate) fn remaining_to_bottom(&self) -> u8 {
        self.mulligans[usize::from(self.seat)] - self.bottomed
    }
}

impl Game {
    #[cfg(test)]
    pub(crate) fn keep_opening_hands(&mut self) {
        while self.state.opening().is_some() {
            let action = self
                .action_space()
                .unwrap()
                .actions
                .iter()
                .position(|action| {
                    matches!(
                        action,
                        Action::ChooseMode { mode: 0, .. } | Action::Decline { .. }
                    )
                })
                .expect("fixture needs a keep or finish opening offer");
            self.step(action).unwrap();
        }
    }

    fn redraw_opening_hand(&mut self, player: PlayerId) {
        for object in self
            .state
            .zones
            .zone_objects(ZoneType::Hand, player)
            .to_vec()
        {
            if let Some(appearance) = self.latest_appearance(object) {
                let _ = self.move_appearance(appearance, ZoneType::Library);
            }
        }
        self.shuffle_library(player);
        for _ in 0..7 {
            if let Some(appearance) = self
                .state
                .zones
                .top(ZoneType::Library, player)
                .and_then(|object| self.latest_appearance(object))
            {
                let _ = self.move_appearance(appearance, ZoneType::Hand);
            }
        }
    }

    /// The terms on which `object` may begin on the battlefield (CR 103.6a),
    /// if it may: not the starting player, an entry counter, an exiled card.
    fn opening_terms(&self, object: ObjectId) -> Option<(bool, Option<CounterKind>, bool)> {
        self.functioning_object_statics(object)
            .find_map(|ability| match ability {
                StaticAbility::BeginOnBattlefield => Some((false, None, false)),
                &StaticAbility::BeginOnBattlefieldWith {
                    not_starting_player,
                    counter,
                    exile_from_hand,
                } => Some((not_starting_player, counter, exile_from_hand)),
                _ => None,
            })
    }

    fn opening_reveal(&self, object: ObjectId) -> Option<(&TriggerCondition, &Program)> {
        self.functioning_object_statics(object)
            .find_map(|ability| match ability {
                StaticAbility::OpeningHandReveal { when, program } => Some((&**when, program)),
                _ => None,
            })
    }

    fn opening_card_actions<'a>(
        &'a self,
        opening: &'a OpeningHands,
        player: PlayerId,
    ) -> impl Iterator<Item = ObjectId> + 'a {
        self.state
            .zones
            .zone_objects(ZoneType::Hand, player)
            .iter()
            .copied()
            .filter(move |&id| {
                (self.opening_reveal(id).is_some()
                    && opening
                        .revealed
                        .as_ref()
                        .is_none_or(|revealed| !revealed.contains(&id)))
                    || self.opening_terms(id).is_some_and(|(not_starting, ..)| {
                        !not_starting || player != self.active_player()
                    })
            })
    }

    fn companion_candidates(&self, player: PlayerId) -> impl Iterator<Item = ObjectId> + '_ {
        let deck = &self.state.players[player.0].deck;
        self.remaining_sideboard(player)
            .map(|card| self.state.object_of(card))
            .filter(move |&object| {
                let (_, printed) = self.state[object].retained_definition();
                printed.companion_condition().is_some_and(|condition| {
                    condition.accepts(
                        deck.iter().map(|&card| {
                            self.state[self.state.object_of(card)]
                                .retained_definition()
                                .1
                                .as_ref()
                        }),
                        usize::from(self.state.minimum_deck_size),
                    )
                })
            })
    }

    /// CR 103.6 starts after both hands are final, including a fixed deal.
    pub(super) fn advance_opening_actions(&mut self, mut opening: OpeningHands) {
        opening.kept = [true; 2];
        if opening.stage != Stage::Enter {
            opening.stage = Stage::Enter;
            opening.seat = 0;
        }
        while opening.seat < 2
            && self
                .opening_card_actions(&opening, PlayerId(usize::from(opening.seat)))
                .next()
                .is_none()
        {
            opening.seat += 1;
        }
        if opening.seat == 2 {
            self.state.procedure = GameProcedure::Playing;
            self.state.turn.turn_number = 1;
        } else {
            self.state.procedure = GameProcedure::OpeningHands(opening);
        }
    }

    pub(super) fn begin_companion_selection(
        &mut self,
        capture: Option<CaptureMode>,
        statistics: bool,
    ) -> bool {
        let active = self.active_player();
        let Some(player) = [active, PlayerId(1 - active.0)]
            .into_iter()
            .find(|&player| self.companion_candidates(player).next().is_some())
        else {
            return false;
        };
        self.state.turn.turn_number = 0;
        self.state.procedure = GameProcedure::OpeningHands(OpeningHands {
            seat: player.0 as u8,
            stage: Stage::Companion,
            capture,
            statistics,
            ..OpeningHands::default()
        });
        true
    }

    pub(crate) fn opening_actions(&self) -> Option<ActionSpace> {
        let opening = self.state.opening()?;
        if self.state.suspended_decision.is_some() {
            return None;
        }
        let player = PlayerId(usize::from(opening.seat));
        let (kind, actions) = match opening.stage {
            Stage::Companion => (
                ActionSpaceKind::LookAndSelect,
                self.companion_candidates(player)
                    .map(|object| Action::SelectCard { player, object })
                    .chain([Action::Decline { player }])
                    .collect(),
            ),
            Stage::Bottom | Stage::Exile => (
                ActionSpaceKind::LookAndSelect,
                self.selection_zone_objects(player, ZoneType::Hand)
                    .into_iter()
                    .map(|object| Action::SelectCard { player, object })
                    .collect(),
            ),
            Stage::Enter => {
                let actions = self
                    .opening_card_actions(opening, player)
                    .map(|object| Action::SelectCard { player, object })
                    .chain([Action::Decline { player }])
                    .collect();
                (ActionSpaceKind::LookAndSelect, actions)
            }
            Stage::Declare => {
                let mut actions = vec![Action::ChooseMode { player, mode: 0 }];
                if !self
                    .state
                    .zones
                    .zone_objects(ZoneType::Hand, player)
                    .is_empty()
                {
                    actions.push(Action::ChooseMode { player, mode: 1 });
                }
                (ActionSpaceKind::Modal, actions)
            }
        };
        Some(ActionSpace {
            kind,
            actions,
            focus: vec![],
            player: Some(player),
        })
    }

    /// CR 103.6b: surviving reveals remain visible through pregame moves.
    fn remember_opening_hand_reveals(&mut self, player: PlayerId, opening: &OpeningHands) {
        let Some(revealed) = &opening.revealed else {
            return;
        };
        self.remember_hand_minima(
            player,
            revealed
                .iter()
                .copied()
                .filter(|&card| self.state.zones.contains(card, ZoneType::Hand, player))
                .collect::<Vec<_>>()
                .as_slice(),
        );
    }

    pub(crate) fn choose_opening(&mut self, action: &Action) -> Result<(), AgentError> {
        let mut opening = self
            .state
            .opening()
            .cloned()
            .ok_or_else(|| AgentError("missing opening-hand decision".into()))?;
        let seat = usize::from(opening.seat);
        let player = PlayerId(seat);
        let choice = opening
            .choice(self, action)
            .ok_or_else(|| AgentError("invalid opening-hand choice".into()))?;
        match choice {
            OpeningChoice::Companion(object) => {
                if let Some(object) = object {
                    let card = self.state.card_id(object).expect("offered companion");
                    self.state.players[seat].companion = Some(Companion {
                        card,
                        definition: self.state.cards[card].definition,
                    });
                }
                let active = self.active_player();
                let next = PlayerId(1 - active.0);
                if player == active && self.companion_candidates(next).next().is_some() {
                    opening.seat = next.0 as u8;
                    self.state.procedure = GameProcedure::OpeningHands(opening);
                } else {
                    self.state.procedure = GameProcedure::OpeningHands(OpeningHands::default());
                    self.deal_opening_hands(opening.capture, opening.statistics)?;
                }
                return Ok(());
            }
            OpeningChoice::Keep | OpeningChoice::Mulligan => {
                opening.kept[seat] = matches!(choice, OpeningChoice::Keep);
                opening.mulligans[seat] += u8::from(!opening.kept[seat]);
                let choice = if opening.kept[seat] {
                    crate::agent::public_facts::PublicChoice::Kept
                } else {
                    crate::agent::public_facts::PublicChoice::Mulliganed
                };
                self.record_public_choice(player, choice, u32::from(opening.mulligans[seat]), 0);
            }
            OpeningChoice::Bottom(object) => {
                let moved = self
                    .latest_appearance(object)
                    .and_then(|appearance| self.move_appearance(appearance, ZoneType::Library))
                    .ok_or_else(|| {
                        AgentError("mulligan card did not move to the library".into())
                    })?;
                self.reposition_library_object(
                    player,
                    moved.arrival,
                    usize::from(opening.bottomed),
                );
                opening.bottomed += 1;
                let bottom: Vec<_> = self
                    .state
                    .zones
                    .zone_objects(ZoneType::Library, player)
                    .iter()
                    .take(usize::from(opening.bottomed))
                    .copied()
                    .collect();
                self.remember_library_objects(player, &bottom, Audience::Owner);
                if opening.bottomed < opening.mulligans[seat]
                    && self.state.zones.size(ZoneType::Hand, player) > 0
                {
                    self.state.procedure = GameProcedure::OpeningHands(opening);
                    return Ok(());
                }
                opening.bottomed = 0;
                opening.kept[seat] = self
                    .state
                    .zones
                    .zone_objects(ZoneType::Hand, player)
                    .is_empty();
            }
            OpeningChoice::Reveal(object) => {
                let (when, program) = self.opening_reveal(object).ok_or_else(|| {
                    AgentError("card can't be revealed from the opening hand".into())
                })?;
                let trigger = DelayedTrigger {
                    remembered: Vec::new(),
                    departed: None,
                    event: DelayedTriggerEvent::Whenever(Box::new(when.clone())),
                    controller: player,
                    source_identity: AbilitySource::exact(object),
                    effects: DelayedEffects::new(program.clone()),
                    frequency: DelayedFrequency::Once,
                    expiry: DelayedExpiry::Never,
                    x: 0,
                    source_transforms: None,
                };
                let revealed = opening.revealed.get_or_insert_with(Default::default);
                revealed.push(object);
                self.reveal_hand_cards(player, &[object]);
                self.remember_opening_hand_reveals(player, &opening);
                self.add_delayed_trigger(trigger);
            }
            OpeningChoice::Enter(object) => {
                let (_, counter, exile_from_hand) = self
                    .opening_terms(object)
                    .ok_or_else(|| AgentError("card can't begin on the battlefield".into()))?;
                let mut entry = ZoneEntry::default();
                if let Some(kind) = counter {
                    entry.counters.change(kind, 1);
                }
                if let Some(appearance) = self.latest_appearance(object) {
                    // The entry runs as a frame so an "as this enters" choice
                    // (CR 614.12) can suspend it before the next pregame action.
                    let object = appearance.into_id();
                    let event = self.zone_move_proposal(object, ZoneType::Battlefield, entry);
                    let mut frame = EffectFrame::new(player, Vec::new());
                    frame.completion = FrameCompletion::Continue;
                    frame.batch = Some(self.event_batch(EventBinding::None, [event]));
                    self.run_frame(frame);
                }
                self.remember_opening_hand_reveals(player, &opening);
                // CR 614.12: an "as this enters" choice resolves before any
                // further pregame action.
                if self.state.suspended_decision.is_some() {
                    self.state.procedure = GameProcedure::OpeningHands(opening);
                    return Ok(());
                }
                // "If you do": with an empty hand there is nothing to exile.
                if exile_from_hand && self.state.zones.size(ZoneType::Hand, player) > 0 {
                    opening.stage = Stage::Exile;
                    self.state.procedure = GameProcedure::OpeningHands(opening);
                    return Ok(());
                }
            }
            OpeningChoice::Exile(object) => {
                if let Some(appearance) = self.latest_appearance(object) {
                    let _ = self.move_appearance(appearance, ZoneType::Exile);
                }
                self.remember_opening_hand_reveals(player, &opening);
                opening.stage = Stage::Enter;
            }
            OpeningChoice::Finish => opening.seat += 1,
        }
        if opening.kept == [true; 2] {
            self.advance_opening_actions(opening);
            return Ok(());
        }
        if seat == 0 && !opening.kept[1] {
            opening.seat = 1;
        } else {
            opening.seat = u8::from(opening.kept[0]);
            opening.stage = if opening.stage == Stage::Declare {
                Stage::Bottom
            } else {
                Stage::Declare
            };
            if opening.stage == Stage::Bottom {
                for index in 0..2 {
                    if opening.kept[index] {
                        continue;
                    }
                    self.redraw_opening_hand(PlayerId(index));
                }
            }
        }
        self.state.procedure = GameProcedure::OpeningHands(opening);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::state::{
        card::CompanionCondition,
        mana::Mana,
        player::{DecklistDisclosure, GameSetup, PlayerConfig},
    };

    fn choose(game: &mut Game, predicate: impl Fn(&Action) -> bool) {
        let choice = game
            .action_space()
            .unwrap()
            .actions
            .iter()
            .position(predicate)
            .unwrap();
        game.step(choice).unwrap();
    }

    #[test]
    fn companion_admission_checks_exact_symbols_and_intrinsic_land_abilities() {
        use crate::state::{
            card::{CardType, CardTypes},
            mana::ManaCost,
        };

        for (companion, cost, land_type, expected) in [
            ("Jegantha, the Wellspring", Some("{R/W}{R}"), None, true),
            ("Jegantha, the Wellspring", Some("{R/W}{G/W}"), None, true),
            ("Jegantha, the Wellspring", Some("{X}{R}"), None, true),
            ("Jegantha, the Wellspring", Some("{2}"), None, true),
            ("Jegantha, the Wellspring", Some("{R/W}{R/W}"), None, false),
            ("Jegantha, the Wellspring", Some("{X}{X}{R}"), None, false),
            ("Jegantha, the Wellspring", Some("{C}{C}"), None, false),
            ("Zirda, the Dawnwaker", None, Some("Plains"), true),
            ("Zirda, the Dawnwaker", None, None, false),
        ] {
            let setup = GameSetup::from(vec![
                PlayerConfig::new(
                    "first",
                    [("Forest".into(), 12), ("Gray Ogre".into(), 1)].into(),
                )
                .with_sideboard([(companion.into(), 1)].into()),
                PlayerConfig::new("second", [("Mountain".into(), 12)].into()),
            ]);
            let mut game = Game::undealt(&setup, 7, false).unwrap();
            let player = PlayerId(0);
            let probe = game.state.players[0]
                .deck
                .iter()
                .map(|&card| game.state.object_of(card))
                .find(|&object| game.state[object].name == "Gray Ogre")
                .unwrap();
            let (id, original) = game.state[probe].retained_definition();
            let mut printing = original.as_ref().clone();
            printing.mana_cost = cost.map(ManaCost::parse);
            if cost.is_none() {
                printing.types = CardTypes::new([CardType::Land]);
                printing.subtypes = land_type
                    .into_iter()
                    .map(crate::state::symbol::SubtypeId::from)
                    .collect();
            }
            game.assign_sampled_printing(probe, id, Arc::new(printing));

            assert_eq!(
                game.companion_candidates(player).next().is_some(),
                expected,
                "{companion} with {cost:?} {land_type:?}",
            );
        }
    }

    #[test]
    fn companion_reveal_precedes_hands_and_paid_action_keeps_priority() {
        let config = |name| {
            PlayerConfig::new(name, [("Forest".into(), 12)].into())
                .with_sideboard([("Gray Ogre".into(), 1)].into())
        };
        let mut setup = GameSetup::from(vec![config("first"), config("second")]);
        setup.decklists = DecklistDisclosure::Closed.into();
        let mut game = Game::undealt(&setup, 7, false).unwrap();
        let players = [PlayerId(0), PlayerId(1)];
        for player in players {
            let object = game
                .state
                .object_of(game.state.players[player.0].sideboard[0]);
            let (id, printed) = game.state[object].retained_definition();
            let mut printed = printed.as_ref().clone();
            printed.statics.push(StaticAbility::Companion(
                CompanionCondition::NoRepeatedManaSymbols,
            ));
            game.assign_sampled_printing(object, id, Arc::new(printed));
        }

        assert!(game.begin_companion_selection(None, true));
        game.tick().unwrap();
        let owner = game.active_player();
        let viewer = game.next_player(owner);
        assert_eq!(game.action_space().unwrap().player, Some(owner));
        assert!(game.revealed_outside_game().is_empty());
        choose(&mut game, |action| {
            matches!(action, Action::SelectCard { .. })
        });
        let companion = game.state.players[owner.0].companion.unwrap().card;
        assert_eq!(
            game.revealed_outside_game(),
            vec![game.state.object_of(companion)]
        );
        assert_eq!(game.action_space().unwrap().player, Some(viewer));
        for player in players {
            assert_eq!(game.state.zones.size(ZoneType::Hand, player), 0);
        }
        assert_eq!(
            game.known_decklist(viewer).unwrap().known_sideboard["Gray Ogre"],
            1
        );

        choose(&mut game, |action| matches!(action, Action::Decline { .. }));
        for player in players {
            assert_eq!(game.state.zones.size(ZoneType::Hand, player), 7);
        }
        assert!(game.statistics.is_some());
        assert!(game.state.players[viewer.0].companion.is_none());
        game.keep_opening_hands();

        while !game.can_cast_sorceries(owner) {
            choose(&mut game, |action| {
                matches!(action, Action::PassPriority { .. })
            });
        }
        assert!(game.take_companion_offer(owner).is_none());
        game.state.players[owner.0]
            .mana_pool
            .add(&Mana::parse("CCC"), None);
        game.tick().unwrap();
        choose(&mut game, |action| {
            matches!(action, Action::TakeCompanion { .. })
        });
        for _ in 0..4 {
            if game.action_space().unwrap().kind == ActionSpaceKind::Priority {
                break;
            }
            choose(&mut game, |action| {
                matches!(action, Action::PayCost { .. } | Action::ChooseMode { .. })
            });
        }
        assert!(game
            .state
            .zones
            .contains(game.state.object_of(companion), ZoneType::Hand, owner));
        assert!(game.stack_is_empty());
        assert_eq!(game.action_space().unwrap().player, Some(owner));
        assert!(game.take_companion_offer(owner).is_none());
        assert_eq!(
            game.known_decklist(viewer).unwrap().known_sideboard["Gray Ogre"],
            1
        );
    }
}
