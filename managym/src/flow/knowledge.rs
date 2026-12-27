//! Hand minima, exact library positions and permissions to look at exile.
//! Record evidence at the rules site while the old appearances still exist.
//! Sampling rebinds those facts to the witnesses in the new deal.

use std::collections::{BTreeMap, BTreeSet};

use rand::{seq::SliceRandom, Rng};

use crate::{
    agent::action::AgentError,
    flow::{
        cast_permission::{FaceDownExile, FaceDownViewer},
        decision::{Decision, EffectFrame},
        event::GameEvent,
        game::{Game, GameState, TrackedState},
        proposed_event::LibraryDeparture,
        selection_sampling::HiddenCommitments,
        statics::{BoardFeature, LibraryTopAccess},
    },
    state::{
        ability::LookDuration,
        card::CardDefId,
        game_object::{ObjectId, PlayerId},
        knowledge::{LibraryExposure, LibraryKnowledge},
        zone::{ZoneManager, ZoneType},
    },
};

/// CR 401.5 covers the whole announcement, including the costs and choices
/// that run before the announcing operation commits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Announcement {
    Spell,
    Ability,
    Mana,
    Land,
    Foretell,
    Suspend,
    TurnFaceUp,
    UnlockDoor,
    Companion,
    Plot,
}

#[derive(Clone, Debug)]
pub(crate) struct LibraryTopAnnouncement {
    kind: Announcement,
    tops: [Option<ObjectId>; 2],
    changed: u8,
    depth: u16,
}

impl LibraryTopAnnouncement {
    pub(crate) fn changed(&self) -> Option<u8> {
        (self.changed != 0).then_some(self.changed)
    }

    pub(in crate::flow) fn conceals(&self, owner: PlayerId, top: Option<ObjectId>) -> bool {
        self.changed & (1 << owner.0) != 0 || self.tops[owner.0] != top
    }

    fn renew_top(&mut self, owner: PlayerId, previous: ObjectId, renewed: ObjectId) {
        // Re-exposure alone leaves the announcement's top unchanged (CR 401.6).
        if self.tops[owner.0] == Some(previous) {
            self.tops[owner.0] = Some(renewed);
        }
    }
}

/// Facts retained across rules instructions. The optional decklist recording
/// on Game has a different lifetime and is dropped on search forks.
#[derive(Clone, Debug, Default)]
pub(crate) struct KnowledgeState {
    /// Public minimum counts, without physical-copy or slot identity.
    pub(in crate::flow) known_hand: [BTreeMap<CardDefId, u32>; 2],
    pub(in crate::flow) known_library: [LibraryKnowledge; 2],
    /// Physical appearances observed or placed since the last rules shuffle.
    pub(in crate::flow) library_order_pins: Box<[BTreeSet<ObjectId>; 2]>,
    pub(in crate::flow) library_top_exposure: Option<Box<[LibraryExposure; 2]>>,
    pub(in crate::flow) library_top_announcement: Option<LibraryTopAnnouncement>,
    /// Exact appearances. Stale entries are pruned at cleanup.
    pub(in crate::flow) face_down_exile: Vec<FaceDownExile>,
}

impl TrackedState {
    // Viewer knowledge changes neither legality nor layered characteristics or
    // mana production. Keep rule caches when only these projections change.
    fn known_hand_mut(&mut self, player: PlayerId) -> &mut BTreeMap<CardDefId, u32> {
        self.note_debug_write();
        &mut self.state.knowledge.known_hand[player.0]
    }

    fn known_library_mut(&mut self, player: PlayerId) -> &mut LibraryKnowledge {
        self.note_debug_write();
        &mut self.state.knowledge.known_library[player.0]
    }

    fn library_order_pins_mut(&mut self, owner: PlayerId) -> &mut BTreeSet<ObjectId> {
        self.note_knowledge_write();
        &mut self.state.knowledge.library_order_pins[owner.0]
    }

    fn library_top_exposures_mut(&mut self) -> &mut Option<Box<[LibraryExposure; 2]>> {
        self.note_knowledge_write();
        &mut self.state.knowledge.library_top_exposure
    }

    fn library_top_exposure_mut(&mut self, owner: PlayerId) -> &mut LibraryExposure {
        self.note_knowledge_write();
        &mut self
            .state
            .knowledge
            .library_top_exposure
            .get_or_insert_with(Default::default)[owner.0]
    }

    pub(super) fn forget_library_appearance(&mut self, owner: PlayerId, object: ObjectId) {
        self.note_knowledge_write();
        self.state.knowledge.forget_exposure(owner, object);
    }

    fn library_top_announcement_mut(&mut self) -> &mut Option<LibraryTopAnnouncement> {
        self.note_knowledge_write();
        &mut self.state.knowledge.library_top_announcement
    }

    fn update_face_down_exile(
        &mut self,
        update: impl FnOnce(&mut Vec<FaceDownExile>, &ZoneManager),
    ) {
        self.note_turn_or_stack_write();
        update(&mut self.state.knowledge.face_down_exile, &self.state.zones);
    }
}

impl KnowledgeState {
    pub(super) fn pin(&mut self, owner: PlayerId, object: ObjectId) {
        self.library_order_pins[owner.0].insert(object);
    }

    pub(super) fn unpin(&mut self, owner: PlayerId, object: ObjectId) {
        self.library_order_pins[owner.0].remove(&object);
    }

