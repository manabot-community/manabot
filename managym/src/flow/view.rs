//! Visibility and exact references for a single viewer at one position.
use std::{
    cell::{Cell, OnceCell},
    collections::BTreeMap,
};

use crate::{
    agent::action::AgentError,
    decision_view::VisibleReference,
    flow::{
        cast_permission::{FaceDownExile, FaceDownViewer},
        decision::Decision,
        game::Game,
        proposed_event::LibraryDeparture,
        selection_sampling::HiddenCommitments,
        statics::{BoardFeature, LibraryTopAccess},
    },
    state::{
        card::CardDefId,
        effect::Modification,
        game_object::{ObjectId, PlayerId, PublicId, Target},
        knowledge::LibraryKnowledge,
        stack_object::StackObject,
        zone::ZoneType,
    },
};

/// A target's exact viewer reference. A stack entry carries its own ID;
/// its source remains available independently through the entry.
pub(crate) struct VisibleTarget<'a> {
    pub(crate) reference: VisibleReference,
    pub(crate) stack: Option<&'a StackObject>,
}

/// Exact objects exposed in otherwise hidden zones. The immutable game borrow
/// limits sharing to one position; individual zone reads need only their own evidence.
pub struct View<'a> {
    pub(crate) game: &'a Game,
    pub(crate) viewer: PlayerId,
    checked_exile: Cell<bool>,
    face_down: OnceCell<Vec<Option<&'a FaceDownExile>>>,
    public: OnceCell<Vec<ObjectId>>,
    opponent_hand: OnceCell<Vec<ObjectId>>,
    libraries: [OnceCell<Vec<ObjectId>>; 2],
    pinned: OnceCell<Vec<ObjectId>>,
}

