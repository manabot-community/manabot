//! The world's one immutable card catalog.
//!
//! A [`ContentPack`] maps card names and token and emblem keys to dense [`CardDefId`]s
//! and their [`ObjectDefinition`] rows. A process holds one ([`default_content_pack`]):
//! every card, token and emblem definition in `managym-cards` plus the rules fixtures, in
//! name order, with each double-faced card's back face right after its front and meld results
//! at the end. It also provides the linked set and booster printing indexes.
//! Cards resolve by name; tokens and emblems resolve by their definition keys. Every
//! match, authored setup and search fork runs on it. Its digest and manifest
//! name the world's cards for derived consumers (the world identity, learning
//! catalogs, checkpoints).

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, OnceLock},
};

#[cfg(test)]
use managym_cards as _;

use super::fixtures;
use super::names::{NameCandidate, NameVocabulary};
use crate::agent::observation::KeywordData;
use crate::allocator::immortal;
use crate::compiler::{self, CompiledFace};
use crate::flow::history_reads::HistoryMask;
use crate::state::{
    ability::{ContextMask, PaymentCost},
    card::{
        AdditionalCost, CardDefId, CardDefinition, CardSets, EmblemDefinition, InsetSpell,
        MeldResultDefinition, ObjectDefinition, PrintedCharacteristics, SpellProfile,
        TokenDefinition,
    },
    dungeon::{DungeonDefinition, DungeonId, DungeonRoomDefinition},
    game_object::{
        CopiableValues, Object, ObjectKind, Orientation, PermanentLki, PlayerId, PublicId,
        TransformingFaces,
    },
};

pub const CONTENT_PACK_SCHEMA_VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct ContentPackDefinitionManifest {
    pub card_def_id: CardDefId,
    /// The definition's key when assigned.
    /// With the name it identifies the row: two tokens may share a name.
    pub key: Option<String>,
    pub registry_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct ContentPackManifest {
    pub schema_version: u32,
    pub content_digest: String,
    pub definitions: Vec<ContentPackDefinitionManifest>,
}

/// What part of the game a catalog row defines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DefinitionKind {
    Card,
    BackFace,
    /// The back face of a transforming token (CR 111.10i).
    TokenBackFace,
    MeldResult,
    Token,
    Emblem,
}

/// Printed geometry. Only a double-faced front points to a second row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardLayout {
    Single,
    Transforming(CardDefId),
    Modal(CardDefId),
    Split,
    Adventure,
}

impl CardLayout {
    fn back(self) -> Option<CardDefId> {
        match self {
            Self::Transforming(back) | Self::Modal(back) => Some(back),
            Self::Single | Self::Split | Self::Adventure => None,
        }
    }
}

/// A registered definition and the catalog metadata excluded from its digest.
#[derive(Clone)]
pub struct CatalogRow {
    pub definition: ObjectDefinition,
    pub kind: DefinitionKind,
    pub layout: CardLayout,
    pub front_of_back: Option<CardDefId>,
    /// A made-up card for rules tests, in no set file.
    pub fixture: bool,
    compiled: CompiledFace,
    inset: Option<Box<CompiledFace>>,
    split_left: Option<Box<CompiledFace>>,
}

#[derive(Clone)]
pub struct ContentPack {
    pub schema_version: u32,
    sets: CardSets,
    dungeons: Arc<[DungeonDefinition]>,
    cards_by_name: BTreeMap<String, CardDefId>,
    emblems_by_key: BTreeMap<&'static str, CardDefId>,
    tokens_by_key: BTreeMap<&'static str, CardDefId>,
    rows: Vec<CatalogRow>,
    definition_digests: Vec<OnceLock<blake3::Hash>>,
    names: OnceLock<Arc<NameVocabulary>>,
    digest: OnceLock<String>,
    public_definitions: OnceLock<Vec<serde_json::Value>>,
    pub(crate) queries: compiler::CatalogQueries,
    history: OnceLock<Vec<HistoryMask>>,
}

static DEFAULT_CONTENT_PACK: OnceLock<ContentPack> = OnceLock::new();

extern "Rust" {
    fn managym_card_sets() -> CardSets;
}

pub(crate) fn card_sets() -> CardSets {
    // SAFETY: managym-cards supplies this symbol with the same Rust ABI and
    // CardSets type from managym-state. The final binary links that provider.
    unsafe { managym_card_sets() }
}

/// The process-wide catalog every match, authored setup and search fork reads.
pub fn default_content_pack() -> &'static ContentPack {
    DEFAULT_CONTENT_PACK.get_or_init(|| immortal(ContentPack::default))
}

#[cfg(test)]
#[test]
fn state_digest_binds_a_token_when_it_enters_the_game() {
    use crate::PlayerConfig;

    let players = ["hero", "villain"]
        .map(|name| PlayerConfig::new(name, BTreeMap::from([("Mountain".into(), 60)])))
        .to_vec();
    let mut game = crate::Game::new(players, 3, true);
    let mut revised = default_content_pack().clone();
    let token = revised.token_id("token.treasure").unwrap().0 as usize;
    Arc::make_mut(&mut revised.rows[token].definition.printed)
        .activated_abilities
        .clear();
    revised.definition_digests[token].take();
    let original = default_content_pack();
    assert_eq!(
        game.state_digest_over(original),
        game.state_digest_over(&revised)
    );
    game.create_token("token.treasure", PlayerId(0)).unwrap();
    assert_ne!(
        game.state_digest_over(original),
        game.state_digest_over(&revised)
    );
}