    fn forget_exposure(&mut self, owner: PlayerId, object: ObjectId) {
        if let Some(exposure) = &mut self.library_top_exposure {
            let exposure = &mut exposure[owner.0];
            exposure.revealed.remove(&object);
            exposure.instruction.remove(&object);
            if exposure.current == Some(object) {
                exposure.current = None;
            }
        }
    }

    pub(crate) fn canonical<'a>(
        &'a self,
        players: &'a [crate::state::player::Player; 2],
        permissions: &'a crate::flow::cast_permission::CastPermissions,
    ) -> crate::state::hash::CanonicalKnowledge<'a> {
        let Self {
            known_hand,
            known_library,
            library_order_pins: _, // sampling only
            library_top_exposure,
            library_top_announcement,
            face_down_exile,
        } = self;
        crate::state::hash::CanonicalKnowledge::new(
            players,
            permissions,
            known_hand,
            known_library,
            face_down_exile,
            library_top_exposure.as_deref(),
            library_top_announcement
                .as_ref()
                .and_then(LibraryTopAnnouncement::changed),
        )
    }
}

#[cfg(feature = "fixtures")]
impl GameState {
    pub fn fixture_hand(&self, seat: usize) -> &BTreeMap<CardDefId, u32> {
        &self.knowledge.known_hand[seat]
    }

    pub fn fixture_hand_mut(&mut self, seat: usize) -> &mut BTreeMap<CardDefId, u32> {
        &mut self.knowledge.known_hand[seat]
    }

    pub fn fixture_library(&self, seat: usize) -> &LibraryKnowledge {
        &self.knowledge.known_library[seat]
    }

    pub fn fixture_library_mut(&mut self, seat: usize) -> &mut LibraryKnowledge {
        &mut self.knowledge.known_library[seat]
    }

    pub fn fixture_face_down_exile(&self) -> &[FaceDownExile] {
        &self.knowledge.face_down_exile
    }

    pub fn fixture_face_down_exile_mut(&mut self) -> &mut Vec<FaceDownExile> {
        &mut self.knowledge.face_down_exile
    }
}

impl GameState {
    pub(in crate::flow) fn remember_exile_controller(
        &mut self,
        object_id: ObjectId,
        controller: PlayerId,
    ) {
        for record in &mut self.knowledge.face_down_exile {
            if let Some(FaceDownViewer::Source { source, viewers }) = &mut record.viewer {
                if *source == object_id
                    && self.zones.zone_of(record.object) == Some(ZoneType::Exile)
                {
                    viewers.insert(controller);
                }
            }
        }
    }

    pub(in crate::flow) fn rebind_face_down_exile(&mut self, rebound: impl Fn(&mut ObjectId)) {
        for record in &mut self.knowledge.face_down_exile {
            rebound(&mut record.object);
        }
    }
}

/// Who learned the positions, relative to the library owner.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::flow) enum Audience {
    Public,
    Owner,
    Opponent,
}

impl Audience {
    pub(in crate::flow) fn private(owner: PlayerId, viewer: PlayerId) -> Self {
        if owner == viewer {
            Self::Owner
        } else {
            Self::Opponent
        }
    }
}

impl Game {
    pub(in crate::flow) fn record_face_down_exile(&mut self, object: ObjectId) {
        self.state
            .update_face_down_exile(|records, _| records.push(FaceDownExile::new(object)));
    }

    /// Grant permission to look at this exact exiled appearance, subject to
    /// `condition` when present.
    pub(crate) fn let_look_at_face_down(
        &mut self,
        object: ObjectId,
        viewer: FaceDownViewer,
        condition: Option<crate::state::ability::Condition>,
        until: LookDuration,
    ) {
        if self.state.knowledge.face_down_exile.is_empty()
            || self.state.zones.zone_of(object) != Some(ZoneType::Exile)
        {
            return;
        }
        self.state.update_face_down_exile(|records, _| {
            if let Some(record) = records.iter_mut().find(|record| record.object == object) {
                record.viewer = Some(viewer);
                record.condition = condition;
                record.ends_this_turn = until == LookDuration::ThisTurn;
            }
        });
    }

    pub(in crate::flow) fn expire_face_down_permissions(&mut self) {
        // Ordinary cleanup leaves warmed caches alone. Check liveness before
        // taking a tracked write, then prune in place without a scratch list.
        if !self.state.knowledge.face_down_exile.iter().any(|record| {
            record.ends_this_turn
                || self.state.zones.zone_of(record.object) != Some(ZoneType::Exile)
        }) {
            return;
        }
        self.state.update_face_down_exile(|records, zones| {
            records.retain_mut(|record| {
                if record.ends_this_turn {
                    *record = FaceDownExile::new(record.object);
                }
                zones.zone_of(record.object) == Some(ZoneType::Exile)
            });
        });
    }

    pub(in crate::flow) fn forget_hand(&mut self, player: PlayerId) {
        self.state.known_hand_mut(player).clear();
    }

    pub(in crate::flow) fn remember_hand_arrival(
        &mut self,
        owner: PlayerId,
        definition: CardDefId,
    ) {
        *self
            .state
            .known_hand_mut(owner)
            .entry(definition)
            .or_default() += 1;
    }