impl View<'_> {
    fn exile_hidden(&self, record: &FaceDownExile) -> bool {
        let permitted = |player| {
            self.shares(player)
                && record
                    .condition
                    .as_ref()
                    .is_none_or(|condition| self.game.check_static_condition(condition, player))
        };
        !match &record.viewer {
            None => false,
            Some(FaceDownViewer::Player(player)) => permitted(*player),
            Some(FaceDownViewer::Source { viewers, .. }) => viewers.iter().copied().any(permitted),
        }
    }

    pub(crate) fn hides_exiled_card(&self, object: ObjectId) -> bool {
        let state = &self.game.state;
        let records = &state.knowledge.face_down_exile;
        // A single lookup or a short list costs less than building the index.
        if records.len() <= 16 || !self.checked_exile.replace(true) {
            return self
                .game
                .face_down_record(object)
                .is_some_and(|record| self.exile_hidden(record));
        }
        // Keep the first record for each live appearance (CR 400.7, 406.3).
        let index = self.face_down.get_or_init(|| {
            let mut index = vec![None; state.objects.len()];
            for record in records {
                if state.live(record.object).is_some() {
                    index[record.object.slot()].get_or_insert(record);
                }
            }
            index
        });
        index[object.slot()]
            .is_some_and(|record| record.object == object && self.exile_hidden(record))
    }

    pub(crate) fn public(&self) -> &[ObjectId] {
        self.public
            .get_or_init(|| self.game.pending_public_objects())
    }

    pub(crate) fn opponent_hand(&self) -> &[ObjectId] {
        self.opponent_hand.get_or_init(|| self.read_opponent_hand())
    }

    // Hands and libraries contain only their owner's cards (CR 400.3).
    // Check the appearance before reading its owner (CR 400.7).
    fn in_owned_zone(&self, object: ObjectId, zone: ZoneType, owner: PlayerId) -> bool {
        let state = &self.game.state;
        let present = state.zones.zone_of(object) == Some(zone) && state[object].owner == owner;
        debug_assert_eq!(present, state.zones.contains(object, zone, owner));
        present
    }

    // A zone-only read need not materialize and sort every public object.
    fn filtered_public(&self, keep: impl Fn(&ObjectId) -> bool) -> Vec<ObjectId> {
        if let Some(public) = self.public.get() {
            public.iter().copied().filter(keep).collect()
        } else {
            self.game
                .pending_public_object_iter()
                .filter(keep)
                .collect()
        }
    }

    /// Exact opponent hand objects the viewer can see at this decision.
    /// A remembered name alone gives no permission to identify a hand slot.
    fn read_opponent_hand(&self) -> Vec<ObjectId> {
        let game = self.game;
        let viewer = self.viewer;
        let owner = PlayerId(1 - viewer.0);
        let hand = game.state.zones.zone_objects(ZoneType::Hand, owner);
        if hand.is_empty() {
            return Vec::new();
        }
        if self.sees_entire_hand(owner) {
            return hand.to_vec();
        }
        let in_hand = |&object: &ObjectId| self.in_owned_zone(object, ZoneType::Hand, owner);
        let mut exposed = self.filtered_public(in_hand);
        let decisions = game
            .state
            .suspended_decision
            .iter()
            .flat_map(|suspended| suspended.decisions());
        for decision in decisions {
            if !self.shares(decision.player()) {
                continue;
            }
            if matches!(decision, Decision::DiscardFromRevealedHand { owner: revealed, .. } if *revealed == owner)
            {
                exposed.extend(
                    game.revealed_hand_objects(decision)
                        .into_iter()
                        .filter(in_hand),
                );
                continue;
            }
            if let Decision::SelectObjects { candidates, .. } = decision {
                // The offers name these cards to whoever picks among them.
                exposed.extend(candidates.iter().copied().filter(in_hand));
            }
            exposed.extend(decision.revealed_objects().iter().copied().filter(in_hand));
        }
        if exposed.len() > 1 {
            exposed.sort_unstable();
            exposed.dedup();
        }
        exposed
    }

    /// Exact library objects visible now. Remembered positions provide a
    /// definition, while a current inspection exposes the object itself.
    pub(crate) fn library(&self, owner: PlayerId) -> &[ObjectId] {
        self.libraries[owner.0].get_or_init(|| self.read_library(owner))
    }

    fn read_library(&self, owner: PlayerId) -> Vec<ObjectId> {
        let game = self.game;
        let library = game.state.zones.zone_objects(ZoneType::Library, owner);
        if library.is_empty() {
            return Vec::new();
        }
        if self.inspects_zone(owner, ZoneType::Library) {
            let mut exposed = library.to_vec();
            exposed.sort_unstable();
            return exposed;
        }

        let in_library = |&object: &ObjectId| self.in_owned_zone(object, ZoneType::Library, owner);
        let mut exposed = Vec::new();
        if let Some(suspended) = &game.state.suspended_decision {
            exposed = self.filtered_public(in_library);
            for decision in suspended.decisions() {
                // Public piles and reveals are already included above. The
                // chooser and inspector can share that very same slice.
                let public = decision.publicly_revealed();
                let chosen = if self.shares(decision.player()) {
                    decision.revealed_objects()
                } else {
                    &[]
                };
                if !std::ptr::eq(chosen, public) {
                    exposed.extend(chosen.iter().copied().filter(in_library));
                }
                if let Some((inspector, objects)) = decision.library_inspection() {
                    if self.shares(inspector)
                        && !std::ptr::eq(objects, public)
                        && !std::ptr::eq(objects, chosen)
                    {
                        exposed.extend(objects.iter().copied().filter(in_library));
                    }
                }
            }
            exposed.extend(
                self.inspected_library_movers()
                    .into_iter()
                    .filter(in_library),
            );
        }
        if self.sees_library_top(owner) {
            exposed.extend(library.last().copied());
        }
        if exposed.len() > 1 {
            exposed.sort_unstable();
            exposed.dedup();
        }
        exposed
    }

    pub(crate) fn pinned_objects(&self) -> Vec<ObjectId> {
        let mut pinned = self.public().to_vec();
        pinned.extend(self.known_captures());
        pinned.extend_from_slice(self.opponent_hand());
        for owner in [self.viewer, PlayerId(1 - self.viewer.0)] {
            pinned.extend_from_slice(self.library(owner));
        }
        pinned.sort_unstable();
        pinned.dedup();
        pinned
    }

    /// `owner`'s cards that `viewer` cannot see: the library, face-down
    /// exile, hidden manifests and, for an opponent, the hand including known
    /// cards. Pinned library cards stay in place. Face-down objects contribute
    /// their retained printings.
    pub fn unseen_objects(&self, owner: PlayerId) -> Vec<ObjectId> {
        let pins = self.pinned.get_or_init(|| self.pinned_objects());
        self.unseen_with_pins(owner, pins)
    }
}