/// A catalog program that can request cards from outside the game.
#[cfg(any(feature = "python", test))]
pub(crate) fn accesses_outside_game(id: CardDefId) -> bool {
    default_content_pack()
        .row(id)
        .is_some_and(|row| row.compiled.accesses_outside_game)
}

#[test]
fn outside_game_access_matches_the_catalog_programs() {
    use super::tokens::{definition_tokens_unchecked, name_value, TokenKind};

    let pack = default_content_pack();
    let access = [
        "Effect::Learn",
        "ObjectSelector::OutsideGame",
        "PlayScope::OutsideGame",
    ]
    .map(|name| (TokenKind::Variant as u16, name_value(name)));
    for (id, row) in pack.definition_entries() {
        let tokens = definition_tokens_unchecked(row, pack).unwrap();
        assert_eq!(
            accesses_outside_game(id),
            tokens.iter().any(|token| access.contains(token)),
            "{}",
            row.name
        );
    }
}

#[test]
fn catalog_layout_links_both_faces_of_cards_and_tokens() {
    let pack = default_content_pack();
    for (id, row) in pack.rows() {
        let back = pack.back_face_row(id);
        assert_eq!(
            back.map(|(_, face)| face.name.as_str()),
            row.definition.back_face.as_deref()
        );
        if let Some((back, _)) = back {
            assert_eq!(pack.card_of_face(back), id);
            assert_eq!(
                matches!(row.layout, CardLayout::Modal(_)),
                row.definition.modal_back
            );
        }
        if matches!(
            row.kind,
            DefinitionKind::BackFace | DefinitionKind::TokenBackFace
        ) {
            assert_eq!(pack.back_face_row(pack.card_of_face(id)).unwrap().0, id);
        } else {
            assert_eq!(pack.card_of_face(id), id);
        }
    }
}

#[test]
fn copied_room_keeps_its_doors_separate_from_its_physical_faces() {
    let pack = default_content_pack();
    let player = PlayerId(0);
    let room = pack
        .instantiate("Unholy Annex // Ritual Chamber", player, PublicId(1))
        .unwrap();
    let mut card = pack
        .instantiate("Cecil, Dark Knight", player, PublicId(2))
        .unwrap();
    let original = card.clone();
    let faces = pack.transforming_faces(&card).unwrap();
    let wire = serde_json::to_value(&faces).unwrap();
    assert_eq!(wire["back_up"], false);
    assert!(wire.get("orientation").is_none());
    card.become_copy_of_values(pack.copiable_values(&room), Some(faces.clone()), &[]);
    card.show_room_doors(true, false);
    assert_eq!(card.name, "Unholy Annex");
    card.show_transforming_face(faces.turned_over());
    assert!(card.is_transformed());
    assert_eq!(card.name, "Unholy Annex");
    assert_eq!(card.copiable_face().name, room.name);

    let revealed = card.clone();
    card.turn_face_down(Arc::clone(PrintedCharacteristics::cloaked()));
    assert!(card.copy().is_none());
    assert_eq!(card.masked_copy().unwrap().0, room.definition_id);
    assert_eq!(card.retained_base().0, original.definition_id);
    assert!(card.copiable_face().name.is_empty());
    assert!(card.turn_face_up());
    assert_eq!(card, revealed);
    card.show_room_doors(true, true);
    assert_eq!(card.name, room.name);
    card.mint_appearance(
        Some(crate::state::zone::ZoneType::Battlefield),
        crate::state::zone::ZoneType::Graveyard,
        false,
    );
    assert_eq!(card, original);
}

#[test]
fn late_registration_compiles_the_new_face_and_its_keyword_trigger() {
    use crate::state::{ability::Effect, card::StaticAbility};
    let mut pack = default_content_pack().clone();
    let mut card = fixtures::thornwood_arbor();
    card.printed.name = "Warded Student".into();
    card.printed
        .statics
        .push(StaticAbility::Ward(PaymentCost::Life(1)));
    card.printed.spell_effects = vec![Effect::Learn].into();
    pack.register_card(card);

    let id = pack.definition_id("Warded Student").unwrap();
    let face = &pack.definition(id).unwrap().printed;
    assert!(matches!(face.abilities.as_slice(), [trigger] if trigger.is_ward()));
    assert!(pack.compiled(id, face).unwrap().accesses_outside_game);
    assert!(pack.compiled(id, &Arc::new((**face).clone())).is_none());
}

/// Whether the visible face has a prototype card's alternative mana cost.
#[doc(hidden)]
pub fn shows_prototype(id: CardDefId, cost: Option<&crate::state::mana::ManaCost>) -> bool {
    default_content_pack()
        .definition(id)
        .is_some_and(|row| matches!(&row.printed.inset, Some(InsetSpell::Prototype(prototype)) if prototype.mana_cost.as_ref() == cost))
}

/// The printed face used to announce, pay for or stack `object` under `profile`.
///
/// Reads the front or inset face directly without touching the global catalog
/// unless `profile` selects a back face.
#[inline]
pub(crate) fn spell_face(
    object: &Object,
    profile: SpellProfile,
) -> Option<&Arc<PrintedCharacteristics>> {
    if profile == SpellProfile::BackFace {
        default_content_pack().spell_definition(object, profile)
    } else {
        object.front_or_inset(profile)
    }
}

impl ContentPack {
    /// The keys of cards printed in `set`, including reprints.
    pub fn cards_printed_in(&self, set: &str) -> Option<&'static BTreeSet<&'static str>> {
        (self.sets.cards_printed_in)(set)
    }

