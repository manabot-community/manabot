//! Visible cards, remembered zone facts and the remaining disclosed deck pool.
use super::{
    answer, nodes::POOL_ZONE, program, runtime_facts, AnswerLabel, CardFrame, EdgeKind, NodeData,
    ObjectNode, PolicyInputError, Projection,
};
use crate::{
    agent::action::Action,
    cards::content_pack::{accesses_outside_game, default_content_pack},
    flow::{
        decision::{Decision, SelectionOrigin},
        trigger::ExileReturn,
    },
    state::{
        ability::LinkedExile,
        card::{CardDefId, Keywords, PrintedCharacteristics},
        game_object::{Object, ObjectId, ObjectKind, PlayerId, Target},
        permanent::CounterKind,
        zone::ZoneType,
    },
};
use std::collections::{BTreeMap, HashSet};

impl Projection<'_> {
    pub(super) fn zone_cards(&mut self, seats: [PlayerId; 2]) -> Result<(), PolicyInputError> {
        let game = self.view.game;
        let visible = self.view;
        let mut concealed = seats.map(|seat| {
            [ZoneType::Hand, ZoneType::Exile, ZoneType::Command]
                .map(|zone| game.state.zones.size(zone, seat))
        });
        let mut shown_hand = BTreeMap::<CardDefId, u32>::new();
        let mut preparations = Vec::new();
        let mut counters = Vec::new();
        let mut choices = Vec::new();
        let mut added_colors = Vec::new();
        let mut added_subtypes = Vec::new();
        let global_colors = game.global_added_colors();
        visible.visit_visible_cards(|object, zone| {
            if matches!(zone, ZoneType::Battlefield | ZoneType::Stack) {
                return;
            }
            let record = &game.state[object];
            let other = usize::from(record.owner != self.view.viewer);
            match zone {
                ZoneType::Hand => {
                    concealed[other][0] -= 1;
                    if other == 1 {
                        *shown_hand.entry(record.definition_id).or_default() += 1;
                    }
                }
                ZoneType::Exile => concealed[other][1] -= 1,
                ZoneType::Command => concealed[other][2] -= 1,
                _ => {}
            }
            let node = self.live_card(object, Some(zone));
            if let Some(object_counters) = game.state.object_counters.get(&object) {
                counters.push((node, object_counters));
            }
            if let Some(choice) = record.chosen_value() {
                choices.push((node, choice));
            }
            if let Some(colors) = super::effective_colors(game, object, global_colors) {
                added_colors.push((node, colors));
            }
            if let Some(subtypes) = self
                .adds_types
                .then(|| game.effective_off_battlefield_subtypes(object))
                .flatten()
            {
                added_subtypes.push((node, subtypes));
            }
            if zone == ZoneType::Graveyard {
                runtime_facts::graveyard_card_programs(
                    &game.state.turn,
                    object,
                    self.reads,
                    &mut self.nodes[node].programs,
                );
            }
            if zone == ZoneType::Hand && visible.drawn_this_turn(object) {
                self.nodes[node]
                    .programs
                    .push(vec![super::TextTerm::DrawnThisTurn.word()]);
            }
            if let Some(source) = game.preparation_source(object) {
                preparations.push((node, object, source));
            }
        });
        for (node, choice) in choices {
            self.entry_answer(node, choice)?;
        }
        for (node, colors) in added_colors {
            self.nodes[node].programs.push(super::fact(
                super::TextTerm::EffectiveColors,
                program(&colors)?,
            ));
        }
        for (node, subtypes) in added_subtypes {
            self.nodes[node].programs.push(super::fact(
                super::TextTerm::EffectiveSubtypes,
                program(&subtypes)?,
            ));
        }
        for (node, counters) in counters {
            for counter in counters.iter() {
                self.nodes[node].programs.push(program(&counter)?);
            }
        }
        if !game.state.exile_links.is_empty() {
            let emblems: Vec<(ObjectId, ObjectId)> = (0..2)
                .flat_map(|seat| {
                    game.state
                        .zones
                        .zone_objects(ZoneType::Command, PlayerId(seat))
                        .iter()
                })
                .filter_map(|&emblem| match game.state[emblem].chosen_value() {
                    Some(crate::state::permanent::ValueChoice::Objects(named)) => {
                        Some(named.iter().map(move |&n| (emblem, n)))
                    }
                    _ => None,
                })
                .flatten()
                .collect();
            for link in &game.state.exile_links {
                if game.state.zones.zone_of(link.exiled_object) != Some(ZoneType::Exile) {
                    continue;
                }
                let holder = match link.returns {
                    ExileReturn::UntilOpponentBecomesMonarch { holder, .. } => {
                        let Some(&node) = self.cards.get(&link.exiled_object) else {
                            continue;
                        };
                        self.nodes[node]
                            .programs
                            .push(program(&LinkedExile::UntilOpponentBecomesMonarch)?);
                        self.targets[&Target::Player(holder)]
                    }
                    ExileReturn::Never | ExileReturn::UntilSourceLeaves { .. } => {
                        // CR 114.4: an emblem naming the source reads what it
                        // exiled, even after the source has left.
                        for &(emblem, named) in &emblems {
                            if named == link.source {
                                if let Some(&node) = self.cards.get(&emblem) {
                                    self.object_edge(
                                        node,
                                        link.exiled_object,
                                        answer(AnswerLabel::ExiledObject),
                                    );
                                }
                            }
                        }
                        let Some(&node) = self.cards.get(&link.source) else {
                            continue;
                        };
                        node
                    }
                };
                self.object_edge(
                    holder,
                    link.exiled_object,
                    answer(AnswerLabel::ExiledObject),
                );
            }
        }
        for (node, object, source) in preparations {
            self.nodes[node]
                .programs
                .push(program(&game.state[object].spell_effects)?);
            self.object_edge(node, source, (EdgeKind::Source, None));
        }

        for (seat, [mut hand, exile, command]) in seats.into_iter().zip(concealed) {
            if self.reads.reads(super::HistoryMask::GRAVEYARD_ORDER) {
                for (object, rank) in game.graveyard_ranks(seat) {
                    let node = self.card(object)?;
                    if let NodeData::Object(data) = &mut self.nodes[node].data {
                        data.rank = rank;
                    }
                }
            }
            let mut ranked = HashSet::new();
            let mut library = game.library_from_top(seat).enumerate();
            for (position, definition) in visible.library_facts(seat) {
                let (_, object) = library
                    .find(|&(i, _)| i == position)
                    .expect("known library position");
                ranked.insert(object);
                let node = if let Some(&node) = self.cards.get(&object) {
                    node
                } else if game.state[object].definition_id == definition {
                    let node = self.live_card(object, Some(ZoneType::Library));
                    self.remembered_library.push(node);
                    node
                } else {
                    self.card_count(ZoneType::Library as i32 + 1, seat, Some(definition), 1)
                };
                if let NodeData::Object(data) = &mut self.nodes[node].data {
                    data.rank = position as i32 + 1;
                }
            }
            let mut pool = BTreeMap::<CardDefId, u32>::new();
            if visible.decklist_known(seat) {
                for object in visible.unseen_objects(seat) {
                    // Unseen battlefield entries are face-down permanents.
                    // Their public row exposes the occurrence, while their
                    // printing stays in the pool with the other hidden cards.
                    let shown = self.cards.contains_key(&object)
                        && game.state.zones.zone_of(object) != Some(ZoneType::Battlefield);
                    if !shown && !ranked.contains(&object) {
                        let (printing, _) = game.state[object].retained_base();
                        *pool.entry(printing).or_default() += 1;
                    }
                }
            }
            if seat != self.view.viewer {
                for (&definition, &known) in visible.known_hand(seat) {
                    let count =
                        known.saturating_sub(shown_hand.get(&definition).copied().unwrap_or(0));
                    if count == 0 {
                        continue;
                    }
                    hand -= count as usize;
                    self.card_count(ZoneType::Hand as i32 + 1, seat, Some(definition), count);
                    if let Some(total) = pool.get_mut(&definition) {
                        *total = total.saturating_sub(count);
                    }
                }
            }
            for (zone, count) in [
                (ZoneType::Hand, hand),
                (ZoneType::Exile, exile),
                (ZoneType::Command, command),
            ] {
                if count > 0 {
                    self.card_count(zone as i32 + 1, seat, None, count as u32);
                }
            }
            for (definition, count) in pool.into_iter().filter(|&(_, count)| count > 0) {
                self.card_count(POOL_ZONE, seat, Some(definition), count);
            }
        }
        Ok(())
    }

    /// The caller has disclosed this exact appearance through a zone,
    /// inspection, reveal, or the viewer's published outside-game decision.
    pub(super) fn live_card(&mut self, object: ObjectId, zone: Option<ZoneType>) -> usize {
        if let Some(&node) = self.cards.get(&object) {
            return node;
        }
        let record = self.view.game.state.entry_object(object);
        let command = zone == Some(ZoneType::Command);
        let mut data = if command && record.is_face_down() {
            self.printed_frame(record.retained_base().1, record.owner, || 0)
        } else {
            self.live_frame(object, record, record.keywords)
        };
        data.is_token = matches!(record.kind(), ObjectKind::Token | ObjectKind::Copy).into();
        data.face_down = ((zone == Some(ZoneType::Exile)
            && self.view.game.is_face_down_in_exile(object))
            || (command && record.is_face_down()))
        .into();
        let node = self.zone_card(
            zone.map_or(0, |zone| zone as i32 + 1),
            record.owner,
            Some(if command {
                record.retained_base().0
            } else {
                record.definition_id
            }),
            data,
        );
        self.cards.insert(object, node);
        node
    }

    pub(super) fn live_frame(
        &self,
        object: ObjectId,
        record: &Object,
        keywords: Keywords,
    ) -> ObjectNode {
        if !self.card_frames {
            return ObjectNode::default();
        }
        let game = self.view.game;
        ObjectNode::with_frame(
            game.object_pt(object),
            CardFrame {
                plus_one_counters: game
                    .state
                    .object_counters
                    .get(&object)
                    .map_or(0, |counters| counters.get(CounterKind::PlusOnePlusOne)),
                ..CardFrame::new(
                    &record.types,
                    record.is_legendary(),
                    keywords,
                    game.object_mana_value(object),
                )
            },
        )
    }

    pub(super) fn printed_frame(
        &self,
        face: &PrintedCharacteristics,
        player: PlayerId,
        mana_value: impl FnOnce() -> u8,
    ) -> ObjectNode {
        if !self.card_frames {
            return ObjectNode::default();
        }
        ObjectNode::with_frame(
            self.view.game.printed_pt(face, player),
            CardFrame::new(
                &face.types,
                face.is_legendary(),
                face.keywords,
                mana_value(),
            ),
        )
    }

    fn card_count(
        &mut self,
        zone: i32,
        seat: PlayerId,
        definition: Option<CardDefId>,
        count: u32,
    ) -> usize {
        let data = definition
            .filter(|_| self.card_frames)
            .and_then(|id| default_content_pack().definition(id))
            .map_or_else(ObjectNode::default, |card| {
                // CR 113.6b: library, hand and sideboard counts show the card's
                // other-zone face.
                let printed = card.printed.face_in(ZoneType::Library);
                let face = printed.as_ref().unwrap_or(&card.printed);
                self.printed_frame(face, seat, || {
                    face.mana_cost.as_ref().map_or(0, |cost| cost.mana_value)
                })
            });
        let node = self.zone_card(zone, seat, definition, data);
        self.nodes[node].count = count as f32;
        node
    }

    fn zone_card(
        &mut self,
        zone: i32,
        owner: PlayerId,
        definition: Option<CardDefId>,
        mut data: ObjectNode,
    ) -> usize {
        data.zone = zone;
        data.viewer_owns = (owner == self.view.viewer).into();
        if let Some(frame) = &mut data.frame {
            // Outside-game inventory uses zero because it has no game zone.
            frame.outside = (zone == 0).into();
        }
        self.node(NodeData::Object(data), definition, Vec::new())
    }

    pub(super) fn sideboard(&mut self, seats: [PlayerId; 2], actions: &[Action]) {
        let game = self.view.game;
        let in_game = self.nodes.len();
        for object in game.revealed_outside_game() {
            let node = self.live_card(object, None);
            let owner = game.state[object].owner;
            if game.state.players[owner.0]
                .companion
                .map(|companion| companion.card)
                == game.state.card_id(object)
            {
                self.nodes[node]
                    .programs
                    .push(vec![super::TextTerm::RevealedCompanion.word()]);
            }
        }
        // CR 400.11. Multiple permissions and faces can offer the same
        // sideboard card. Bind it once before counting the remaining copies.
        let viewer = self.view.viewer;
        if !game.state.players[viewer.0].sideboard.is_empty() {
            for action in actions {
                if let Action::CastSpell { object, .. } | Action::PlayLand { object, .. } = action {
                    if game.outside_game_card(viewer, *object).is_some() {
                        self.live_card(*object, None);
                    }
                }
            }
        }
        if game.state.opening().is_some_and(|opening| {
            opening.step(self.view.viewer.0) == Some(crate::decision_view::OpeningStep::Companion)
        }) {
            for action in actions {
                if let Action::SelectCard { object, .. } = action {
                    self.live_card(*object, None);
                }
            }
        }
        if let Some(suspended) = &game.state.suspended_decision {
            match &suspended.decision {
                Decision::Learn { .. } => {
                    for action in actions {
                        if let Action::LearnTakeLesson { object, .. } = action {
                            self.live_card(*object, None);
                        }
                    }
                }
                Decision::SelectObjects {
                    origin: SelectionOrigin::OutsideGame,
                    selected,
                    player,
                    ..
                } if *player == self.view.viewer => {
                    // A search of the library and outside the game offers
                    // both: library cards keep their zone.
                    for &object in selected {
                        self.live_card(object, game.state.zones.zone_of(object));
                    }
                    for action in actions {
                        if let Action::SelectCard { object, .. } = action {
                            self.live_card(*object, game.state.zones.zone_of(*object));
                        }
                    }
                }
                _ => {}
            }
        }
        let visible_access = self.nodes[..in_game].iter().any(|node| {
            matches!(&node.data, NodeData::Object(data) if data.zone != POOL_ZONE)
                && node
                    .definition
                    .is_some_and(|id| accesses_outside_game(CardDefId(id)))
        });
        for seat in seats {
            let player = &game.state.players[seat.0];
            if player.sideboard.is_empty() || !self.view.decklist_known(seat) {
                continue;
            }
            let disclosed_access = || {
                player
                    .deck
                    .iter()
                    .any(|&card| accesses_outside_game(game.state.cards[card].definition))
            };
            if !visible_access && !disclosed_access() {
                continue;
            }
            let mut counts = BTreeMap::<CardDefId, u32>::new();
            for card in game.remaining_sideboard(seat) {
                if !self.cards.contains_key(&game.state.object_of(card)) {
                    *counts.entry(game.state.cards[card].definition).or_default() += 1;
                }
            }
            for (definition, count) in counts {
                self.card_count(0, seat, Some(definition), count);
            }
        }
        self.has_outside_game = self.nodes.len() > in_game;
    }
}