impl Game {
    /// Borrow the information available to one player at this position.
    pub fn view(&self, viewer: PlayerId) -> Result<View<'_>, AgentError> {
        if viewer.0 >= self.state.players.len() {
            return Err(AgentError("viewer must name a player".into()));
        }
        Ok(self.view_for_seat(viewer))
    }

    /// For an engine seat already selected from the game.
    pub(crate) fn view_for_seat(&self, viewer: PlayerId) -> View<'_> {
        debug_assert!(viewer.0 < self.state.players.len());
        View {
            game: self,
            viewer,
            checked_exile: Cell::new(false),
            face_down: OnceCell::new(),
            public: OnceCell::new(),
            opponent_hand: OnceCell::new(),
            libraries: Default::default(),
            pinned: OnceCell::new(),
        }
    }
}

impl<'a> View<'a> {
    pub(crate) fn permanent_chosen<'b>(
        &'b self,
        permanent: &'b crate::state::permanent::Permanent,
    ) -> Option<&'b crate::state::permanent::ValueChoice> {
        permanent.chosen.as_deref().or_else(|| {
            self.game
                .state
                .knowledge
                .secret_choice(permanent.object)
                .filter(|choice| self.shares(choice.chooser))
                .map(|choice| choice.value.as_ref())
        })
    }

    pub(crate) fn frame_references(
        &self,
        effect: crate::flow::decision::FrameRef<'_>,
        parent: Option<&[VisibleReference]>,
    ) -> Vec<VisibleReference> {
        let mut remembered = Vec::with_capacity(effect.scope().remembered.len());
        let suffix = effect.new_captures();
        if suffix.len() < effect.scope().remembered.len() {
            remembered.extend_from_slice(parent.unwrap_or_default());
        }
        debug_assert_eq!(
            remembered.len() + suffix.len(),
            effect.scope().remembered.len()
        );
        remembered.extend(suffix.iter().map(|b| self.reference(b.object)));
        remembered
    }

    pub(crate) fn sees_printing(&self, object: ObjectId) -> bool {
        let reference = self.reference(object);
        // A face-up copy of a nameless permanent still has a physical printing.
        // A face-down permanent's public identity alone reveals no printing.
        reference.definition.is_some()
            || (reference.object.is_some() && !self.game.state[object].is_face_down())
    }

    pub(crate) fn reference(&self, object: ObjectId) -> VisibleReference {
        self.live_reference(object)
            .unwrap_or_else(|| VisibleReference {
                definition: self
                    .game
                    .object_lki(object)
                    .and_then(|lki| lki.definition_id.catalog_id())
                    .map(|id| id.0),
                ..VisibleReference::default()
            })
    }

    /// Only departed objects need last known information. A hidden live object
    /// has an empty reference so it never falls through to departure history.
    pub(crate) fn live_reference(&self, object: ObjectId) -> Option<VisibleReference> {
        let (game, viewer) = (self.game, self.viewer);
        if game.state.live(object).is_none() {
            let card = game.state.card_id(object).filter(|card| {
                let owner = game.state.cards[*card].owner;
                game.outside_game_card(owner, object).is_some()
                    && (owner == viewer || game.revealed_outside_game().contains(&object))
            })?;
            let card = &game.state.cards[card];
            return Some(VisibleReference {
                object: Some(card.public_id.0 as i32),
                definition: Some(card.definition.0),
                player: None,
            });
        }
        let record = &game.state[object];
        let zone = game.state.zones.zone_of(object);
        // Ordinary visibility needs no walk of retained event batches. Only
        // otherwise hidden objects need the prospective-entry permission.
        let visible = matches!(
            zone,
            Some(ZoneType::Battlefield | ZoneType::Graveyard | ZoneType::Stack)
        ) || match zone {
            Some(ZoneType::Command) => self.command_visible(object),
            Some(ZoneType::Exile) => !self.hides_exiled_card(object),
            Some(ZoneType::Hand) => {
                self.shares(record.owner) || self.opponent_hand().contains(&object)
            }
            Some(ZoneType::Library) => self.library(record.owner).binary_search(&object).is_ok(),
            _ => false,
        };
        if !visible && self.public().binary_search(&object).is_err() {
            return Some(VisibleReference::default());
        }
        let permanent = game
            .state
            .permanent_of(object)
            .and_then(|id| game.state.permanents[id].as_ref());
        // A face-down spell is named by its stack entry, and only its
        // controller may look at the card (CR 708.4, 708.5).
        let spell = if record.is_face_down() {
            game.spell_on_stack(object)
        } else {
            None
        };
        Some(VisibleReference {
            object: Some(
                permanent
                    .map(|p| p.id)
                    .or(spell.map(|spell| spell.id))
                    .unwrap_or(record.id)
                    .0 as i32,
            ),
            definition: permanent
                .map_or_else(
                    || match spell {
                        _ if zone == Some(ZoneType::Command) => {
                            record.retained_base().0.catalog_id()
                        }
                        Some(spell) if self.shares(spell.controller) => {
                            record.retained_base().0.catalog_id()
                        }
                        _ => record.definition_id.catalog_id(),
                    },
                    |p| self.observed_permanent_definition(p),
                )
                .map(|id| id.0),
            player: None,
        })
    }

    /// Use the observed object ID (including a face-down alias) for a visible focus row.
    pub(crate) fn focus_id(&self, object: ObjectId) -> Option<PublicId> {
        self.live_reference(object)?
            .object
            .map(|_| self.game.observed_object_id(object))
    }

    /// A resolving ability keeps its stack row after its source leaves view (CR 113.7a).
    pub(crate) fn source_focus(&self, source: Option<ObjectId>) -> Option<PublicId> {
        source.and_then(|object| {
            self.focus_id(object)
                .or_else(|| self.game.resolving_abilities().next_back())
        })
    }

    pub(crate) fn object_reference(&self, object_id: ObjectId) -> VisibleReference {
        self.game
            .state
            .object(object_id)
            .map(|_| self.reference(object_id))
            .unwrap_or_default()
    }

    pub(crate) fn target(&self, target: Target) -> VisibleTarget<'a> {
        let game = self.game;
        let stack = if matches!(target, Target::StackSpell(_) | Target::StackAbility(_)) {
            game.stack_index_of(target)
                .map(|index| &game.state.stack_objects[index])
        } else {
            None
        };
        let reference = match target {
            Target::Player(player) => VisibleReference::player(player.0),
            // A departed permanent keeps its public definition (CR 603.10a).
            Target::Permanent(id) => match game.permanent_object(id) {
                Some(object) => self.reference(object),
                None => VisibleReference::definition(
                    game.departed_permanent_lki(id).map(|lki| lki.definition_id),
                ),
            },
            Target::StackSpell(_) | Target::StackAbility(_) => match stack {
                Some(entry) => VisibleReference {
                    object: Some(entry.id().0 as i32),
                    definition: entry
                        .source_definition_id()
                        .and_then(|id| id.catalog_id())
                        .map(|id| id.0),
                    player: None,
                },
                // A departed spell keeps its public definition (CR 608.2h).
                None => VisibleReference::definition(match target {
                    Target::StackSpell(object) => game
                        .state
                        .spell_lki
                        .get(&object)
                        .map(|spell| spell.definition_id),
                    _ => None,
                }),
            },
            Target::GraveyardCard(object) => self.reference(object),
            Target::ExiledCard(object) => game
                .state
                .discarded_card_now(object)
                .map(|current| self.reference(current))
                .unwrap_or_default(),
        };
        VisibleTarget { reference, stack }
    }
}