    /// The keys of cards that appear in boosters for `set`, including bonus sheets.
    pub fn cards_in_booster(&self, set: &str) -> Option<&'static BTreeSet<&'static str>> {
        (self.sets.cards_in_booster)(set)
    }

    /// The Play Booster table of every collated set, sorted by set code.
    pub fn collations(&self) -> &'static [crate::state::collation::SetCollation] {
        (self.sets.collations)()
    }

    /// The Play Booster table of `set`, when one is checked in.
    pub fn collation(&self, set: &str) -> Option<&'static crate::state::collation::SetCollation> {
        self.collations()
            .iter()
            .find(|collation| collation.set == set)
    }

    /// Sorted printed names, including registered back faces and meld results.
    /// Built once with the catalog; decisions and search forks share the allocation.
    pub fn name_candidates(&self) -> Arc<NameVocabulary> {
        Arc::clone(self.names.get_or_init(|| {
            let mut names = BTreeMap::new();
            let mut artifacts = BTreeSet::new();
            let mut nonlands = BTreeSet::new();
            let mut lands = BTreeSet::new();
            for (id, row) in self.rows() {
                let nameable = match row.kind {
                    // Retain fixture back faces to preserve recorded name-choice indices.
                    DefinitionKind::BackFace => true,
                    DefinitionKind::Card | DefinitionKind::MeldResult => !row.fixture,
                    DefinitionKind::Token
                    | DefinitionKind::TokenBackFace
                    | DefinitionKind::Emblem => false,
                };
                // Preserve name indices. CR 315.3 keeps conspiracies out of
                // every zone where the chosen name can match.
                if !nameable || row.definition.types.is_conspiracy() {
                    continue;
                }
                let card = &row.definition;
                if let Some((left, right)) = card.split_halves() {
                    for half in [left, right] {
                        names.insert(half.name.to_string(), Some(id));
                        if half.types.is_artifact() {
                            artifacts.insert(half.name.as_str());
                        }
                        nonlands.insert(half.name.as_str());
                    }
                    continue;
                }
                names.insert(card.name.to_string(), Some(id));
                let inset = card.inset.as_ref().map(|inset| inset.characteristics());
                if let Some(face) = inset {
                    names.entry(face.name.to_string()).or_insert(None);
                }
                if row.fixture {
                    continue;
                }
                let faces = std::iter::once((&card.name, &card.types))
                    .chain(inset.map(|face| (&face.name, &face.types)));
                for (name, types) in faces {
                    if types.is_artifact() {
                        artifacts.insert(name.as_str());
                    }
                    if types.is_land() {
                        lands.insert(name.as_str());
                    } else {
                        nonlands.insert(name.as_str());
                    }
                }
            }
            NameVocabulary::with_subsets(
                names
                    .into_iter()
                    .map(|(name, definition)| NameCandidate { name, definition })
                    .collect(),
                &artifacts,
                &nonlands,
                &lands,
            )
        }))
    }

    /// Whether a chosen name has a policy row in this catalog.
    pub(crate) fn catalog_name<'a>(&self, name: &'a str) -> Option<&'a str> {
        self.name_candidates().contains(name).then_some(name)
    }

    /// Representation-neutral fingerprint of the immutable card definitions.
    ///
    /// Sorting by card name keeps benchmark snapshots stable across storage
    /// changes and preserves the contract-v1 digest across W2-179's move to
    /// shared definitions.
    pub fn content_digest(&self) -> String {
        self.digest
            .get_or_init(|| {
                let mut definitions: Vec<_> = self.definitions().collect();
                definitions.sort_by(|left, right| left.name.cmp(&right.name));
                let bytes =
                    serde_json::to_vec(&definitions).expect("card definitions are serializable");
                blake3::hash(&bytes).to_hex().to_string()
            })
            .clone()
    }

    /// Catalog-independent identity for a definition. Back faces and rules
    /// fixtures without an assigned key use their registry name.
    pub(crate) fn stable_key(&self, id: CardDefId) -> Option<&str> {
        self.definition(id).map(|definition| {
            if definition.key.is_empty() {
                definition.registry_name()
            } else {
                definition.key
            }
        })
    }

    /// Fingerprint named or keyed definitions, including both faces of a card.
    /// Shared token display names include every matching definition.
    pub fn definitions_digest_for<'a>(
        &self,
        references: impl IntoIterator<Item = &'a str>,
    ) -> Result<String, &'a str> {
        let mut ids = BTreeSet::new();
        let mut include = |id| {
            let front = self.card_of_face(id);
            ids.insert(front);
            if let Some((back, _)) = self.back_face_row(front) {
                ids.insert(back);
            }
        };
        for reference in references {
            if let Some(id) = self
                .definition_id(reference)
                .or_else(|| self.token_id(reference))
                .or_else(|| self.emblem_id(reference))
            {
                include(id);
                continue;
            }
            let mut matches = self.definition_entries().filter_map(|(id, definition)| {
                ((!definition.key.is_empty() && definition.key == reference)
                    || definition.registry_name() == reference)
                    .then_some(id)
            });
            include(matches.next().ok_or(reference)?);
            matches.for_each(&mut include);
        }
        Ok(self.definitions_digest(&ids))
    }

    /// Fingerprint just these definitions, in key order across catalog builds.
    pub(crate) fn definitions_digest(&self, ids: &BTreeSet<CardDefId>) -> String {
        let mut definitions: Vec<_> = ids
            .iter()
            .map(|&id| {
                let key = self.stable_key(id).expect("registered definition");
                let digest = self.definition_digests[id.0 as usize].get_or_init(|| {
                    let bytes = serde_json::to_vec(&self.rows[id.0 as usize].definition)
                        .expect("card definition is serializable");
                    blake3::hash(&bytes)
                });
                (key, digest)
            })
            .collect();
        definitions.sort_unstable_by_key(|(key, _)| *key);
        let mut digest = blake3::Hasher::new();
        for (key, definition) in definitions {
            digest.update(&(key.len() as u64).to_le_bytes());
            digest.update(key.as_bytes());
            digest.update(definition.as_bytes());
        }
        digest.finalize().to_hex().to_string()
    }

    /// Read-only descriptor for binding derived consumers to the catalog.
    ///
    /// Keys and registry names are used only at the adapter boundary. Runtime
    /// match facts and learning projections continue to carry typed
    /// definition IDs.
    pub fn manifest(&self) -> ContentPackManifest {
        ContentPackManifest {
            schema_version: self.schema_version,
            content_digest: self.content_digest(),
            definitions: self
                .definition_entries()
                .map(|(card_def_id, definition)| ContentPackDefinitionManifest {
                    card_def_id,
                    key: (!definition.key.is_empty()).then(|| definition.key.to_owned()),
                    registry_name: definition.registry_name().into(),
                })
                .collect(),
        }
    }
}