    pub(crate) fn set_known_hand_count(
        &mut self,
        player: PlayerId,
        definition: CardDefId,
        count: u32,
    ) {
        let known = self.state.known_hand_mut(player);
        if count == 0 {
            known.remove(&definition);
        } else {
            known.insert(definition, count);
        }
    }

    /// Retain only independent minima after a hand departure. A definition
    /// is supplied only when the opponent can identify the departing card.
    pub(crate) fn forget_hand_card(&mut self, player: PlayerId, definition: Option<CardDefId>) {
        if self.state.knowledge.known_hand[player.0].is_empty() {
            return;
        }
        self.remember_decklist(player, &[]);
        let known = self.state.known_hand_mut(player);
        if let Some(definition) = definition {
            if let Some(count) = known.get_mut(&definition) {
                *count = count.saturating_sub(1);
                if *count == 0 {
                    known.remove(&definition);
                }
            }
        } else {
            known.retain(|_, count| {
                *count = count.saturating_sub(1);
                *count > 0
            });
        }
    }

    /// `player` reveals their hand: every card in it becomes public
    /// definition knowledge, as with a card revealed into hand.
    pub(crate) fn reveal_hand(&mut self, player: PlayerId) {
        for object in self
            .state
            .zones
            .zone_objects(ZoneType::Hand, player)
            .to_vec()
        {
            self.emit(GameEvent::CardRevealed {
                owner: player,
                definition: self.state[object].definition_id,
            });
        }
        self.remember_hand(player);
    }

    /// Reveal chosen hand cards and retain their public definition minima.
    pub(crate) fn reveal_hand_cards(&mut self, player: PlayerId, objects: &[ObjectId]) {
        for &object in objects {
            self.emit(GameEvent::CardRevealed {
                owner: player,
                definition: self.state[object].definition_id,
            });
        }
        self.remember_hand_minima(player, objects);
    }

    pub(in crate::flow) fn remember_hand_minima(&mut self, player: PlayerId, objects: &[ObjectId]) {
        if objects.is_empty() {
            return;
        }
        let mut counts = BTreeMap::new();
        for &object in objects {
            *counts
                .entry(self.state[object].definition_id)
                .or_insert(0_u32) += 1;
        }
        let known = self.state.known_hand_mut(player);
        for (definition, count) in counts {
            let minimum = known.entry(definition).or_default();
            *minimum = (*minimum).max(count);
        }
        self.remember_decklist(player, objects);
    }

    /// In a two-player game, inspecting the opponent's hand establishes the
    /// same definition minima as revealing it, without a reveal event.
    pub(crate) fn remember_hand(&mut self, player: PlayerId) {
        let mut counts = BTreeMap::new();
        for object in self.state.zones.zone_objects(ZoneType::Hand, player).iter() {
            *counts
                .entry(self.state[*object].definition_id)
                .or_insert(0_u32) += 1;
        }
        for (definition, count) in counts {
            self.set_known_hand_count(player, definition, count);
        }
        self.remember_decklist(player, &[]);
    }

    /// A card the resolution put on top of its owner's library: the
    /// resolving player saw it, and a revealed one (Campus Guide) is public.
    pub(crate) fn remember_placed_top(
        &mut self,
        object: ObjectId,
        previous: ObjectId,
        frame: &EffectFrame,
    ) {
        let owner = self.state[object].owner;
        let definition = self.state[object].definition_id;
        let public = frame.selected_revealed && frame.selected.contains(&previous);
        let knowledge = self.state.known_library_mut(owner);
        if public {
            knowledge.public.insert(0, definition);
            LibraryKnowledge::bound(&mut knowledge.public);
        }
        if public || frame.controller == owner {
            knowledge.own.insert(0, definition);
            LibraryKnowledge::bound(&mut knowledge.own);
        }
        self.assert_library_knowledge();
    }

    /// Direct placement bypasses the knowledge hooks of ordinary zone moves;
    /// drop every fact about `player`'s hidden zones it could falsify.
    pub(in crate::flow) fn scenario_forget_knowledge(&mut self, player: PlayerId) {
        self.state.known_library_mut(player).forget_order();
        self.state.known_hand_mut(player).clear();
    }

    pub(crate) fn shuffle_library(&mut self, player: PlayerId) {
        self.shuffle_library_excluding(player, &[]);
    }

    /// Shuffle `player`'s library except `excluded`, which keep their ranks
    /// and appearances for the instruction to place (CR 701.24b).
    pub(in crate::flow) fn shuffle_library_excluding(
        &mut self,
        player: PlayerId,
        excluded: &[ObjectId],
    ) {
        self.forget_library_order(player);
        self.state.library_order_pins_mut(player).clear();
        // CR 701.20d. Retire every shuffled appearance even if its physical
        // card comes back to the same rank. The surrounding instruction owns
        // publication of the resulting top, including during announcements.
        let mut shuffled = Vec::new();
        if let Some(state) = self.state.library_top_exposures_mut().as_mut() {
            let seat = &mut state[player.0];
            for set in [&mut seat.revealed, &mut seat.instruction] {
                set.retain(|object| {
                    let kept = excluded.contains(object);
                    if !kept {
                        shuffled.push(*object);
                    }
                    kept
                });
            }
        }
        for object in shuffled {
            // Sampling can deal a previously seen physical card to another
            // hidden zone without making a rules move.
            if self.state.zones.zone_of(object) == Some(ZoneType::Library) {
                let appearance = self.latest_appearance(object).expect("library object");
                let _ = self.renew_library_appearance(player, appearance);
            }
        }
        self.state.shuffle_library_excluding(player, excluded);
        self.assert_library_knowledge();
    }