impl<'a> View<'a> {
    /// A controller sees what the controlled player may see in the game.
    /// Outside-game cards are deliberately excluded at their own authority.
    pub(crate) fn shares(&self, player: PlayerId) -> bool {
        self.viewer == player || self.game.decision_controller(player) == self.viewer
    }

    /// Controlling a search grants the controller its private inspection.
    pub(crate) fn can_inspect_selection(&self, decision: &Decision) -> bool {
        match decision
            .own_library_searcher()
            .and_then(|searcher| self.game.library_search_controller(searcher))
        {
            Some(controller) => self.viewer == controller,
            None => self.shares(decision.player()),
        }
    }

    /// A library search may include public cards. Neither references nor
    /// grouping of identical copies may disclose picks while it is pending.
    pub(crate) fn hides_search_picks(&self, decision: &Decision) -> bool {
        matches!(decision, Decision::SelectObjects { from: Some(domain), .. }
            if domain.whole_zones().len() > 1 && domain.library_zone().is_some())
            && !self.can_inspect_selection(decision)
    }

    /// Temporary native permission to inspect another player's hidden zones.
    /// It ends with the search instruction and never depends on deck disclosure.
    pub(crate) fn searches_private_zones(&self, owner: PlayerId) -> bool {
        self.game
            .state
            .suspended_decision
            .as_ref()
            .is_some_and(|suspended| {
                suspended.decisions().any(|decision| {
                    matches!(decision, Decision::SearchNamed { owner: searched, .. }
                    if *searched == owner && self.can_inspect_selection(decision))
                })
            })
    }