/// A freshly allocated catalog: every current card and token from
/// `managym-cards` and the rules fixtures, in name order (tokens sharing a
/// name follow key order), with meld results registered last.
/// Matches share [`default_content_pack`]; a
/// separate allocation exists to show that match state identity ignores it.
impl Default for ContentPack {
    fn default() -> Self {
        let fixtures = [
            fixtures::crossroads_of_destiny(),
            fixtures::tidal_errand(),
            fixtures::kelp_hollow(),
            fixtures::thornwood_arbor(),
        ];
        let sets = card_sets();
        let mut rows = (sets.cards)()
            .iter()
            .map(Authored::Card)
            .chain(fixtures.iter().map(Authored::Fixture))
            .chain((sets.tokens)().iter().map(Authored::Token))
            .chain((sets.emblems)().iter().map(Authored::Emblem))
            .collect::<Vec<_>>();
        rows.sort_by_key(Authored::sort_key);
        let mut out = Self {
            schema_version: CONTENT_PACK_SCHEMA_VERSION,
            sets,
            dungeons: (sets.dungeons)().into(),
            cards_by_name: BTreeMap::new(),
            tokens_by_key: BTreeMap::new(),
            emblems_by_key: BTreeMap::new(),
            names: OnceLock::new(),
            digest: OnceLock::new(),
            public_definitions: OnceLock::new(),
            queries: Default::default(),
            history: OnceLock::new(),
            rows: Vec::with_capacity(rows.len()),
            definition_digests: Vec::with_capacity(rows.len()),
        };
        for row in rows {
            match row {
                Authored::Card(card) => out.register_card_faces(card, false),
                Authored::Fixture(card) => out.register_card_faces(card, true),
                Authored::Token(token) => out.register_token(token),
                Authored::Emblem(emblem) => out.register_emblem(emblem),
            }
        }
        for result in (sets.meld_results)() {
            out.register_meld_result(result);
        }
        crate::state::symbol::NameId::freeze_catalog();
        out
    }
}