    /// Reposition an arrival both players could follow from its zone move.
    pub(in crate::flow) fn place_library_arrival(
        &mut self,
        owner: PlayerId,
        object: ObjectId,
        index: usize,
    ) {
        let from = self
            .library_from_top(owner)
            .position(|card| card == object)
            .expect("arrival in library");
        let last = self.state.zones.size(ZoneType::Library, owner) - 1;
        let to = last.saturating_sub(index);
        self.state.known_library_mut(owner).move_position(from, to);
        self.state.reposition_library(owner, object, index);
        self.assert_library_knowledge();
    }

    pub(in crate::flow) fn forget_library_departure(
        &mut self,
        owner: PlayerId,
        prior_object: ObjectId,
        departure: LibraryDeparture,
    ) -> Option<CardDefId> {
        self.remember_library_decklist(owner);
        self.state
            .library_order_pins_mut(owner)
            .remove(&prior_object);
        let position = (departure != LibraryDeparture::Unspecified)
            .then(|| {
                self.library_from_top(owner)
                    .position(|object| object == prior_object)
            })
            .flatten();
        if let Some(position) = position {
            // An earlier card of the batch may stay for a shuffle, so
            // the departing card is not always the top.
            self.state
                .known_library_mut(owner)
                .remove_position(position)
        } else {
            debug_assert!(
                departure == LibraryDeparture::Unspecified,
                "departing library card is in its library"
            );
            self.state.known_library_mut(owner).forget_order();
            None
        }
    }

    pub(in crate::flow) fn remember_library_arrival(
        &mut self,
        owner: PlayerId,
        object: ObjectId,
        public: Option<CardDefId>,
        own: Option<CardDefId>,
    ) {
        self.state.library_order_pins_mut(owner).insert(object);
        self.state.known_library_mut(owner).insert_top(public, own);
    }

    pub(in crate::flow) fn remember_edited_bottom(
        &mut self,
        owner: PlayerId,
        arrival: ObjectId,
        shown: Option<CardDefId>,
        owner_knows_card: bool,
    ) {
        self.state.library_order_pins_mut(owner).insert(arrival);
        let bottom = self.state.zones.size(ZoneType::Library, owner) - 1;
        let definition = self.state[arrival].definition_id;
        let knowledge = self.state.known_library_mut(owner);
        // A hidden or changed face supplies no public fact about the
        // printing in the library. Only the controller may look at the
        // card represented by a face-down permanent.
        if shown == Some(definition) {
            knowledge.public.insert(bottom, definition);
            LibraryKnowledge::bound(&mut knowledge.public);
        }
        if owner_knows_card {
            knowledge.own.insert(bottom, definition);
            LibraryKnowledge::bound(&mut knowledge.own);
        }
    }

    pub(in crate::flow) fn remember_top_to_bottom(&mut self, player: PlayerId) {
        let bottom = self.state.zones.size(ZoneType::Library, player) - 1;
        self.state.known_library_mut(player).move_top_to(bottom);
    }

    pub(in crate::flow) fn pin_library_objects(&mut self, owner: PlayerId, objects: &[ObjectId]) {
        self.state.library_order_pins_mut(owner).extend(objects);
    }

    pub(in crate::flow) fn forget_library_token(&mut self, owner: PlayerId, object_id: ObjectId) {
        self.state.forget_library_appearance(owner, object_id);
        self.state.library_order_pins_mut(owner).remove(&object_id);
        // A token's departure is public. Shift known positions at
        // that position without forgetting unrelated identities.
        let position = self
            .library_from_top(owner)
            .position(|object| object == object_id)
            .unwrap();
        self.state
            .known_library_mut(owner)
            .remove_position(position);
    }

    pub(crate) fn known_hand(&self, owner: PlayerId) -> &BTreeMap<CardDefId, u32> {
        &self.state.knowledge.known_hand[owner.0]
    }

    pub(crate) fn remember_library_decklist(&mut self, owner: PlayerId) {
        let knowledge = &self.state.knowledge.known_library[owner.0];
        let viewer = PlayerId(1 - owner.0);
        if !knowledge.public.is_empty()
            || knowledge.opponent.is_some()
            || self.shares_information(viewer, owner)
                && (!knowledge.own.is_empty() || self.looks_at_library_top(owner))
        {
            self.remember_decklist(owner, &[]);
        }
    }

    /// A private choice among the top `count` cards hides what the public
    /// remembers there; the decklist keeps the printings already seen.
    pub(in crate::flow) fn forget_public_library_prefix(&mut self, owner: PlayerId, count: usize) {
        self.remember_library_decklist(owner);
        self.state
            .known_library_mut(owner)
            .public
            .retain(|position, _| *position >= count);
    }