    /// A whole-zone inspection pins that zone while its caller is suspended.
    /// A library-only selection grants no access to the opponent's hand.
    pub(crate) fn inspects_zone(&self, owner: PlayerId, zone: ZoneType) -> bool {
        matches!(zone, ZoneType::Hand | ZoneType::Library)
            && (self.searches_private_zones(owner)
                || self.game.state
                    .suspended_decision
                    .as_ref()
                    .is_some_and(|suspended| {
                        suspended.decisions().any(|decision| {
                            matches!(decision, Decision::SelectObjects { from: Some(domain), .. }
                                if domain.whole_zones().iter().any(|source| source.owner == owner && source.zone == zone)
                                    && self.can_inspect_selection(decision))
                                || matches!(decision, Decision::ExileLinked { player, owner: target_owner, zone: target_zone, .. }
                                    if *target_owner == owner && *target_zone == zone
                                        && self.shares(*player))
                        })
                    }))
    }

    pub(crate) fn sees_entire_hand(&self, owner: PlayerId) -> bool {
        self.shares(owner)
            || self.reveals_opponent_hand()
            || self.inspects_zone(owner, ZoneType::Hand)
    }

    pub(super) fn reveals_opponent_hand(&self) -> bool {
        if !self.game.may_have_board_feature(BoardFeature::Visibility) {
            return false;
        }
        self.game
            .player_has(self.viewer, &Modification::SeesOpponentsHands)
            || self.game.player_has(
                self.game.next_player(self.viewer),
                &Modification::HandRevealed,
            )
    }

    pub(crate) fn drawn_this_turn(&self, object: ObjectId) -> bool {
        self.game.state.turn.drawn_this_turn.contains(&object)
            && self.shares(self.game.state[object].owner)
    }

    pub(crate) fn sees_library_top(&self, owner: PlayerId) -> bool {
        match self.game.library_top_access_for(owner) {
            LibraryTopAccess::Public => true,
            LibraryTopAccess::Controller => self.shares(owner),
            LibraryTopAccess::Hidden => false,
        }
    }

    /// CR 708.5: whether `viewer`, or a seat whose information they share,
    /// may look at the face-down creature `permanent`.
    pub(crate) fn looks_at_opponent_face_down_creature(
        &self,
        permanent: &crate::state::permanent::Permanent,
    ) -> bool {
        if !self.game.may_have_board_feature(BoardFeature::Visibility) {
            return false;
        }
        let may_look = (0..self.game.state.players.len()).any(|seat| {
            let seat = PlayerId(seat);
            seat != permanent.controller
                && self.shares(seat)
                && self
                    .game
                    .player_has(seat, &Modification::LookAtOpponentFaceDownCreatures)
        });
        may_look
            && self
                .game
                .lookup_current_permanent(permanent.object)
                .is_ok_and(|id| self.game.characteristics(id).is_creature())
    }