/// A definition the default catalog registers, before it is a row.
enum Authored<'a> {
    Card(&'a CardDefinition),
    Fixture(&'a CardDefinition),
    Token(&'a TokenDefinition),
    Emblem(&'a EmblemDefinition),
}

impl<'a> Authored<'a> {
    fn sort_key(&self) -> (&'a str, &'static str) {
        match self {
            Self::Card(card) | Self::Fixture(card) => (&card.name, card.key),
            Self::Token(token) => (&token.name, token.key),
            Self::Emblem(emblem) => (emblem.label, emblem.key),
        }
    }
}

impl ContentPack {
    /// CR 309.2. The catalog writer emits one graph per DungeonId in enum order.
    pub fn dungeon_room(&self, id: DungeonId, room: u8) -> Option<&DungeonRoomDefinition> {
        self.dungeons[id as usize].rooms.get(usize::from(room))
    }

    /// Append `definition`, and then its back face, as the next rows.
    ///
    /// Registration is the catalog's one normalization of a definition: ward
    /// (CR 702.21) is a triggered ability, "Whenever this permanent becomes
    /// the target of a spell or ability an opponent controls, counter it
    /// unless that player pays [cost]", so a set file states ward once as a
    /// keyword and the catalog adds the trigger. Besides the catalog's own
    /// construction, only content-sensitivity tests extend a copy.
    pub fn register_card(&mut self, card: CardDefinition) {
        self.register_card_faces(&card, false);
    }

    pub(super) fn register_card_faces(&mut self, card: &CardDefinition, fixture: bool) {
        let front = self.register(ObjectDefinition::card(card), DefinitionKind::Card, fixture);
        // A double-faced card's back face is its own row, right after its
        // front, so a transformed permanent observes and tokenizes as it.
        if let Some(back_face) = card.back_face.as_deref() {
            let back = self.register(
                ObjectDefinition::face(back_face.clone()),
                DefinitionKind::BackFace,
                fixture,
            );
            self.link_faces(front, back);
        }
    }

    pub(super) fn register_meld_result(&mut self, result: MeldResultDefinition) {
        self.register(
            ObjectDefinition {
                key: result.key,
                scryfall_id: Some(result.scryfall_id),
                ..ObjectDefinition::face(result.printed)
            },
            DefinitionKind::MeldResult,
            false,
        );
    }

    /// Append `token`'s object definition as the next row, found by its key.
    pub fn register_token(&mut self, token: &TokenDefinition) {
        let front = self.register(ObjectDefinition::token(token), DefinitionKind::Token, false);
        if let Some(back_face) = token.back_face.as_deref() {
            let back = self.register(
                ObjectDefinition::token_face(back_face.clone()),
                DefinitionKind::TokenBackFace,
                false,
            );
            self.link_faces(front, back);
        }
    }

    fn register_emblem(&mut self, emblem: &EmblemDefinition) {
        self.register(
            ObjectDefinition {
                key: emblem.key,
                label: Some(emblem.label),
                scryfall_id: None,
                printed: Arc::new(emblem.printed.clone()),
                kind: ObjectKind::Emblem,
                back_face: None,
            },
            DefinitionKind::Emblem,
            false,
        );
    }

    fn link_faces(&mut self, front: CardDefId, back: CardDefId) {
        let row = &mut self.rows[front.0 as usize];
        row.layout = if row.definition.modal_back {
            CardLayout::Modal(back)
        } else {
            CardLayout::Transforming(back)
        };
        self.rows[back.0 as usize].front_of_back = Some(front);
    }

    /// Index card faces by name and tokens and emblems by key.
    fn register(
        &mut self,
        mut definition: ObjectDefinition,
        kind: DefinitionKind,
        fixture: bool,
    ) -> CardDefId {
        let compiled =
            compiler::lower(&mut definition, &mut self.queries).expect("valid card definition");
        let compile_inset =
            |face| Box::new(compiler::analyze_face(face, None).expect("valid inset"));
        let inset = definition
            .inset
            .as_ref()
            .map(|spell| compile_inset(spell.characteristics()));
        let split_left = definition
            .split_halves()
            .map(|(left, _)| compile_inset(left));
        self.names.take();
        self.digest.take();
        self.public_definitions.take();
        self.history.take();
        let definition_id = CardDefId(
            self.rows
                .len()
                .try_into()
                .expect("content pack exceeds CardDefId capacity"),
        );
        let (object_kind, keys) = match kind {
            DefinitionKind::Token => (ObjectKind::Token, Some(&mut self.tokens_by_key)),
            DefinitionKind::TokenBackFace => (ObjectKind::Token, None),
            DefinitionKind::Emblem => (ObjectKind::Emblem, Some(&mut self.emblems_by_key)),
            DefinitionKind::Card | DefinitionKind::BackFace | DefinitionKind::MeldResult => {
                (ObjectKind::Card, None)
            }
        };
        definition.kind = object_kind;
        if let Some(keys) = keys {
            assert!(
                keys.insert(definition.key, definition_id).is_none(),
                "duplicate object definition {}",
                definition.key
            );
        } else {
            assert!(
                self.cards_by_name
                    .insert(definition.name.to_string(), definition_id)
                    .is_none(),
                "duplicate card definition {}",
                definition.name
            );
        }
        let layout = match definition.inset {
            Some(InsetSpell::Split { .. }) => CardLayout::Split,
            Some(InsetSpell::Adventure(_)) => CardLayout::Adventure,
            _ => CardLayout::Single,
        };
        self.rows.push(CatalogRow {
            layout,
            front_of_back: None,
            compiled,
            inset,
            split_left,
            definition,
            kind,
            fixture,
        });
        self.definition_digests.push(OnceLock::new());
        definition_id
    }

    pub(crate) fn back_face_row(&self, front: CardDefId) -> Option<(CardDefId, &ObjectDefinition)> {
        let back = self.row(front)?.layout.back()?;
        Some((back, self.definition(back)?))
    }

    /// Both faces of a double-faced card use their registered face rows. A
    /// back face is castable from the front of a modal card or a card with
    /// disturb (CR 702.146a, 712.8a, 712.8b); a spell already showing its back face
    /// on the stack is that face.
    pub fn spell_definition<'a>(
        &'a self,
        object: &'a Object,
        profile: SpellProfile,
    ) -> Option<&'a Arc<PrintedCharacteristics>> {
        self.spell_printing(object, profile).map(|(_, face)| face)
    }

    /// An inset shares its card's catalog row. A back face has its own.
    pub(crate) fn spell_printing<'a>(
        &'a self,
        object: &'a Object,
        profile: SpellProfile,
    ) -> Option<(CardDefId, &'a Arc<PrintedCharacteristics>)> {
        if profile == SpellProfile::BackFace {
            if object.is_transformed() {
                return Some((object.definition_id, object.copiable_face()));
            }
            return self
                .back_face_row(object.definition_id)
                .map(|(id, row)| (id, &row.printed));
        }
        object
            .front_or_inset(profile)
            .map(|face| (object.definition_id, face))
    }

    /// The printed spell a departed card was cast as, from the base it
    /// retains (`definition`, `printing`): its inset Adventure, Omen or changed text, or
    /// its back face. The base already is that spell when it is the back
    /// face itself or a spell copy's own printing.
    pub fn recorded_spell<'a>(
        &'a self,
        definition: CardDefId,
        printing: &'a PrintedCharacteristics,
        profile: SpellProfile,
    ) -> &'a PrintedCharacteristics {
        match profile {
            SpellProfile::Front | SpellProfile::SplitFused => printing,
            SpellProfile::Adventure
            | SpellProfile::Omen
            | SpellProfile::Swapped(_)
            | SpellProfile::SplitLeft
            | SpellProfile::SplitRight
            | SpellProfile::Prototype
            | SpellProfile::FaceDown => printing
                .inset_definition(profile)
                .map_or(printing, |spell| &**spell),
            SpellProfile::BackFace => self
                .back_face_row(definition)
                .map_or(printing, |(_, back)| &back.printed),
        }
    }

    /// Whether some card asks if a spell with this name was cast earlier
    /// (CR 601.2i). Only these names are kept in the cast history, so games
    /// without such a card record and project nothing extra.
    pub fn watches_cast_name(&self, name: &str) -> bool {
        self.queries.cast_names.contains(name)
    }

    /// A match pool can reach a row through tokens, emblems, melds or
    /// back faces. Resolve forward references only after registration.
    pub(crate) fn transitive_history(&self, id: CardDefId) -> HistoryMask {
        self.history
            .get_or_init(|| self.catalog_history())
            .get(id.0 as usize)
            .copied()
            .unwrap_or(HistoryMask::ALL)
    }

    fn catalog_history(&self) -> Vec<HistoryMask> {
        let mut masks = Vec::with_capacity(self.len());
        let mut edges = Vec::new();
        for (id, row) in self.rows() {
            masks.push(row.compiled.history);
            let children = compiler::history_children(
                self,
                &row.compiled.references,
                row.definition.back_face.as_deref(),
            );
            for child in children {
                edges.push((id.0 as usize, child.map(|id| id.0 as usize)));
            }
        }

        // A cycle stabilizes once no row gains another bit.
        loop {
            let mut changed = false;
            for &(parent, child) in &edges {
                let reads = masks[parent].union(child.map_or(HistoryMask::ALL, |i| masks[i]));
                changed |= reads != masks[parent];
                masks[parent] = reads;
            }
            if !changed {
                return masks;
            }
        }
    }

    /// Iterate every registered definition in catalog order.
    pub fn definitions(&self) -> impl Iterator<Item = &ObjectDefinition> {
        self.rows.iter().map(|row| &row.definition)
    }

    /// Stable `(CardDefId, definition)` pairs for replay, measurement, and
    /// content fingerprinting without inspecting the pack's storage layout.
    pub fn definition_entries(&self) -> impl Iterator<Item = (CardDefId, &ObjectDefinition)> {
        self.rows().map(|(id, row)| (id, &row.definition))
    }

    /// Registered rows in definition ID order.
    pub fn rows(&self) -> impl Iterator<Item = (CardDefId, &CatalogRow)> {
        self.rows
            .iter()
            .enumerate()
            .map(|(index, row)| (CardDefId(index as u32), row))
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// The row of the card face, meld result or rules fixture named `name`.
    /// Tokens are not found by name; see [`Self::token_id`].
    pub fn definition_id(&self, name: &str) -> Option<CardDefId> {
        self.cards_by_name.get(name).copied()
    }

    /// The row of the token definition keyed `key` (`token.<name>`).
    pub fn token_id(&self, key: &str) -> Option<CardDefId> {
        self.tokens_by_key.get(key).copied()
    }

    /// Copy exceptions and scenario edits can retain an id while changing the face.
    pub(crate) fn compiled(
        &self,
        id: CardDefId,
        face: &PrintedCharacteristics,
    ) -> Option<&CompiledFace> {
        let row = self.row(id)?;
        if std::ptr::eq(&*row.definition.printed, face) {
            return Some(&row.compiled);
        }
        let inset = row.definition.inset.as_ref()?;
        if std::ptr::eq(&**inset.characteristics(), face) {
            return row.inset.as_deref();
        }
        match inset {
            InsetSpell::Split { left, .. } if std::ptr::eq(&**left, face) => {
                row.split_left.as_deref()
            }
            _ => None,
        }
    }

    pub(crate) fn trigger_reads(
        &self,
        id: CardDefId,
        face: &PrintedCharacteristics,
        slot: usize,
    ) -> ContextMask {
        self.compiled(id, face).map_or_else(
            || face.abilities[slot].trigger_rule().context_reads(),
            |compiled| compiled.triggers[slot].reads,
        )
    }

    pub fn definition(&self, id: CardDefId) -> Option<&ObjectDefinition> {
        self.row(id).map(|row| &row.definition)
    }

    pub fn row(&self, id: CardDefId) -> Option<&CatalogRow> {
        self.rows.get(id.0 as usize)
    }

    /// Back faces belong to their front. Every other row is its own card.
    pub fn card_of_face(&self, id: CardDefId) -> CardDefId {
        self.row(id).and_then(|row| row.front_of_back).unwrap_or(id)
    }

    /// Immutable public characteristics reused by every capture of this content
    /// identity. Rules programs stay native and are not reconstructed from text.
    /// Keywords take the observation's object shape (as card and permanent
    /// rows do), not the definition's own list, so the capture contract
    /// (`DECISION_CAPTURE_VERSION`) does not follow the content encoding.
    pub fn public_definition(&self, id: CardDefId) -> Option<&serde_json::Value> {
        self.public_definitions
            .get_or_init(|| {
                self.rows
                    .iter()
                    .map(|row| {
                        let card = &row.definition;
                        let mut public = serde_json::json!({
                            "name": card.registry_name(), "text_box": card.text_box,
                            "mana_cost": card.mana_cost, "types": card.types,
                            "supertypes": card.supertypes, "subtypes": card.subtypes,
                            "keywords": KeywordData::from_keywords(&card.keywords),
                            "power": card.power,
                            "toughness": card.toughness, "kicker": card.optional_cost(),
                            "ward": card.ward().and_then(PaymentCost::mana),
                            "is_token": matches!(row.kind, DefinitionKind::Token | DefinitionKind::TokenBackFace),
                        });
                        if let Some(loyalty) = card.loyalty {
                            public["printed_loyalty"] = loyalty.into();
                        }
                        if let Some(defense) = card.defense {
                            public["printed_defense"] = defense.into();
                        }
                        // A ward with a life component states it here; the key
                        // is absent when the ward costs no life.
                        if let Some(life) = card.ward().map(PaymentCost::life).filter(|&l| l > 0) {
                            public["ward_life"] = life.into();
                        }
                        // A cost choice other than kicker names itself, so
                        // a reader of `kicked` says "bargained"; the key is
                        // absent on every other definition.
                        if let Some((taken, cost)) = card
                            .kicked_cost()
                            .filter(|cost| !cost.is_kicker())
                            .and_then(AdditionalCost::kicked_words)
                        {
                            public["cast_option"] =
                                serde_json::json!({ "taken": taken, "cost": cost });
                        }
                        public
                    })
                    .collect()
            })
            .get(id.0 as usize)
    }

    /// The token keyed `key` as a prose noun ("Create a Clue token"): its
    /// name with the CR 111.4 "Token" suffix lowered, so the word appears
    /// once. A key naming no token reads as itself.
    pub fn token_noun(&self, key: &str) -> String {
        let name = self
            .token_id(key)
            .and_then(|id| self.definition(id))
            .map_or(key, |token| token.name.as_str());
        token_noun(name)
    }

    pub(crate) fn back_face_up(&self, object: &Object) -> Option<bool> {
        if object.is_face_down() {
            return None;
        }
        match object.form {
            Some(_) => object
                .form_faces()
                .map(|faces| faces.orientation == Orientation::Back),
            None => self.back_face_row(object.definition_id).map(|_| false),
        }
    }

    /// The raw faces `object` transforms between (CR 712.7): a
    /// double-faced card's (including modal) or a transforming token's (CR 707.8a).
    /// Single-faced copies, melded permanents and face-down permanents have
    /// no accessible second face. Look at the physical object.
    pub fn transforming_faces(&self, object: &Object) -> Option<TransformingFaces> {
        if object.is_face_down() {
            return None;
        }
        match object.form {
            Some(_) => object.form_faces().cloned(),
            None => self.catalog_faces(object.definition_id, object.copiable_face()),
        }
    }

    /// The front-face-up faces of the catalog double-faced card `front`
    /// showing `printed`: what an object with no battlefield form, live or
    /// departed, transforms between.
    fn catalog_faces(
        &self,
        front: CardDefId,
        printed: &Arc<PrintedCharacteristics>,
    ) -> Option<TransformingFaces> {
        let (back, row) = self.back_face_row(front)?;
        Some(TransformingFaces {
            front: (front, Arc::clone(printed)),
            back: (back, Arc::clone(&row.printed)),
            orientation: Orientation::Front,
        })
    }

    /// Runtime rows carry the shown characteristics. Transforming faces live separately.
    pub fn object_row(&self, object: &Object) -> ObjectDefinition {
        ObjectDefinition {
            key: "",
            label: None,
            scryfall_id: None,
            printed: object.copiable_definition(),
            kind: object.kind(),
            back_face: None,
        }
    }

    pub(crate) fn copiable_values(&self, object: &Object) -> CopiableValues {
        let copy_overrides_faces = object.copy_overrides_faces();
        let faces = if copy_overrides_faces {
            // Snapshot the copy effect on each face, leaving the source's
            // physical printing behind (CR 707.8a, 707.2).
            Some(TransformingFaces::both(
                (object.definition_id, object.copiable_definition()),
                object.orientation(),
            ))
        } else {
            self.transforming_faces(object)
        };
        CopiableValues {
            definition_id: object.definition_id.catalog_id(),
            definition: self.object_row(object),
            faces,
            copy_overrides_faces,
            copy: object.copy().cloned(),
        }
    }

    /// The catalog face that reconstructs this appearance with its inherited
    /// copy exceptions. A pending creation's exceptions apply after this match.
    pub(crate) fn catalog_copiable_row(&self, values: &CopiableValues) -> Option<CardDefId> {
        let root = values.copy.as_ref().map(|copy| copy.of);
        let back = root.and_then(|id| self.back_face_row(id).map(|(back, _)| back));
        [values.definition_id, root, back]
            .into_iter()
            .flatten()
            .find(|&id| {
                let Some(row) = self.row(id) else {
                    return false;
                };
                // A single-faced copy of either face cannot transform (CR 712.7).
                if values.faces.is_none()
                    && (row.layout.back().is_some() || row.front_of_back.is_some())
                {
                    return false;
                }
                if !values.copy_overrides_faces
                    && values.exposed_back_face() != self.back_face_row(id).map(|(back, _)| back)
                {
                    return false;
                }
                let mut printed = Arc::clone(&row.definition.printed);
                if let Some(copy) = &values.copy {
                    for exception in &copy.exceptions {
                        exception.apply(Arc::make_mut(&mut printed));
                    }
                }
                printed == values.definition.printed
            })
    }

    /// A departed ordinary card needs only its catalog id. Retain a snapshot
    /// when the catalog cannot reconstruct its kind, face, or copy exceptions.
    pub(crate) fn retain_copiable_values(&self, object: &Object) -> Option<Arc<CopiableValues>> {
        if object.copy().is_none()
            && object.form_faces().is_none()
            && self.definition(object.definition_id).is_some_and(|row| {
                row.kind == object.kind() && &row.printed == object.copiable_face()
            })
        {
            return None;
        }
        Some(Arc::new(self.copiable_values(object)))
    }

    /// The copiable values `lki`'s object had as it last existed (CR 608.2h).
    /// Without a retained snapshot it was an ordinary catalog appearance, so
    /// a front-face-up transforming card keeps its faces (CR 707.8a).
    pub(crate) fn departed_copiable_values(&self, lki: &PermanentLki) -> CopiableValues {
        if let Some(values) = lki.copiable.as_deref() {
            return values.clone();
        }
        let mut definition = self
            .definition(lki.definition_id)
            .expect("catalog copy source")
            .clone();
        definition.back_face = None;
        CopiableValues {
            definition_id: Some(lki.definition_id),
            faces: self.catalog_faces(lki.definition_id, &definition.printed),
            definition,
            copy_overrides_faces: false,
            copy: None,
        }
    }

    /// A new card object of the card named `name`.
    pub fn instantiate(&self, name: &str, owner: PlayerId, object_id: PublicId) -> Option<Object> {
        self.instantiate_row(self.definition_id(name)?, owner, object_id)
    }

    /// A new token object of the token definition keyed `key`.
    pub fn instantiate_token(
        &self,
        key: &str,
        owner: PlayerId,
        object_id: PublicId,
    ) -> Option<Object> {
        self.instantiate_row(self.token_id(key)?, owner, object_id)
    }

    pub fn emblem_id(&self, key: &str) -> Option<CardDefId> {
        self.emblems_by_key.get(key).copied()
    }

    pub fn instantiate_emblem(&self, key: &str, owner: PlayerId, id: PublicId) -> Option<Object> {
        self.instantiate_row(self.emblem_id(key)?, owner, id)
    }

    fn instantiate_row(
        &self,
        definition_id: CardDefId,
        owner: PlayerId,
        object_id: PublicId,
    ) -> Option<Object> {
        let row = self.definition(definition_id)?;
        let mut object = Object::from_definition(
            object_id,
            owner,
            definition_id,
            Arc::clone(&row.printed),
            row.kind,
        );
        // A new card starts in a deck, outside the battlefield (CR 113.6b).
        object.show_zone_face(crate::state::zone::ZoneType::Library);
        Some(object)
    }
}