    /// CR 401.4: the owner orders these cards privately. Only inspect the
    /// bounded set of positions the other player knew before the order.
    pub(in crate::flow) fn conceal_library_positions(
        &mut self,
        owner: PlayerId,
        objects: &[ObjectId],
    ) {
        let known = &self.state.knowledge.known_library[owner.0];
        if known.public.is_empty() && known.opponent.is_none() {
            return;
        }
        let positions: Vec<_> = known
            .public
            .keys()
            .chain(known.opponent.iter().flat_map(|view| view.keys()))
            .copied()
            .filter(|&index| {
                self.library_from_top(owner)
                    .nth(index)
                    .is_some_and(|object| objects.contains(&object))
            })
            .collect();
        self.remember_library_decklist(owner);
        let known = self.state.known_library_mut(owner);
        for position in positions {
            known.public.remove(&position);
            if let Some(view) = &mut known.opponent {
                view.remove(&position);
            }
        }
        if known.opponent.as_ref().is_some_and(|view| view.is_empty()) {
            known.opponent = None;
        }
    }

    /// Whether this library appearance is revealed, by a continuous
    /// library-top effect (CR 401.6) or by the resolving instruction
    /// (CR 701.20a). Reordering it ends that appearance (CR 701.20d).
    pub(in crate::flow) fn was_revealed_in_library(
        &self,
        owner: PlayerId,
        object: ObjectId,
    ) -> bool {
        self.state
            .knowledge
            .library_top_exposure
            .as_ref()
            .is_some_and(|state| state[owner.0].contains(object))
    }

    /// The resolving spell or ability keeps these cards revealed while they
    /// stay in their library (CR 701.20a). Cards elsewhere are not recorded.
    pub(crate) fn reveal_in_library(&mut self, objects: &[ObjectId]) {
        for &object in objects {
            if self.state.zones.zone_of(object) == Some(ZoneType::Library) {
                let owner = self.state[object].owner;
                self.state
                    .library_top_exposure_mut(owner)
                    .instruction
                    .insert(object);
            }
        }
    }

    /// A finished spell, ability or rule batch stops revealing the library
    /// cards it revealed; continuous library-top reveals continue.
    pub(in crate::flow) fn end_instruction_reveals(&mut self) {
        let Some(exposure) = self.state.library_top_exposures_mut() else {
            return;
        };
        for seat in exposure.iter_mut() {
            seat.instruction.clear();
        }
        if exposure.iter().all(|seat| seat.is_empty()) {
            *self.state.library_top_exposures_mut() = None;
        }
    }

    pub(crate) fn has_instruction_reveals(&self) -> bool {
        self.state
            .knowledge
            .library_top_exposure
            .as_ref()
            .is_some_and(|state| state.iter().any(|seat| !seat.instruction.is_empty()))
    }

    pub(crate) fn forget_library_order(&mut self, owner: PlayerId) {
        self.remember_library_decklist(owner);
        self.state.known_library_mut(owner).forget_order();
    }

    /// Whether both seats know this library card where it lies.
    pub(crate) fn library_position_is_public(&self, object: ObjectId) -> bool {
        let owner = self.state[object].owner;
        self.library_from_top(owner)
            .position(|other| other == object)
            .is_some_and(|position| {
                self.state.knowledge.known_library[owner.0]
                    .public
                    .contains_key(&position)
            })
    }