    /// The definition `viewer` may learn for a battlefield permanent: what
    /// `observed_source_definition` publishes, plus the printing behind a
    /// face-down permanent when the viewer may look at it (CR 708.5), while
    /// turning it face up shows it, or after the game ends (CR 708.9).
    pub(crate) fn observed_permanent_definition(
        &self,
        permanent: &crate::state::permanent::Permanent,
    ) -> Option<CardDefId> {
        let object = &self.game.state[permanent.object];
        if !object.is_face_down() {
            return self.game.observed_source_definition(permanent.object);
        }
        if self.game.is_game_over() {
            return object.retained_base().0.catalog_id();
        }
        // Announcing the special action shows the creature and its cost
        // before the controller chooses which mana to spend.
        let showing = self.game.state.suspended_decision.as_ref().is_some_and(|pending| {
            matches!(pending.execution.root, super::decision::RootCompletion::TurnFaceUp { object, .. } if object == permanent.object)
        }) || matches!(
            self.game.pending_choice,
            Some(super::game::PendingChoice::TurnFaceUpX { object, .. }) if object == permanent.object
        );
        (showing
            || self.shares(permanent.controller)
            || self.looks_at_opponent_face_down_creature(permanent))
        .then(|| object.retained_base().0)
    }

    pub(crate) fn command_visible(&self, object: ObjectId) -> bool {
        let record = &self.game.state[object];
        !record.is_face_down() || record.owner == self.viewer
            // CR 702.106e reveals the choice without turning the card face up.
            || (self.game.is_game_over() && self.game.state.format.as_ref().is_none_or(|rules| rules.reveal_command_at_end)
                && record.is_conspiracy_card())
    }

    /// `owner`'s face-down exiled cards hidden from `viewer`, in exile
    /// order. The sampler further excludes exact captured subjects.
    pub(crate) fn hidden_face_down_exile(&self, owner: PlayerId) -> Vec<ObjectId> {
        self.game
            .state
            .zones
            .zone_objects(ZoneType::Exile, owner)
            .iter()
            .copied()
            .filter(|object| self.hides_exiled_card(*object))
            .collect()
    }

    /// Whether `viewer` knows `owner`'s main deck and sideboard: always its
    /// own, and the opponent's when that decklist is open.
    pub(crate) fn decklist_known(&self, owner: PlayerId) -> bool {
        owner == self.viewer || self.game.state.disclosure.is_open()
    }