/// A token's name as a singular prose noun: "Clue Token" and "Boo" read
/// "Clue token" and "Boo token"; a token named only "Token" reads "token".
pub fn token_noun(name: &str) -> String {
    match name.strip_suffix("Token") {
        Some(stem) if stem.is_empty() || stem.ends_with(' ') => format!("{stem}token"),
        _ => format!("{name} token"),
    }
}

#[cfg(test)]
mod token_noun_tests {
    use super::token_noun;

    #[test]
    fn each_token_name_says_token_once() {
        assert_eq!(token_noun("Clue Token"), "Clue token");
        assert_eq!(token_noun("Dwarf Berserker Token"), "Dwarf Berserker token");
        assert_eq!(token_noun("Token"), "token");
        assert_eq!(token_noun("Boo"), "Boo token");
        assert_eq!(token_noun("Marit Lage"), "Marit Lage token");
    }
}

#[test]
fn late_registration_resolves_history_through_created_tokens() {
    use crate::state::ability::{Effect, EffectValue};
    let mut pack = default_content_pack().clone();
    pack.register_card(CardDefinition {
        key: "test.investigator",
        scryfall_id: "",
        printed: PrintedCharacteristics {
            name: "Late Investigator".into(),
            spell_effects: vec![Effect::Investigate {
                token: "token.late".into(),
            }]
            .into(),
            ..Default::default()
        },
        back_face: None,
    });
    let parent = pack.definition_id("Late Investigator").unwrap();
    assert_eq!(pack.transitive_history(parent), HistoryMask::ALL);
    pack.register_token(&TokenDefinition {
        key: "token.late",
        scryfall_id: None,
        printed: PrintedCharacteristics {
            name: "Late Token".into(),
            spell_effects: vec![
                Effect::draw_cards(EffectValue::ManaSpentToCast {
                    color: None,
                    from: None,
                }),
                Effect::Investigate {
                    token: "token.late".into(),
                },
            ]
            .into(),
            ..Default::default()
        },
        back_face: None,
    });
    let child = pack.token_id("token.late").unwrap();
    assert_eq!(pack.row(parent).unwrap().compiled.spent, None);
    assert_eq!(
        pack.row(child).unwrap().compiled.spent,
        Some(Default::default())
    );
    for id in [parent, child] {
        assert_eq!(pack.transitive_history(id), HistoryMask::MANA_SPENT);
    }
}

#[test]
fn edited_face_has_its_own_board_and_history_reads() {
    use crate::state::ability::{Effect, TriggeredAbility};
    let pack = default_content_pack();
    let id = pack.definition_id("Forest").unwrap();
    let printed = &pack.definition(id).unwrap().printed;
    let original = pack.compiled(id, printed).unwrap();
    let mut edited = printed.clone();
    Arc::make_mut(&mut edited)
        .abilities
        .push(TriggeredAbility::enters(vec![Effect::NoteManaTypeSpent]));
    assert!(pack.compiled(id, &edited).is_none());
    Arc::make_mut(&mut edited)
        .abilities
        .push(TriggeredAbility::enters(vec![Effect::CopyTriggeringObject]));
    assert_eq!(
        pack.trigger_reads(id, &edited, 1),
        ContextMask::TRIGGERING_OBJECT
    );
    let changed = compiler::analyze_face(&edited, None).unwrap();
    assert_ne!(original.board, changed.board);
    assert_eq!(original.history, HistoryMask::EMPTY);
    assert_eq!(
        compiler::face_history(pack, id, &edited),
        HistoryMask::MANA_SPENT
    );
    assert!(crate::compiler::spent_mana_read(&edited).unwrap().colors);
}