    /// `owner`'s library from the top: position 0 is the next card drawn.
    pub(crate) fn library_from_top(&self, owner: PlayerId) -> impl Iterator<Item = ObjectId> + '_ {
        self.state
            .zones
            .zone_objects(ZoneType::Library, owner)
            .iter()
            .rev()
            .copied()
    }

    fn library_definition_at(&self, owner: PlayerId, position: usize) -> Option<CardDefId> {
        self.library_from_top(owner)
            .nth(position)
            .map(|object| self.state[object].definition_id)
    }

    /// Current positions and definitions of those `objects` in `owner`'s library.
    fn library_positions_of(
        &self,
        owner: PlayerId,
        objects: &[ObjectId],
    ) -> Vec<(usize, CardDefId)> {
        self.library_from_top(owner)
            .enumerate()
            .filter(|(_, object)| objects.contains(object))
            .map(|(position, object)| (position, self.state[object].definition_id))
            .collect()
    }

    pub(crate) fn library_facts(
        &self,
        owner: PlayerId,
        viewer: PlayerId,
    ) -> BTreeMap<usize, CardDefId> {
        let knowledge = &self.state.knowledge.known_library[owner.0];
        let mut facts = knowledge.public.clone();
        let visible_top = self
            .sees_library_top(viewer, owner)
            .then(|| self.library_definition_at(owner, 0))
            .flatten();
        if self.shares_information(viewer, owner) {
            let mut private = knowledge.own.clone();
            if let Some(definition) = visible_top {
                private.insert(0, definition);
            }
            LibraryKnowledge::bound(&mut private);
            facts.extend(private);
        } else {
            if let Some(opponent) = &knowledge.opponent {
                facts.extend(
                    opponent
                        .iter()
                        .map(|(&position, &definition)| (position, definition)),
                );
            }
            if let Some(definition) = visible_top {
                facts.insert(0, definition);
            }
        }
        facts
    }

    /// Record resulting positions before another instruction can move them.
    /// Public reveals record deck evidence at reveal time, before reordering.
    pub(in crate::flow) fn remember_library_objects(
        &mut self,
        owner: PlayerId,
        objects: &[ObjectId],
        audience: Audience,
    ) {
        if audience == Audience::Opponent {
            self.remember_decklist(owner, objects);
        }
        self.pin_library_objects(owner, objects);
        let facts = self.library_positions_of(owner, objects);
        let knowledge = self.state.known_library_mut(owner);
        let positions = match audience {
            Audience::Owner => &mut knowledge.own,
            Audience::Public => &mut knowledge.public,
            Audience::Opponent => {
                knowledge.remember_opponent(facts);
                self.assert_library_knowledge();
                return;
            }
        };
        positions.extend(facts);
        LibraryKnowledge::bound(positions);
    }

    /// Cards put into one library position together: their owner arranges
    /// them and need not reveal the order (CR 401.4), so neither position
    /// stays public while the owner remembers both.
    pub(crate) fn arrange_library_objects(&mut self, owner: PlayerId, objects: &[ObjectId]) {
        self.remember_library_decklist(owner);
        let positions = self.library_positions_of(owner, objects);
        let knowledge = self.state.known_library_mut(owner);
        for (position, _) in positions {
            knowledge.public.remove(&position);
        }
        self.remember_library_objects(owner, objects, Audience::Owner);
    }

    /// Both seats learn the top position even if the revealed card stays there.
    pub(crate) fn reveal_library_top(&mut self, owner: PlayerId) -> Option<ObjectId> {
        let object = self.state.zones.top(ZoneType::Library, owner)?;
        let definition = self.state[object].definition_id;
        self.remember_decklist(owner, &[object]);
        let knowledge = self.state.known_library_mut(owner);
        knowledge.public.insert(0, definition);
        LibraryKnowledge::bound(&mut knowledge.public);
        self.emit(GameEvent::CardRevealed { owner, definition });
        Some(object)
    }

    /// Reveal these cards; those in a library stay revealed until the
    /// resolving instruction finishes (CR 701.20a).
    pub(in crate::flow) fn reveal_cards(&mut self, objects: &[ObjectId]) {
        self.remember_revealed_decklists(objects);
        for &object in objects {
            self.emit(GameEvent::CardRevealed {
                owner: self.state[object].owner,
                definition: self.state[object].definition_id,
            });
        }
        self.reveal_in_library(objects);
    }

    fn library_tops(&self) -> [Option<ObjectId>; 2] {
        [PlayerId(0), PlayerId(1)].map(|owner| self.state.zones.top(ZoneType::Library, owner))
    }

    /// The outer operation owns the boundary. Mana abilities can themselves
    /// ask for mana; their nested completions leave that boundary open.
    pub(in crate::flow) fn begin_announcement(&mut self, kind: Announcement) {
        if let Some(announcement) = self.state.library_top_announcement_mut() {
            if announcement.kind == kind {
                announcement.depth += 1;
            }
        } else {
            let tops = self.library_tops();
            *self.state.library_top_announcement_mut() = Some(LibraryTopAnnouncement {
                kind,
                tops,
                changed: 0,
                depth: 1,
            });
        }
    }

    pub(in crate::flow) fn announce(
        &mut self,
        kind: Announcement,
        accept: impl FnOnce(&mut Self) -> Result<(), AgentError>,
    ) -> Result<(), AgentError> {
        self.begin_announcement(kind);
        let result = accept(self);
        if result.is_err() {
            self.abort_announcement(kind);
        } else {
            // CR 104.4b: a successful priority action breaks a pass loop.
            self.state.clear_loop_watch();
        }
        result
    }

    fn close_announcement(&mut self, kind: Announcement) -> bool {
        let active = self.state.library_top_announcement_mut();
        if let Some(announcement) = active.as_mut().filter(|a| a.kind == kind) {
            announcement.depth -= 1;
            if announcement.depth == 0 {
                *active = None;
                return true;
            }
        }
        false
    }

    pub(in crate::flow) fn abort_announcement(&mut self, kind: Announcement) {
        self.close_announcement(kind);
    }

    pub(in crate::flow) fn complete_announcement(&mut self, kind: Announcement) {
        if self.close_announcement(kind) {
            self.refresh_visible_cards();
        }
    }

    /// Determinization replaces unknown witnesses without performing a
    /// rules move. An unchanged top stays unchanged in the sampled world.
    pub(crate) fn rebind_announced_library_tops(&mut self) {
        if self.state.knowledge.library_top_announcement.is_some() {
            let tops = self.library_tops();
            self.state
                .library_top_announcement_mut()
                .as_mut()
                .unwrap()
                .tops = tops;
        }
    }

    /// Retain evidence after a complete rules instruction, before the next
    /// instruction can change the exposed cards or remove access.
    pub(crate) fn refresh_visible_cards(&mut self) {
        let has_grant = self.may_have_board_feature(BoardFeature::Visibility);
        if has_grant {
            for owner in [PlayerId(0), PlayerId(1)] {
                if !self
                    .state
                    .zones
                    .zone_objects(ZoneType::Hand, owner)
                    .is_empty()
                    && self.reveals_opponent_hand(self.next_player(owner))
                {
                    // Telepathy exposes the physical cards now. Retain deck
                    // minima without granting access to future hand slots.
                    self.remember_decklist(owner, &[]);
                }
            }
        }
        self.reconcile_library_tops(has_grant);
    }

    /// Sampling refreshes the branch's library facts without recording a
    /// sampled hand as real evidence for its other seat.
    pub(crate) fn refresh_visible_library_tops(&mut self) {
        self.reconcile_library_tops(self.may_have_board_feature(BoardFeature::Visibility));
    }

    fn reconcile_library_tops(&mut self, has_grant: bool) {
        if let Some(announcement) = &self.state.knowledge.library_top_announcement {
            let tops = self.library_tops();
            let changed = (0..tops.len())
                .filter(|&seat| announcement.tops[seat] != tops[seat])
                .fold(0, |changed, seat| changed | 1 << seat);
            if changed & !announcement.changed != 0 {
                self.state
                    .library_top_announcement_mut()
                    .as_mut()
                    .unwrap()
                    .changed |= changed;
            }
        }
        let access = if has_grant {
            self.library_top_access()
        } else if self.state.knowledge.library_top_exposure.is_some() {
            [LibraryTopAccess::Hidden; 2]
        } else {
            return;
        };
        for (seat, access) in access.into_iter().enumerate() {
            let owner = PlayerId(seat);
            let visible = (access != LibraryTopAccess::Hidden)
                .then(|| self.state.zones.top(ZoneType::Library, owner))
                .flatten();
            let public = access == LibraryTopAccess::Public;
            let revealed = self.update_revealed_top(owner, visible.filter(|_| public));
            if let Some(object) = revealed.or(visible) {
                self.remember_visible_top(owner, object, public);
            }
        }
        if self
            .state
            .knowledge
            .library_top_exposure
            .as_ref()
            .is_some_and(|state| state.iter().all(|exposure| exposure.is_empty()))
        {
            *self.state.library_top_exposures_mut() = None;
        }
    }

    /// A continuous reveal emits one event each time an appearance becomes public.
    fn update_revealed_top(&mut self, owner: PlayerId, top: Option<ObjectId>) -> Option<ObjectId> {
        let previous = self
            .state
            .knowledge
            .library_top_exposure
            .as_ref()
            .and_then(|seats| seats[owner.0].current);
        if previous == top {
            return top;
        }
        // Only a continuous reveal ends when its card returns to the top.
        let shown_before = |object| {
            self.state
                .knowledge
                .library_top_exposure
                .as_ref()
                .is_some_and(|state| state[owner.0].revealed.contains(&object))
        };
        let current = match top {
            Some(object) if shown_before(object) => {
                let appearance = self.latest_appearance(object).expect("library top");
                let transition = self.renew_library_appearance(owner, appearance);
                let renewed = transition.arrival.into_id();
                if let Some(announcement) = self.state.library_top_announcement_mut() {
                    announcement.renew_top(
                        owner,
                        transition.departed.expect("renewed library top").id(),
                        renewed,
                    );
                }
                Some(renewed)
            }
            _ => top,
        };
        let exposure = self.state.library_top_exposure_mut(owner);
        exposure.current = current;
        if let Some(object) = current {
            exposure.revealed.insert(object);
            self.reveal_library_top(owner);
        }
        current
    }

    fn remember_visible_top(&mut self, owner: PlayerId, object: ObjectId, public: bool) {
        let definition = self.state[object].definition_id;
        let knowledge = &self.state.knowledge.known_library[owner.0];
        if knowledge.own.get(&0) == Some(&definition)
            && (!public || knowledge.public.get(&0) == Some(&definition))
            && self.state.knowledge.library_order_pins[owner.0].contains(&object)
        {
            return;
        }
        self.state.library_order_pins_mut(owner).insert(object);
        let knowledge = self.state.known_library_mut(owner);
        if public {
            knowledge.public.insert(0, definition);
            LibraryKnowledge::bound(&mut knowledge.public);
        }
        knowledge.own.insert(0, definition);
        LibraryKnowledge::bound(&mut knowledge.own);
    }

    /// Reserve distinct physical witnesses before dealing a hand or foretold
    /// slots. Lowest-slot witnesses preserve the existing canonical convention.
    pub(crate) fn reserve_library_facts(
        &self,
        owner: PlayerId,
        viewer: PlayerId,
        pool: &mut Vec<ObjectId>,
        commitments: &HiddenCommitments,
    ) -> Option<Vec<(usize, ObjectId)>> {
        if self.inspects_zone(viewer, owner, ZoneType::Library) {
            let reserved: Vec<_> = self.library_from_top(owner).enumerate().collect();
            pool.retain(|object| !self.state.zones.contains(*object, ZoneType::Library, owner));
            return Some(reserved);
        }
        let mut reserved = Vec::new();
        for (position, definition) in self.library_deal_facts(owner, viewer) {
            let original = self.library_from_top(owner).nth(position)?;
            if commitments.pins(original) {
                if let Some(index) = pool.iter().position(|object| *object == original) {
                    pool.remove(index);
                }
                reserved.push((position, original));
                continue;
            }
            let index = pool
                .iter()
                .enumerate()
                .filter(|(_, object)| {
                    self.state[**object].retained_base().0 == definition
                        && !commitments.pins(**object)
                })
                .min_by_key(|(_, object)| object.slot())
                .map(|(index, _)| index)?;
            reserved.push((position, pool.remove(index)));
        }
        Some(reserved)
    }

    pub(in crate::flow) fn library_deal_facts(
        &self,
        owner: PlayerId,
        viewer: PlayerId,
    ) -> BTreeMap<usize, CardDefId> {
        let mut facts = self.library_facts(owner, viewer);
        if self.shares_information(viewer, owner) {
            if let Some(suspended) = &self.state.suspended_decision {
                for (_, objects) in suspended
                    .decisions()
                    .filter_map(Decision::library_inspection)
                    .filter(|(player, _)| *player == owner)
                {
                    facts.extend(self.library_positions_of(owner, objects));
                }
            }
        }
        let pending: Vec<_> = self
            .inspected_library_movers(viewer)
            .into_iter()
            .filter(|object| self.state.zones.contains(*object, ZoneType::Library, owner))
            .collect();
        if !pending.is_empty() {
            facts.extend(self.library_positions_of(owner, &pending));
        }
        if let Some(suspended) = &self.state.suspended_decision {
            for decision in suspended.decisions() {
                if let Decision::ChoosePile {
                    owner: pile_owner,
                    face_up,
                    outcome: crate::flow::decision::PileOutcome::HandOrGraveyard,
                    ..
                } = decision
                {
                    if *pile_owner == owner {
                        facts.extend(self.library_positions_of(owner, face_up));
                    }
                }
            }
        }
        facts
    }

    /// Mix held-out library cards back into the random remainder, then place
    /// exact positions. The returned library runs bottom to top.
    pub(crate) fn place_library_facts(
        mut remainder: Vec<ObjectId>,
        mut pinned: Vec<ObjectId>,
        reserved: Vec<(usize, ObjectId)>,
        rng: &mut impl Rng,
    ) -> Option<Vec<ObjectId>> {
        pinned.retain(|object| !reserved.iter().any(|(_, fixed)| fixed == object));
        if !pinned.is_empty() {
            remainder.extend(pinned);
            remainder.shuffle(rng);
        }
        if reserved.is_empty() {
            return Some(remainder);
        }
        let size = remainder.len() + reserved.len();
        let mut positions = vec![None; size];
        for (from_top, object) in reserved {
            let index = size.checked_sub(from_top + 1)?;
            if positions[index].replace(object).is_some() {
                return None;
            }
        }
        let mut remainder = remainder.into_iter();
        for position in &mut positions {
            if position.is_none() {
                *position = remainder.next();
            }
        }
        positions.into_iter().collect()
    }

    /// Sampling changes the unshared opponent's private deal, so only facts
    /// the sampling viewer received survive in that opponent's private view.
    pub(crate) fn refresh_sampled_library_knowledge(&mut self, viewer: PlayerId) {
        let opponent = PlayerId(1 - viewer.0);
        if !self.shares_information(viewer, opponent) {
            // The viewer's own library was reshuffled by sampling, so what the
            // opponent privately saw of it no longer names these cards.
            self.state.known_library_mut(viewer).opponent = None;
            let public = self.state.knowledge.known_library[opponent.0]
                .public
                .clone();
            // What the viewer privately saw of the opponent's library stays
            // pinned: the sampling did not reshuffle that library.
            let seen = self.state.knowledge.known_library[opponent.0]
                .opponent
                .clone();
            // Rebind surviving facts to the sampled physical witnesses. The
            // displaced opponent's private placements belong to the old deal.
            if self.hypothesized_for.matches(viewer)
                || !self.state.knowledge.library_order_pins[opponent.0].is_empty()
                || !public.is_empty()
                || seen.is_some()
            {
                let mut pins = self.pinned_objects(viewer);
                pins.retain(|object| {
                    self.state
                        .zones
                        .contains(*object, ZoneType::Library, opponent)
                });
                if let Some(suspended) = &self.state.suspended_decision {
                    for (_, objects) in suspended
                        .decisions()
                        .filter_map(Decision::library_inspection)
                        .filter(|(owner, _)| *owner == opponent)
                    {
                        pins.extend_from_slice(objects);
                    }
                }
                pins.extend(self.library_from_top(opponent).enumerate().filter_map(
                    |(rank, object)| {
                        (public.contains_key(&rank)
                            || seen.as_ref().is_some_and(|seen| seen.contains_key(&rank)))
                        .then_some(object)
                    },
                ));
                *self.state.library_order_pins_mut(opponent) = pins.into_iter().collect();
            }
            self.state.known_library_mut(opponent).own = public;
        }
    }

    pub(crate) fn library_knowledge_holds(&self, viewer: PlayerId) -> bool {
        [PlayerId(0), PlayerId(1)].into_iter().all(|owner| {
            self.library_facts(owner, viewer)
                .into_iter()
                .all(|(position, definition)| {
                    self.library_definition_at(owner, position) == Some(definition)
                })
        })
    }

    pub(crate) fn hand_knowledge_holds(&self, owner: PlayerId) -> bool {
        let hand = self.state.zones.zone_objects(ZoneType::Hand, owner);
        self.state.knowledge.known_hand[owner.0]
            .iter()
            .all(|(definition, minimum)| {
                hand.iter()
                    .filter(|object| self.state[**object].definition_id == *definition)
                    .count()
                    >= *minimum as usize
            })
    }

    pub(crate) fn assert_library_knowledge(&self) {
        #[cfg(debug_assertions)]
        for owner in [PlayerId(0), PlayerId(1)] {
            assert!(
                self.hand_knowledge_holds(owner),
                "false known hand minimum for {owner:?}"
            );
            let knowledge = &self.state.knowledge.known_library[owner.0];
            for facts in [&knowledge.public, &knowledge.own]
                .into_iter()
                .chain(knowledge.opponent.as_deref())
            {
                for (position, definition) in facts {
                    assert_eq!(
                        self.library_definition_at(owner, *position),
                        Some(*definition),
                        "false library fact for {owner:?} at {position}"
                    );
                }
            }
        }
    }
}
