//! Visibility and exact references for a single viewer at one position.
use std::cell::{Cell, OnceCell};

use crate::{
    decision_view::VisibleReference,
    flow::{cast_permission::FaceDownExile, decision::Decision, game::Game},
    state::{
        game_object::{ObjectId, PlayerId, PublicId, Target},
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
pub(crate) struct View<'a> {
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
    pub(crate) fn hides_exiled_card(&self, object: ObjectId) -> bool {
        let state = &self.game.state;
        let records = &state.knowledge.face_down_exile;
        // A single lookup or a short list costs less than building the index.
        if records.len() <= 16 || !self.checked_exile.replace(true) {
            return self.game.hides_face_down_exile(object, self.viewer);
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
        index[object.slot()].is_some_and(|record| {
            record.object == object && record.hidden_from(self.game, self.viewer)
        })
    }

    pub(crate) fn public(&self) -> &[ObjectId] {
        self.public
            .get_or_init(|| self.game.pending_public_objects())
    }

    pub(crate) fn opponent_hand(&self) -> &[ObjectId] {
        self.opponent_hand.get_or_init(|| self.read_opponent_hand())
    }

    /// Exact opponent hand objects the viewer can see at this decision.
    /// A remembered name alone gives no permission to identify a hand slot.
    fn read_opponent_hand(&self) -> Vec<ObjectId> {
        let game = self.game;
        let viewer = self.viewer;
        let owner = PlayerId(1 - viewer.0);
        let hand = game.state.zones.zone_objects(ZoneType::Hand, owner);
        if game.sees_entire_hand(viewer, owner) {
            return hand.to_vec();
        }
        let mut exposed = self.public().to_vec();
        let decisions = game
            .state
            .suspended_decision
            .iter()
            .flat_map(|suspended| suspended.decisions());
        for decision in decisions {
            if !game.shares_information(viewer, decision.player()) {
                continue;
            }
            if matches!(decision, Decision::DiscardFromRevealedHand { owner: revealed, .. } if *revealed == owner)
            {
                exposed.extend(game.revealed_hand_objects(decision));
            } else if let Decision::SelectObjects { candidates, .. } = decision {
                // The offers name these cards to whoever picks among them.
                exposed.extend(candidates);
                exposed.extend(decision.revealed_objects());
            } else {
                exposed.extend(decision.revealed_objects());
            }
        }
        exposed.retain(|object| hand.contains(*object));
        exposed.sort_unstable();
        exposed.dedup();
        exposed
    }

    /// Exact library objects visible now. Remembered positions provide a
    /// definition, while a current inspection exposes the object itself.
    pub(crate) fn library(&self, owner: PlayerId) -> &[ObjectId] {
        self.libraries[owner.0].get_or_init(|| self.read_library(owner))
    }

    fn read_library(&self, owner: PlayerId) -> Vec<ObjectId> {
        let game = self.game;
        let viewer = self.viewer;
        let library = game.state.zones.zone_objects(ZoneType::Library, owner);
        if game.inspects_zone(viewer, owner, ZoneType::Library) {
            let mut exposed = library.to_vec();
            exposed.sort_unstable();
            return exposed;
        }

        let mut exposed = Vec::new();
        if game.sees_library_top(viewer, owner) {
            exposed.extend(library.last().copied());
        }
        if let Some(suspended) = &game.state.suspended_decision {
            exposed.extend_from_slice(self.public());
            for decision in suspended.decisions() {
                exposed.extend(decision.public_pile_objects());
                if game.shares_information(viewer, decision.player()) {
                    exposed.extend(decision.revealed_objects());
                }
                if let Some((inspector, objects)) = decision.library_inspection() {
                    if game.shares_information(viewer, inspector) {
                        exposed.extend(objects);
                    }
                }
            }
            exposed.extend(game.inspected_library_movers(viewer));
            exposed.retain(|object| library.contains(*object));
        }
        exposed.sort_unstable();
        exposed.dedup();
        exposed
    }

    pub(super) fn collect_pins(&self) -> Vec<ObjectId> {
        let mut pinned = self.public().to_vec();
        pinned.extend(self.game.known_captures(self.viewer));
        pinned.extend_from_slice(self.opponent_hand());
        for owner in [self.viewer, PlayerId(1 - self.viewer.0)] {
            pinned.extend_from_slice(self.library(owner));
        }
        pinned.sort_unstable();
        pinned.dedup();
        pinned
    }

    pub(crate) fn unseen_objects(&self, owner: PlayerId) -> Vec<ObjectId> {
        let pins = self.pinned.get_or_init(|| self.collect_pins());
        super::selection_sampling::unseen_objects(self.game, owner, self.viewer, pins)
    }
}

impl Game {
    pub(crate) fn view_for_seat(&self, viewer: PlayerId) -> View<'_> {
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
    pub(crate) fn frame_references(
        &self,
        effect: &crate::flow::decision::EffectFrame,
        parent: Option<&[VisibleReference]>,
    ) -> Vec<VisibleReference> {
        let mut remembered = Vec::with_capacity(effect.remembered.len());
        let suffix = effect.new_captures();
        if suffix.len() < effect.remembered.len() {
            remembered.extend_from_slice(parent.unwrap_or_default());
        }
        debug_assert_eq!(remembered.len() + suffix.len(), effect.remembered.len());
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
        let (game, viewer) = (self.game, self.viewer);
        if game.state.live(object).is_none() {
            if let Some(card) = game.state.card_id(object).filter(|card| {
                let owner = game.state.cards[*card].owner;
                game.outside_game_card(owner, object).is_some()
                    && (owner == viewer || game.revealed_outside_game().contains(&object))
            }) {
                let card = &game.state.cards[card];
                return VisibleReference {
                    object: Some(card.public_id.0 as i32),
                    definition: Some(card.definition.0),
                    player: None,
                };
            }
            return VisibleReference {
                definition: game
                    .object_lki(object)
                    .and_then(|lki| lki.definition_id.catalog_id())
                    .map(|id| id.0),
                ..VisibleReference::default()
            };
        }
        let record = &game.state[object];
        let zone = game.state.zones.zone_of(object);
        // Ordinary visibility needs no walk of retained event batches. Only
        // otherwise hidden objects need the prospective-entry permission.
        let visible = matches!(
            zone,
            Some(ZoneType::Battlefield | ZoneType::Graveyard | ZoneType::Stack)
        ) || match zone {
            Some(ZoneType::Command) => game.command_visible(object, viewer),
            Some(ZoneType::Exile) => !self.hides_exiled_card(object),
            Some(ZoneType::Hand) => {
                game.shares_information(viewer, record.owner)
                    || self.opponent_hand().contains(&object)
            }
            Some(ZoneType::Library) => self.library(record.owner).binary_search(&object).is_ok(),
            _ => false,
        };
        if !visible && self.public().binary_search(&object).is_err() {
            return VisibleReference::default();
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
        VisibleReference {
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
                        Some(spell) if game.shares_information(viewer, spell.controller) => {
                            record.retained_base().0.catalog_id()
                        }
                        _ => record.definition_id.catalog_id(),
                    },
                    |p| game.observed_permanent_definition(viewer, p),
                )
                .map(|id| id.0),
            player: None,
        }
    }

    /// Use the observed object ID (including a face-down alias) for a visible focus row.
    pub(crate) fn focus_id(&self, object: ObjectId) -> Option<PublicId> {
        self.reference(object)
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