    /// Public minimum counts. These never identify individual hand slots.
    pub(crate) fn known_hand(&self, owner: PlayerId) -> &'a BTreeMap<CardDefId, u32> {
        &self.game.state.knowledge.known_hand[owner.0]
    }

    pub(crate) fn library_facts(&self, owner: PlayerId) -> BTreeMap<usize, CardDefId> {
        let knowledge = &self.game.state.knowledge.known_library[owner.0];
        let mut facts = knowledge.public.clone();
        let visible_top = self
            .sees_library_top(owner)
            .then(|| self.game.library_definition_at(owner, 0))
            .flatten();
        if self.shares(owner) {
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

    pub(in crate::flow) fn library_deal_facts(
        &self,
        owner: PlayerId,
    ) -> BTreeMap<usize, CardDefId> {
        let mut facts = self.library_facts(owner);
        if self.shares(owner) {
            if let Some(suspended) = &self.game.state.suspended_decision {
                for (_, objects) in suspended
                    .decisions()
                    .filter_map(Decision::library_inspection)
                    .filter(|(player, _)| *player == owner)
                {
                    facts.extend(self.game.library_positions_of(owner, objects));
                }
            }
        }
        let pending: Vec<_> = self
            .inspected_library_movers()
            .into_iter()
            .filter(|object| {
                self.game
                    .state
                    .zones
                    .contains(*object, ZoneType::Library, owner)
            })
            .collect();
        if !pending.is_empty() {
            facts.extend(self.game.library_positions_of(owner, &pending));
        }
        if let Some(suspended) = &self.game.state.suspended_decision {
            for decision in suspended.decisions() {
                if let Decision::ChoosePile {
                    owner: pile_owner,
                    face_up,
                    outcome: crate::flow::decision::PileOutcome::HandOrGraveyard,
                    ..
                } = decision
                {
                    if *pile_owner == owner {
                        facts.extend(self.game.library_positions_of(owner, face_up));
                    }
                }
            }
        }
        facts
    }

    /// Reserve distinct physical witnesses before dealing a hand or foretold
    /// slots. Lowest-slot witnesses preserve the existing canonical convention.
    pub(crate) fn reserve_library_facts(
        &self,
        owner: PlayerId,
        pool: &mut Vec<ObjectId>,
        commitments: &HiddenCommitments,
    ) -> Option<Vec<(usize, ObjectId)>> {
        if self.inspects_zone(owner, ZoneType::Library) {
            let reserved: Vec<_> = self.game.library_from_top(owner).enumerate().collect();
            pool.retain(|object| {
                !self
                    .game
                    .state
                    .zones
                    .contains(*object, ZoneType::Library, owner)
            });
            return Some(reserved);
        }
        let mut reserved = Vec::new();
        for (position, definition) in self.library_deal_facts(owner) {
            let original = self.game.library_from_top(owner).nth(position)?;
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
                    self.game.state[**object].retained_base().0 == definition
                        && !commitments.pins(**object)
                })
                .min_by_key(|(_, object)| object.slot())
                .map(|(index, _)| index)?;
            reserved.push((position, pool.remove(index)));
        }
        Some(reserved)
    }

    pub(crate) fn library_knowledge_holds(&self) -> bool {
        [PlayerId(0), PlayerId(1)].into_iter().all(|owner| {
            self.library_facts(owner)
                .into_iter()
                .all(|(position, definition)| {
                    self.game.library_definition_at(owner, position) == Some(definition)
                })
        })
    }

    /// Still-live captures whose exact subject is known to this viewer.
    pub(crate) fn known_captures(&self) -> impl Iterator<Item = ObjectId> + 'a {
        let (game, viewer) = (self.game, self.viewer);
        game.captured_bindings()
            .filter(move |binding| {
                binding.known_to[viewer.0]
                    && game.state.live(binding.object) == Some(binding.object)
            })
            .map(|binding| binding.object)
    }

    /// Library cards a pending batch moves after a private choice from a
    /// looked-at prefix (`LibraryDeparture::Inspected`) whose chooser shares
    /// information with `viewer`. They stay exact while replacements resolve.
    pub(crate) fn inspected_library_movers(&self) -> Vec<ObjectId> {
        let Some(suspended) = &self.game.state.suspended_decision else {
            return Vec::new();
        };
        let mut movers = Vec::new();
        for (frame, _) in suspended.callers() {
            let Some(batch) = frame.batch.as_ref() else {
                continue;
            };
            if !self.shares(frame.actor) {
                continue;
            }
            for (object, from, _, entry) in batch.pending_movers() {
                if from == ZoneType::Library
                    && entry.library_departure == LibraryDeparture::Inspected
                {
                    movers.push(object);
                }
            }
        }
        if movers.is_empty() {
            return movers;
        }
        self.game.live_sorted(movers.into_iter())
    }
}

#[test]
fn mixed_reveals_expose_only_current_appearances_in_each_owners_zone() {
    use crate::state::player::PlayerConfig;

    let players = ["a", "b"].map(|name| PlayerConfig::new(name, [("Mountain".into(), 20)].into()));
    let mut game = Game::new(Vec::from(players), 7, false);
    game.keep_opening_hands();
    let [a, b] = [PlayerId(0), PlayerId(1)];
    let old = game.state.zones.top(ZoneType::Library, a).unwrap();
    game.reveal_cards(&[old]);
    game.shuffle_library(a);
    assert_eq!(game.state.zones.zone_of(old), None);

    // A suspended chooser can still hold the pre-shuffle reference.
    let [first, second] = [a, b].map(|p| game.state.zones.top(ZoneType::Library, p).unwrap());
    let [mine, theirs] = [a, b].map(|p| game.state.zones.top(ZoneType::Hand, p).unwrap());
    game.suspend_rule_decision(Decision::OpponentSplitsRevealed {
        player: a,
        owner: b,
        revealed: vec![old, second, mine, first, theirs],
        chosen: Vec::new(),
        remaining: 1,
        effects: Vec::new(),
    });
    for (viewer, opponent_card) in [(a, theirs), (b, mine)] {
        let view = game.view_for_seat(viewer);
        let cached = game.view_for_seat(viewer);
        assert!(!cached.public().contains(&old));
        assert_eq!(cached.library(a), view.library(a));
        assert_eq!(cached.library(b), view.library(b));
        assert_eq!(cached.opponent_hand(), view.opponent_hand());
        assert_eq!(view.library(a), [first]);
        assert_eq!(view.library(b), [second]);
        assert_eq!(view.opponent_hand(), [opponent_card]);
    }
}
