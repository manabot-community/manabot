//! Viewer-safe text and bindings for the published decision. Action indexes
//! name slots in that decision, and node indexes name occurrences in this view.
mod choices;
mod combat;
mod coverage;
mod delayed;
mod execution;
mod instructions;
mod nodes;
pub(crate) mod numeric;
mod objects;
pub(crate) mod packed;
pub(crate) mod prepare;
mod replacements;
mod runtime_facts;
pub(crate) mod slabs;
#[cfg(test)]
pub(crate) mod tests;
mod words;

use words::{AnswerLabel, AskTerm, TextTerm};

#[cfg(feature = "python")]
use nodes::Column;
#[cfg(test)]
pub(crate) use nodes::EventWord;
#[cfg(not(test))]
use nodes::EventWord;
use nodes::{CardFrame, EffectNode, ObjectNode, Player, Turn};
use nodes::{Node, NodeData};

use self::instructions::Instructions;
use crate::flow::view::View;
use crate::{
    agent::{
        action::Action, continuation::VisibleReference, observation::CastPermissionData,
        play_grant::PlayGrantExtension,
    },
    cards::{
        content_pack::default_content_pack,
        tokens::{
            copiable_definition_tokens_unchecked, name_value, rules_tokens_unchecked, TokenKind,
        },
    },
    flow::{
        cast_permission::PlayGrant,
        decision::Decision,
        game::PendingChoice,
        history_reads::HistoryMask,
        resolution::stacked_trigger_rule,
        statics::{toxic_value, Characteristics},
    },
    permanent_details::visible_activations,
    state::{
        ability::Effect,
        card::{
            CardDefId, DamageSource, PrintedCharacteristics, RedirectTarget, ReplacementEffect,
            Restriction, SpellProfile, StaticAbility,
        },
        effect::{Affected, EffectDuration, Modification},
        game_object::{
            AttachmentTarget, Object, ObjectId, ObjectKind, PermanentId, PermanentLki, PlayerId,
            Target,
        },
        mana::Color,
        payment::{How, PaymentReceipt, Toward},
        permanent::{CounterKind, ValueChoice},
        permission::LeaveStack,
        stack_object::StackObject,
        subtype::CreatureTypes,
        zone::ZoneType,
    },
    Game,
};
#[cfg(feature = "python")]
use pyo3::prelude::*;
use serde::Serialize;
use std::collections::{HashMap, HashSet};

pub(crate) type Word = (u16, i32);
pub(crate) type Program = Vec<Word>;

#[derive(Debug)]
pub enum PolicyInputError {
    Projection {
        site: String,
        message: String,
    },
    #[cfg(any(feature = "python", test))]
    Word(Word),
}

impl std::fmt::Display for PolicyInputError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Projection { site, message } => {
                write!(formatter, "policy input projection at {site}: {message}")
            }
            #[cfg(any(feature = "python", test))]
            Self::Word(word) => write!(formatter, "unadmitted policy input program word {word:?}"),
        }
    }
}

impl PolicyInputError {
    #[track_caller]
    pub(crate) fn projection(message: impl Into<String>) -> Self {
        let location = std::panic::Location::caller();
        Self::Projection {
            site: format!("{}:{}", location.file(), location.line()),
            message: message.into(),
        }
    }

    #[cfg(feature = "python")]
    pub fn site(&self) -> String {
        match self {
            Self::Projection { site, .. } => site.clone(),
            Self::Word(word) => format!("{word:?}"),
        }
    }
}

#[cfg(any(feature = "python", test))]
fn admit_words(words: impl IntoIterator<Item = Word>) -> Result<(), PolicyInputError> {
    use crate::agent::record_vocabulary::PROGRAM_VOCABULARY;
    use std::sync::LazyLock;

    static POLICY_WORDS: LazyLock<HashSet<Word>> = LazyLock::new(|| {
        let mut words = PROGRAM_VOCABULARY.clone();
        words.extend(vocabulary_words());
        words
    });
    for word in words {
        let kind = TokenKind::of(word.0);
        if !kind.is_numeric() && kind != TokenKind::DefinitionRef && !POLICY_WORDS.contains(&word) {
            return Err(PolicyInputError::Word(word));
        }
    }
    Ok(())
}

impl PolicyInput {
    #[cfg(any(feature = "python", test))]
    pub(crate) fn admit(self) -> Result<Self, PolicyInputError> {
        // The remaining words are typed node, edge and answer labels declared
        // by policy input itself. Verify runtime text before packing loses ownership.
        let programs = self.nodes.iter().flat_map(|node| &node.programs);
        let literals = self.edges.iter().map(|edge| &edge.literal);
        admit_words(programs.chain(literals).flatten().copied())?;
        Ok(self)
    }
}

#[cfg(test)]
#[test]
fn unadmitted_word_is_a_read_failure() {
    use crate::state::player::PlayerConfig;

    #[derive(Serialize)]
    struct AdmissionFixture;

    let deck = std::collections::BTreeMap::from([("Island".to_owned(), 24)]);
    let game = Game::new(
        ["first", "second"]
            .map(|seat| PlayerConfig::new(seat, deck.clone()))
            .to_vec(),
        609,
        true,
    );
    let mut input = project(&game).unwrap();
    let text = program(&AdmissionFixture).unwrap();
    let word = text[0];
    input.nodes[input.turn].programs.push(text);
    assert!(matches!(input.admit(), Err(PolicyInputError::Word(missing)) if missing == word));
}

#[cfg_attr(feature = "python", pyclass(frozen, get_all))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Span {
    pub text: usize,
    pub start: usize,
    pub end: usize,
}

#[cfg_attr(feature = "python", pyclass(frozen))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Edge {
    label: Option<AnswerLabel>,
    pub kind: Word,
    pub source: usize,
    pub target: usize,
    pub span: Option<Span>,
    pub slot: usize,
    pub literal: Program,
    pub offered: Option<usize>,
}

#[cfg(feature = "python")]
#[pymethods]
impl Edge {
    #[getter]
    fn kind(&self) -> Word {
        self.kind
    }

    #[getter]
    fn source(&self) -> usize {
        self.source
    }

    #[getter]
    fn target(&self) -> usize {
        self.target
    }

    #[getter]
    fn span(&self) -> Option<Span> {
        self.span
    }

    #[getter]
    fn slot(&self) -> usize {
        self.slot
    }

    #[getter]
    fn literal(&self) -> Program {
        self.literal.clone()
    }

    #[getter]
    fn offered(&self) -> Option<usize> {
        self.offered
    }

    #[getter]
    fn label(&self) -> Option<Word> {
        self.label.map(AnswerLabel::word)
    }
}

#[cfg_attr(feature = "python", pyclass(frozen, get_all))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Ask {
    pub holder: usize,
    pub span: Span,
    pub remaining: Option<i32>,
}

#[cfg_attr(feature = "python", pyclass(frozen, name = "_PolicyInput"))]
#[derive(Clone, Debug, PartialEq)]
pub struct PolicyInput {
    pub viewer: PlayerId,
    nodes: Vec<Node>,
    edges: Vec<Edge>,
    pub turn: usize,
    pub(crate) ask: Ask,
    action_metadata: Vec<(i32, bool)>,
    writer_graph_changed: bool,
    card_frames: bool,
}

#[cfg(feature = "python")]
#[pymethods]
impl PolicyInput {
    #[classattr]
    const ACTION_TYPE_COUNT: usize = <crate::agent::action::ActionType as strum::EnumCount>::COUNT;

    #[staticmethod]
    fn pack(inputs: Vec<PyRef<'_, Self>>) -> packed::PackedInputsHandle {
        packed::PackedInputs::from_inputs(inputs.iter().map(|input| &**input)).into()
    }

    #[staticmethod]
    fn words() -> Vec<Word> {
        vocabulary_words()
    }

    #[staticmethod]
    #[pyo3(signature = (card_frames=false))]
    fn columns(card_frames: bool) -> Vec<(Word, Vec<Column>)> {
        nodes::columns(card_frames)
    }

    #[getter]
    fn card_frames(&self) -> bool {
        self.card_frames
    }

    #[getter]
    fn nodes(&self) -> Vec<Node> {
        self.nodes.clone()
    }

    #[getter]
    fn edges(&self) -> Vec<Edge> {
        self.edges.clone()
    }

    #[getter]
    fn turn(&self) -> usize {
        self.turn
    }

    #[getter]
    fn ask(&self) -> Ask {
        self.ask.clone()
    }
}

#[derive(Clone, Copy)]
enum EdgeKind {
    Answers,
    Source,
    Affects,
    Attached,
    Attacks,
    Blocks,
}

impl EdgeKind {
    const ALL: [Self; 6] = [
        Self::Answers,
        Self::Source,
        Self::Affects,
        Self::Attached,
        Self::Attacks,
        Self::Blocks,
    ];

    fn word(self) -> Word {
        variant(match self {
            Self::Answers => "Edge::Answers",
            Self::Source => "Edge::Source",
            Self::Affects => "Edge::Affects",
            Self::Attached => "Edge::Attached",
            Self::Attacks => "Edge::Attacks",
            Self::Blocks => "Edge::Blocks",
        })
    }
}

// A relationship can carry a field or a rule term as its answer, independent
// of the edge kernel's six kinds.
type Relation = (EdgeKind, Option<AnswerLabel>);

pub(crate) fn field(name: &str) -> Word {
    (TokenKind::Field as u16, name_value(name))
}

pub(crate) fn variant(name: &str) -> Word {
    (TokenKind::Variant as u16, name_value(name))
}

fn designation_term(designation: crate::state::permanent::Designation) -> TextTerm {
    use crate::state::permanent::Designation;
    match designation {
        Designation::Harnessed => TextTerm::Harnessed,
        Designation::Suspected => TextTerm::Suspected,
        Designation::Prepared => TextTerm::Prepared,
        Designation::Monstrous => TextTerm::Monstrous,
        Designation::RingBearer => TextTerm::RingBearer,
        Designation::Solved => TextTerm::Solved,
        Designation::LeftDoorUnlocked => TextTerm::LeftDoorUnlocked,
        Designation::RightDoorUnlocked => TextTerm::RightDoorUnlocked,
    }
}

fn answer(label: AnswerLabel) -> Relation {
    (EdgeKind::Answers, Some(label))
}

#[cfg(any(feature = "python", test))]
fn vocabulary_words() -> Vec<Word> {
    let mut words = nodes::words();
    words.extend(EdgeKind::ALL.map(EdgeKind::word));
    words.extend(AnswerLabel::ALL.iter().copied().map(AnswerLabel::word));
    words.extend(AskTerm::ALL.iter().copied().map(AskTerm::word));
    words.extend(TextTerm::ALL.iter().copied().map(TextTerm::word));
    words
}

fn effective_colors(game: &Game, id: ObjectId, added: u8) -> Option<Vec<Color>> {
    let bits = game.color_override_bits(id, added);
    (bits != 0).then(|| {
        Color::COLORS
            .into_iter()
            .filter(|color| bits & color.bit() != 0)
            .collect()
    })
}

pub(crate) fn program(value: &impl Serialize) -> Result<Program, PolicyInputError> {
    rules_tokens_unchecked(value, default_content_pack())
        .map_err(|error| PolicyInputError::projection(error.to_string()))
}

/// Keep the original permission tuple bare unless later terms are set.
/// Each later term retains all preceding flags, even when they are false.
fn grant_program(grant: &CastPermissionData, viewer: i32) -> Result<Program, PolicyInputError> {
    let CastPermissionData {
        player_id,
        cost,
        this_turn,
        through_next_turn,
        own_turn_only,
        after_turn,
        follows_source_controller,
        flashback,
        source_permanent_id,
        flash,
        any_mana,
        any_color,
        waterbend,
        foretold,
        plotted,
        on_adventure,
        adventure_only,
        prepared,
        face_down,
        play_lands,
        pay_life,
        put_lore_counter_on_source,
        until_your_next_end_step,
        until_next_turn_of,
        one_of,
        group_plays,
        condition,
        cost_increase,
        lands_enter_tapped,
        warped,
        harmonize,
    } = grant;
    let extension = PlayGrantExtension {
        any_color: *any_color,
        prepared: *prepared,
        face_down: *face_down,
        condition: condition.as_deref(),
        play_lands: *play_lands,
        pay_life: *pay_life,
        put_lore_counter_on_source: *put_lore_counter_on_source,
        until_your_next_end_step: *until_your_next_end_step,
        one_of: *one_of,
        group_plays: *group_plays,
        cost_increase: cost_increase.as_ref(),
        lands_enter_tapped: *lands_enter_tapped,
        warped: *warped,
        plotted: *plotted,
        harmonize: *harmonize,
        adventure_only: *adventure_only,
        until_next_turn_of: until_next_turn_of.map(|player| player == viewer),
    };
    let base = (
        *player_id == viewer,
        cost,
        *this_turn,
        *through_next_turn,
        *own_turn_only,
        *after_turn,
        source_permanent_id.is_some(),
        *flash,
        *any_mana,
        *waterbend,
        *foretold,
    );
    if extension != PlayGrantExtension::default() {
        program(&(
            base,
            on_adventure,
            follows_source_controller,
            flashback,
            extension,
        ))
    } else if *flashback {
        program(&(base, on_adventure, follows_source_controller, flashback))
    } else if *follows_source_controller {
        program(&(base, on_adventure, follows_source_controller))
    } else if *on_adventure {
        program(&(base, on_adventure))
    } else {
        program(&base)
    }
}

fn number(value: i32) -> Program {
    vec![(TokenKind::Integer as u16, value)]
}

fn fact(term: TextTerm, mut value: Program) -> Program {
    value.insert(0, term.word());
    value
}

/// Insets use the field that introduces their text in the printed catalog.
fn inset_word(profile: SpellProfile) -> Option<Word> {
    let field = match profile {
        SpellProfile::Adventure => "adventure",
        SpellProfile::Omen => "omen",
        SpellProfile::SplitLeft => "split_left",
        SpellProfile::SplitRight => "split_right",
        SpellProfile::SplitFused => "split_fused",
        SpellProfile::Prototype => "prototype",
        SpellProfile::Swapped(keyword) => keyword.word(),
        SpellProfile::Front | SpellProfile::BackFace | SpellProfile::FaceDown => return None,
    };
    Some((TokenKind::Field as u16, name_value(field)))
}

struct Projection<'a> {
    adds_types: bool,
    view: &'a View<'a>,
    reads: HistoryMask,
    card_frames: bool,
    has_outside_game: bool,
    targets: HashMap<Target, usize>,
    cards: HashMap<ObjectId, usize>,
    remembered_library: Vec<usize>,
    nodes: Vec<Node>,
    edges: Vec<Edge>,
    offers: Vec<(Program, Option<usize>)>,
    turn: usize,
    holder: Option<usize>,
    ask_text: Program,
    ask_span: Option<Span>,
    ask_term: Option<AskTerm>,
    remaining: Option<i32>,
    ask_slot: usize,
    context: Vec<(Relation, usize)>,
}

impl Projection<'_> {
    fn node(
        &mut self,
        mut data: NodeData,
        definition: Option<CardDefId>,
        program: Program,
    ) -> usize {
        let index = self.nodes.len();
        if self.card_frames {
            if let NodeData::Object(object) = &mut data {
                object.frame.get_or_insert_default();
            }
        }
        self.nodes.push(Node {
            data,
            programs: if program.is_empty() {
                Vec::new()
            } else {
                vec![program]
            },
            definition: definition.and_then(CardDefId::catalog_id).map(|d| d.0),
            count: 1.,
        });
        index
    }

    /// The program belongs to the current face. A prepared inset and its
    /// stack copy can both retain their source creature's catalog identity.
    fn spell_node(
        &mut self,
        data: ObjectNode,
        definition: CardDefId,
        profile: SpellProfile,
        effects: &[Effect],
        leave_stack: LeaveStack,
    ) -> Result<usize, PolicyInputError> {
        let node = self.node(NodeData::Object(data), Some(definition), program(&effects)?);
        if let Some(word) = inset_word(profile) {
            self.nodes[node].programs.push(vec![word]);
        }
        let consequence = match leave_stack {
            LeaveStack::Normal => None,
            LeaveStack::ExileInsteadOfGraveyard => {
                Some(replacements::exile_instead_of_graveyard()?)
            }
            LeaveStack::BottomOfLibraryInsteadOfGraveyard => {
                Some(replacements::bottom_of_library_instead_of_graveyard()?)
            }
            route => Some(program(&route)?),
        };
        self.nodes[node].programs.extend(consequence);
        Ok(node)
    }

    fn permission_program(
        &self,
        grant: &PlayGrant,
        caster: PlayerId,
        face: &PrintedCharacteristics,
    ) -> Result<Program, PolicyInputError> {
        let terms = CastPermissionData::from_grant(self.view.game, grant, caster, face);
        grant_program(
            &terms,
            self.view.game.state.players[self.view.viewer.0].id.0 as i32,
        )
    }

    fn play_permissions(&mut self) -> Result<(), PolicyInputError> {
        let game = self.view.game;
        for grant in &game.state.cast_permissions.grants {
            if grant.is_keyword(crate::state::permission::PlayKeyword::Prepared)
                || game.state.zones.zone_of(grant.object).is_none()
            {
                continue;
            }
            let (Some(&card), Some(caster)) =
                (self.cards.get(&grant.object), game.grant_player(grant))
            else {
                continue;
            };
            let Some(face) = game.grant_display_face(grant, caster) else {
                continue;
            };
            let span = self.program_span(card, self.permission_program(grant, caster, face)?);
            let grantee = self.target(Target::Player(caster));
            self.instruction_edge(card, span, answer(AnswerLabel::Grantee), grantee, 0);
            if let Some(&source) = grant.source.and_then(|id| self.cards.get(&id)) {
                self.instruction_edge(card, span, (EdgeKind::Source, None), source, 0);
            }
        }
        Ok(())
    }

    fn board(&mut self, actions: &[Action]) -> Result<(), PolicyInputError> {
        let game = self.view.game;
        let seats = [self.view.viewer, game.next_player(self.view.viewer)];
        let decision = game.state.suspended_decision.as_ref().map(|s| &s.decision);
        let payer = match decision {
            Some(Decision::ManaSpend { player, .. } | Decision::ManaUpfront { player, .. }) => {
                Some(*player)
            }
            Some(Decision::Payment(payment)) => Some(payment.player),
            None => match game.pending_choice.as_ref() {
                Some(
                    PendingChoice::Pay { player, .. }
                    | PendingChoice::AnnounceAdditionalCount { player, .. }
                    | PendingChoice::FreeCastChoice { player, .. }
                    | PendingChoice::CastCostChoice { player, .. }
                    | PendingChoice::Splice { player, .. }
                    | PendingChoice::HarmonizeTap { player, .. }
                    | PendingChoice::EmergeSacrifice { player, .. },
                ) => Some(*player),
                _ => None,
            },
            _ => None,
        };
        let opening = game.state.opening();
        let active = game.active_player();
        for seat in seats {
            let player = &game.state.players[seat.0];
            let node = self.node(
                NodeData::Player(Player {
                    life: player.life,
                    is_viewer: (seat == self.view.viewer).into(),
                    active: (seat == active).into(),
                    payer: (payer == Some(seat)).into(),
                    library_count: game.state.zones.size(ZoneType::Library, seat) as i32,
                    hand_count: game.state.zones.size(ZoneType::Hand, seat) as i32,
                    mulligans: opening.map_or(0, |o| o.mulligans[seat.0].into()),
                    kept_opening_hand: opening.is_some_and(|o| o.kept[seat.0]).into(),
                    lands_played_this_turn: if seat == active {
                        game.state.turn.lands_played as i32
                    } else {
                        0
                    },
                }),
                None,
                program(player.mana_pool.mana())?,
            );
            self.targets.insert(Target::Player(seat), node);
            runtime_facts::player_programs(game, seat, self.reads, &mut self.nodes[node].programs)?;
        }
        let crewers = game.state.turn.crewer_counts(self.reads);
        let spent_types = runtime_facts::spent_graveyard_types(game);
        let activation_limits = std::array::from_fn(|_| std::cell::OnceCell::new());
        let combat = game.state.combat.as_ref();
        let blocked: HashSet<_> = combat
            .into_iter()
            .flat_map(|c| c.blocked.iter().copied())
            .collect();
        let permanents = seats
            .into_iter()
            .flat_map(|seat| game.iter_battlefield_including_phased_out(seat));
        for (id, view) in game.characteristics_many(permanents) {
            let perm = game.state.permanents[id].as_ref().unwrap();
            let object = &game.state[perm.object];
            let (power, toughness) = view.pt();
            let (exhausted_abilities, power_up_activations) =
                view.spent_activation_counts(perm, object.definition_id);
            // CR 400.7d: the appearance keeps the choices it was cast with (a
            // sneaked Karai returns to hand); a face-down permanent shows none.
            let cast = perm
                .spell_entry
                .as_deref()
                .filter(|_| !object.is_face_down());
            let frame = self.card_frames.then(|| CardFrame {
                plus_one_counters: perm.counter_count(CounterKind::PlusOnePlusOne),
                ..CardFrame::new(
                    &view.types,
                    view.is_legendary,
                    view.keywords,
                    game.object_mana_value(perm.object),
                )
            });
            let definition = self.view.observed_permanent_definition(perm);
            let node = self.node(
                NodeData::Object(ObjectNode {
                    zone: ZoneType::Battlefield as i32 + 1,
                    power,
                    toughness,
                    frame,
                    damage: perm.damage,
                    tapped: perm.tapped.into(),
                    attacking: perm.attacking.into(),
                    blocking: combat.is_some_and(|combat| combat.is_blocking(id)).into(),
                    blocked: blocked.contains(&id).into(),
                    viewer_owns: (object.owner == self.view.viewer).into(),
                    viewer_controls: (perm.controller == self.view.viewer).into(),
                    face_down: object.is_face_down().into(),
                    summoning_sick: (perm.without_continuous_control
                        && view.restricted_by_summoning_sickness())
                    .into(),
                    is_token: (object.kind() == ObjectKind::Token).into(),
                    kicked: cast
                        .is_some_and(|entry| entry.announced_costs.has_optional_additional_cost())
                        .into(),
                    x: cast.map_or(0, |entry| i32::from(entry.x)).into(),
                    exhausted_abilities,
                    ..ObjectNode::default()
                }),
                definition,
                vec![],
            );
            if crate::cards::content_pack::shows_prototype(
                object.definition_id,
                object.mana_cost.as_ref(),
            ) {
                self.nodes[node]
                    .programs
                    .push(vec![inset_word(SpellProfile::Prototype).unwrap()]);
            }
            for counter in perm.counters.iter() {
                self.nodes[node].programs.push(program(&counter)?);
            }
            if let Some(keyword) = cast
                .filter(|_| !object.is_face_down())
                .and_then(|entry| entry.cast_keyword)
            {
                self.nodes[node]
                    .programs
                    .push(fact(TextTerm::CastWith, program(&keyword)?));
            }
            // CR 122.6: kinds put on this appearance this turn; `false` marks
            // those its controller did not put there.
            for (by, kind) in game.state.turn.counters_put_entries(perm.object) {
                let mut put = vec![TextTerm::CounterPutThisTurn.word()];
                put.extend(program(&kind)?);
                if by != perm.controller {
                    put.extend(program(&false)?);
                }
                self.nodes[node].programs.push(put);
            }
            // CR 115.1: seats whose spells or abilities targeted this appearance
            // this turn; `false` marks a seat other than its controller.
            for seat in [perm.controller, PlayerId(1 - perm.controller.0)] {
                if game.state.turn.targeted_by(perm.object, seat) {
                    let mut targeted = vec![TextTerm::TargetedThisTurn.word()];
                    if seat != perm.controller {
                        targeted.extend(program(&false)?);
                    }
                    self.nodes[node].programs.push(targeted);
                }
            }
            if perm.entered_this_turn(game.state.turn.turn_number) {
                self.nodes[node]
                    .programs
                    .push(vec![TextTerm::EnteredThisTurn.word()]);
            }
            if power_up_activations > 0 {
                self.nodes[node].programs.push(vec![
                    TextTerm::PowerUpActivations.word(),
                    (TokenKind::Integer as u16, power_up_activations as i32),
                ]);
            }
            // CR 110.5 status and CR 701/717/723 designations: sparse flags and
            // numbers, so permanents differing only here never share a node.
            if perm.phased_out {
                self.nodes[node]
                    .programs
                    .push(vec![TextTerm::PhasedOut.word()]);
            }
            for designation in perm.designations.iter() {
                let term = designation_term(designation);
                self.nodes[node].programs.push(vec![term.word()]);
            }
            for index in perm.noted_mana_types.iter() {
                let color = program(&Color::COLORS_OR_COLORLESS[index])?;
                let mut fact = vec![TextTerm::NotedManaType.word()];
                fact.extend(color);
                self.nodes[node].programs.push(fact);
            }
            if perm.class_level > 0 {
                self.nodes[node].programs.push(vec![
                    TextTerm::ClassLevel.word(),
                    (TokenKind::Integer as u16, i32::from(perm.class_level())),
                ]);
            }
            for mode in perm.chosen_mode_indices() {
                self.nodes[node].programs.push(vec![
                    TextTerm::ChosenMode.word(),
                    (TokenKind::Integer as u16, mode as i32),
                ]);
            }
            // The owner can have a definition link behind a face-down object.
            // Layered facts still describe only its public battlefield face.
            let shown_face = definition
                .filter(|_| !object.is_face_down())
                .and_then(|id| default_content_pack().definition(id))
                .map(|row| row.printed.as_ref());
            runtime_facts::permanent_programs(
                game,
                id,
                &view,
                self.reads,
                crewers(perm.object),
                spent_types.get(&perm.id).map_or(&[], Vec::as_slice),
                &activation_limits,
                &mut self.nodes[node].programs,
            )?;
            self.effective_characteristics(node, id, &view, shown_face)?;
            self.nodes[node].programs.push(fact(
                TextTerm::EffectiveCharacteristics,
                program(&(&view.types.types, view.keywords))?,
            ));
            if let Some(choice) = self.view.permanent_chosen(perm) {
                self.entry_answer(node, choice)?;
            }
            self.targets.insert(Target::Permanent(id), node);
            self.cards.insert(perm.object, node);
        }
        self.combat_relations();
        self.standing_edges();
        self.combat_history_edges();
        self.zone_cards(seats)?;
        // Allocate all occurrences first: a target may itself be a stack node.
        for (depth, item) in game.state.stack_objects.iter().rev().enumerate() {
            let node = self.stack_node(item, (depth + 1) as i32, None)?;
            if let StackObject::Spell(s) = item {
                self.cards.insert(s.object, node);
            }
            self.targets.insert(item.as_target(), node);
        }
        let visible = self.view;
        for seat in seats {
            let player = self.targets[&Target::Player(seat)];
            for (origin, pooled) in game.pooled_mana_sources(seat, visible) {
                let source = self
                    .cards
                    .get(&origin.object)
                    .copied()
                    .unwrap_or_else(|| self.reference_node(origin.object, pooled.source));
                self.edge(player, source, (EdgeKind::Source, None)).literal =
                    program(&pooled.mana)?;
            }
        }
        self.sideboard(seats, actions);
        for item in game.state.stack_objects.iter() {
            let node = self.targets[&item.as_target()];
            self.stack_links(node, item, &Instructions::stack(item))?;
        }
        for control in game.state.turn.player_controls.iter() {
            let mut text = program(&Effect::ControlPlayer {
                player: crate::state::ability::PlayerSelector::Target(None),
                duration: control.duration,
                extra_turn_after: control.extra_turn_after,
            })?;
            if control.active {
                text.push(TextTerm::PlayerControlActive.word());
            }
            let node = self.node(
                NodeData::Effect(EffectNode {
                    viewer_controls: (control.controller == self.view.viewer).into(),
                    ..EffectNode::default()
                }),
                None,
                text,
            );
            let affected = self.target(Target::Player(control.player));
            self.edge(node, affected, (EdgeKind::Affects, None));
        }
        for effect in game.state.effects.iter() {
            let affected = match effect.affected {
                Affected::Object(object) => self.cards.get(&object).copied(),
                Affected::Player(seat)
                | Affected::NextSpell(seat)
                | Affected::NextSpellOfType(seat, _) => {
                    self.targets.get(&Target::Player(seat)).copied()
                }
            };
            let Some(affected) = affected else { continue };
            let mut text = match &effect.modification {
                Modification::Copy(values) => {
                    let mut text = vec![TextTerm::Copy.word()];
                    text.extend(
                        copiable_definition_tokens_unchecked(values, default_content_pack())
                            .map_err(|error| PolicyInputError::projection(error.to_string()))?
                            .into_iter()
                            .map(|(kind, value)| (kind as u16, value)),
                    );
                    text.extend(program(&effect.duration)?);
                    text
                }
                Modification::GrantActivated(ability) => program(&(
                    Modification::<i32>::GrantActivated(Box::new(
                        crate::cards::tokens::public_activation(ability),
                    )),
                    effect.duration,
                ))?,
                modification => program(&(
                    crate::cards::tokens::public_modification(modification).as_ref(),
                    effect.duration,
                ))?,
            };
            if let Some(selector) = effect.affected.next_spell_selector() {
                text.extend(program(&selector)?);
            }
            let node = self.node(
                NodeData::Effect(EffectNode {
                    viewer_controls: (effect.controller == self.view.viewer).into(),
                    ..EffectNode::default()
                }),
                effect.source,
                text,
            );
            self.edge(node, affected, (EdgeKind::Affects, None));
            if let Some(source) = effect.source_object {
                let source = match effect.duration {
                    EffectDuration::UntilSourceCastFromExile => {
                        crate::agent::shared_effects::pending_exile_cast(game, source)
                            .unwrap_or(source)
                    }
                    _ => source,
                };
                self.object_edge(node, source, (EdgeKind::Source, None));
            }
            if let Some(subject) = effect
                .modification
                .required_defender()
                .and_then(|target| game.attack_target_subject(target))
            {
                let target = self.target(subject);
                self.edge(node, target, (EdgeKind::Attacks, None));
            }
            if let Some(attacker) = effect.modification.required_attacker() {
                self.object_edge(node, attacker, (EdgeKind::Blocks, None));
            }
            if let Modification::SetEnchant(enchant) = &effect.modification {
                if let crate::state::effect::EnchantCreature::Exact(Some(host)) = enchant.as_ref() {
                    self.object_edge(node, *host, (EdgeKind::Attached, None));
                }
            }
            if let Modification::Replacement(replacement) = &effect.modification {
                if let Some(chosen) = chosen_damage_source(replacement) {
                    self.object_edge(node, chosen, (EdgeKind::Source, None));
                }
                // A redirection's destination is as public as a chosen source (CR 614.9).
                match replacement.redirection() {
                    Some((RedirectTarget::Exact(dest), _)) => {
                        self.object_edge(node, dest, answer(AnswerLabel::Target));
                    }
                    Some((RedirectTarget::ExactPlayer(player), _)) => {
                        let target = self.target(Target::Player(player));
                        self.edge(node, target, answer(AnswerLabel::Target));
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    }

    fn effective_characteristics(
        &mut self,
        node: usize,
        permanent: PermanentId,
        view: &Characteristics,
        shown: Option<&PrintedCharacteristics>,
    ) -> Result<(), PolicyInputError> {
        let programs = &mut self.nodes[node].programs;
        if Color::bits(&view.colors) != shown.map_or(0, PrintedCharacteristics::color_bits) {
            programs.push(fact(TextTerm::EffectiveColors, program(&view.colors)?));
        }
        let all_types = view.creature_types.is_all();
        if view.subtypes.as_slice() != shown.map_or([].as_slice(), |face| face.subtypes.as_slice())
            || all_types != shown.is_some_and(PrintedCharacteristics::has_all_creature_types)
        {
            let mut subtypes = program(&view.subtypes.as_slice())?;
            if all_types {
                subtypes.extend(program(&CreatureTypes::All)?);
            }
            programs.push(fact(TextTerm::EffectiveSubtypes, subtypes));
        }
        if view.name != shown.map_or("", |face| face.name.as_str()) {
            let mut name = vec![TextTerm::EffectiveName.word()];
            if !view.name.is_empty() {
                name.push((TokenKind::Text as u16, name_value(&view.name)));
            }
            programs.push(name);
        }
        if view.abilities_lost {
            programs.push(vec![TextTerm::AbilitiesLost.word()]);
        }
        for entry in visible_activations(view) {
            let ability = crate::cards::tokens::public_activation(&entry.ability);
            programs.push(program(&ability)?);
        }
        let printed_abilities = shown.filter(|_| !view.abilities_lost);
        if let Some(ward) = view
            .ward
            .as_ref()
            .filter(|ward| Some(*ward) != printed_abilities.and_then(PrintedCharacteristics::ward))
        {
            programs.push(fact(TextTerm::Ward, program(ward)?));
        }
        if view.firebending > 0 {
            programs.push(fact(
                TextTerm::GrantedFirebending,
                number(view.firebending.into()),
            ));
        }
        let printed_toxic = printed_abilities.map_or(0, |face| toxic_value(&face.statics));
        let toxic = view.toxic_value();
        if toxic != printed_toxic {
            let n = u8::try_from(toxic).unwrap_or(u8::MAX);
            programs.push(program(&StaticAbility::Toxic(n))?);
        }
        if self.view.game.cant_be_blocked(permanent) {
            programs.push(program(&Restriction::CantBeBlocked)?);
        }
        let hexproof_from_lost = printed_abilities.is_some_and(|face| {
            face.statics.iter().any(|ability| {
                matches!(ability, StaticAbility::HexproofFrom(_))
                    && !view.static_abilities.contains(ability)
            })
        });
        if hexproof_from_lost {
            programs.push(vec![TextTerm::HexproofFromLost.word()]);
        }
        for ability in &view.static_abilities {
            if matches!(
                ability,
                StaticAbility::HexproofFrom(_)
                    | StaticAbility::Protection(_)
                    | StaticAbility::Landwalk(_)
                    | StaticAbility::CantBeTargetedBy {
                        permanents: None,
                        ..
                    }
            ) && ((hexproof_from_lost && matches!(ability, StaticAbility::HexproofFrom(_)))
                || !printed_abilities.is_some_and(|face| face.statics.contains(ability)))
            {
                programs.push(program(ability)?);
            }
        }
        Ok(())
    }

    /// Pending copies use their own effective face and have no stack depth yet.
    fn stack_node(
        &mut self,
        item: &StackObject,
        stack_depth: i32,
        copy_face: Option<&Object>,
    ) -> Result<usize, PolicyInputError> {
        let viewer_controls = (item.controller() == self.view.viewer).into();
        let ability = EffectNode {
            viewer_controls,
            stack_depth,
            x: item.x(),
        };
        let node = match item {
            StackObject::Spell(s) => {
                let (card, frame, granted) = match copy_face {
                    Some(face) => (
                        face,
                        self.printed_frame(face, s.controller, || face.mana_value_with_x(s.x)),
                        None,
                    ),
                    None => {
                        let card = &self.view.game.state[s.object];
                        let keywords = self.view.game.spell_keywords(s.object, s.controller);
                        (
                            card,
                            self.live_frame(s.object, card, keywords),
                            (keywords != card.keywords).then_some(keywords),
                        )
                    }
                };
                let node = self.spell_node(
                    ObjectNode {
                        viewer_controls,
                        stack_depth,
                        is_copy: (copy_face.is_some() || !card.is_card()).into(),
                        from_prepared: s.from_prepared.into(),
                        kicked: s.announced_costs.has_optional_additional_cost().into(),
                        x: s.x.into(),
                        zone: ZoneType::Stack as i32 + 1,
                        viewer_owns: (card.owner == self.view.viewer).into(),
                        face_down: card.is_face_down().into(),
                        ..frame
                    },
                    // CR 708.5: its controller may look at a face-down spell.
                    if card.is_face_down() && self.view.shares(s.controller) {
                        card.retained_base().0
                    } else {
                        card.definition_id
                    },
                    s.profile,
                    &s.bound.displayed(),
                    s.leave_stack,
                )?;
                for (definition, _) in s.announced_costs.spliced() {
                    self.nodes[node].programs.push(vec![
                        TextTerm::Revealed.word(),
                        (TokenKind::DefinitionRef as u16, definition.0 as i32),
                    ]);
                }
                if s.announced_costs.was_buyback_paid() {
                    self.nodes[node].programs.push(fact(
                        TextTerm::CastWith,
                        program(&crate::state::stack_object::AnnouncedPrintedCost::Buyback)?,
                    ));
                }
                if s.announced_costs.was_evidence_collected() {
                    self.nodes[node].programs.push(fact(
                        TextTerm::CastWith,
                        program(
                            &crate::state::stack_object::AnnouncedPrintedCost::CollectEvidence,
                        )?,
                    ));
                }
                if s.cast_condition_met() {
                    self.nodes[node]
                        .programs
                        .push(vec![TextTerm::CastConditionMet.word()]);
                }
                if s.flash_cleanup_sacrifice {
                    self.nodes[node].programs.push(fact(
                        TextTerm::CastWith,
                        program(&crate::state::card::StaticAbility::FlashWithCleanupSacrifice)?,
                    ));
                }
                if let Some(name) = s.spent.creature_type() {
                    self.entry_answer(node, &ValueChoice::CreatureType(name.to_owned()))?;
                }
                if let Some(colors) = effective_colors(
                    self.view.game,
                    s.object,
                    self.view.game.global_added_colors(),
                ) {
                    self.nodes[node]
                        .programs
                        .push(fact(TextTerm::EffectiveColors, program(&colors)?));
                }
                if let Some(subtypes) = self
                    .adds_types
                    .then(|| self.view.game.effective_off_battlefield_subtypes(s.object))
                    .flatten()
                {
                    self.nodes[node]
                        .programs
                        .push(fact(TextTerm::EffectiveSubtypes, program(&subtypes)?));
                }
                if let Some(keywords) = granted {
                    self.nodes[node].programs.push(fact(
                        TextTerm::EffectiveCharacteristics,
                        program(&(&card.types.types, keywords))?,
                    ));
                }
                node
            }
            StackObject::TriggeredAbility(t) => self.node(
                NodeData::Effect(ability),
                t.source_definition_id,
                program(&stacked_trigger_rule(t).shown(Some(&t.bound)))?,
            ),
            StackObject::ActivatedAbility(a) => self.node(
                NodeData::Effect(ability),
                Some(a.source_definition_id),
                program(&a.bound.displayed())?,
            ),
        };
        if copy_face.is_none() {
            runtime_facts::stack_object_programs(
                self.view.game,
                item,
                self.reads,
                &mut self.nodes[node].programs,
            )?;
        }
        Ok(node)
    }

    fn stack_links(
        &mut self,
        node: usize,
        item: &StackObject,
        text: &Instructions<'_>,
    ) -> Result<(), PolicyInputError> {
        match item {
            StackObject::Spell(s) => {
                self.cost_objects(node, &s.spent)?;
                if text.reads(crate::state::ability::ContextMask::SPELL_MANA_SOURCES) {
                    for origin in s.spent.mana_sources() {
                        let reference = self.view.reference(origin.object);
                        if reference != VisibleReference::default() {
                            let target = self.reference_node(origin.object, reference);
                            self.edge(node, target, answer(AnswerLabel::Context));
                        }
                    }
                }
                if let Some(recipient) = s.gift_recipient {
                    let target = self.target(Target::Player(recipient));
                    self.edge(node, target, (EdgeKind::Affects, None));
                }
                if let Some(defender) = s
                    .sneak_defender
                    .and_then(|d| self.view.game.attack_target_subject(d))
                {
                    let target = self.target(defender);
                    self.edge(node, target, (EdgeKind::Attacks, None));
                }
            }
            StackObject::TriggeredAbility(t) => {
                if let Some(source) = t.source_object() {
                    self.object_edge(node, source, (EdgeKind::Source, None));
                }
                self.triggering_edge(node, t.context);
            }
            StackObject::ActivatedAbility(a) => {
                self.object_edge(node, a.source_object, (EdgeKind::Source, None));
                self.cost_objects(node, &a.paid)?;
                if let Some(name) = a.paid.creature_type() {
                    self.entry_answer(node, &ValueChoice::CreatureType(name.to_owned()))?;
                }
                if let Some(defender) = a
                    .paid
                    .returned_attack_target()
                    .and_then(|d| self.view.game.attack_target_subject(d))
                {
                    let target = self.target(defender);
                    self.edge(node, target, (EdgeKind::Attacks, None));
                }
                if self.reads.reads(HistoryMask::COMBAT_HITS)
                    && self.view.game.state.permanent_of(a.source_object).is_none()
                {
                    for seat in self.view.game.state.turn.combat_players(a.source_object) {
                        let target = self.target(Target::Player(seat));
                        self.edge(node, target, answer(AnswerLabel::DealtCombatDamageTo));
                    }
                }
            }
        }
        self.bind(
            node,
            text,
            item.targets(),
            &item.answers().clauses,
            item.target_divisions(),
        )
    }

    /// Join exact battlefield appearances after both seats have nodes.
    fn standing_edges(&mut self) {
        let game = self.view.game;
        let turn = &game.state.turn;
        for seat in [self.view.viewer, game.next_player(self.view.viewer)] {
            for id in game.iter_battlefield_including_phased_out(seat) {
                let permanent = game.state.permanents[id].as_ref().unwrap();
                let source = self.cards[&permanent.object];
                if permanent.control_differs_from_entry {
                    let target = self.targets[&Target::Player(permanent.entry_controller())];
                    self.edge(source, target, answer(AnswerLabel::EntryController));
                }
                if self.reads.reads(HistoryMask::DAMAGE_PAIRS) && !turn.damage_pairs.is_empty() {
                    self.permanent_edges(
                        source,
                        turn.damage_pairs.recipients(permanent.object),
                        AnswerLabel::Damaged,
                    );
                }
                if self.reads.reads(HistoryMask::DAMAGE_CONTROLLERS) {
                    for &(by, hit) in turn.damage_controllers() {
                        if hit == permanent.object {
                            let player = self.targets[&Target::Player(by)];
                            self.edge(source, player, answer(AnswerLabel::DamagedByController));
                        }
                    }
                }
                if self.reads.reads(HistoryMask::CREWED) && !turn.crewed_this_turn.is_empty() {
                    self.permanent_edges(
                        source,
                        turn.crewed_vehicles(permanent.object),
                        AnswerLabel::Crewed,
                    );
                }
                if self.reads.reads(HistoryMask::SADDLED) && !turn.saddled_this_turn.is_empty() {
                    self.permanent_edges(
                        source,
                        turn.saddled_mounts(permanent.object),
                        AnswerLabel::Saddled,
                    );
                }
                if let Some(host) = permanent
                    .attached_to
                    .and_then(|host| self.attachment_node(host))
                {
                    self.edge(source, host, (EdgeKind::Attached, None));
                }
                if let Some(ValueChoice::Objects(chosen)) = permanent.chosen.as_deref() {
                    self.permanent_edges(source, chosen.iter().copied(), AnswerLabel::Chosen);
                }
            }
        }
    }

    fn attachment_node(&mut self, host: AttachmentTarget) -> Option<usize> {
        match host {
            AttachmentTarget::Permanent(object) => self.replacement_object(object),
            AttachmentTarget::Card(card) => (self.view.game.state.zones.zone_of(card)
                == Some(ZoneType::Graveyard))
            .then(|| self.replacement_object(card))
            .flatten(),
            AttachmentTarget::Player(seat) => self
                .targets
                .get(&Target::Player(PlayerId(seat as usize)))
                .copied(),
        }
    }

    fn cost_objects(
        &mut self,
        subject: usize,
        receipt: &PaymentReceipt,
    ) -> Result<(), PolicyInputError> {
        for paid in receipt.contributions() {
            let role = match (paid.how, paid.toward) {
                (
                    How::Tapped,
                    Toward::Crew
                    | Toward::Saddle
                    | Toward::Printed
                    | Toward::Station
                    | Toward::Teamwork
                    | Toward::Harmonize,
                ) => answer(AnswerLabel::Tapped),
                (How::Discarded, _) => answer(AnswerLabel::Discarded),
                (How::Beheld, _) => answer(AnswerLabel::Beheld),
                (How::Revealed, _) => answer(AnswerLabel::Revealed),
                (How::Blighted, _) => answer(AnswerLabel::Blighted),
                (How::Chosen, _) => answer(AnswerLabel::Chosen),
                (How::CounterRemoved(_), _) => answer(AnswerLabel::CounterRemoved),
                (How::Unattached, _) => answer(AnswerLabel::Selected),
                _ => continue,
            };
            // The receipt names the card in hand that was chosen. Once the
            // discard has happened (CR 601.2h) the card is shown where it
            // was put.
            let object = match paid.how {
                How::Discarded if !self.cards.contains_key(&paid.object) => self
                    .view
                    .game
                    .state
                    .paid_discard(paid.object)
                    .unwrap_or(paid.object),
                _ => paid.object,
            };
            if let Some(&target) = self.cards.get(&object) {
                let edge = self.edge(subject, target, role);
                if let How::CounterRemoved(kind) = paid.how {
                    edge.literal = program(&kind)?;
                }
            }
        }
        Ok(())
    }

    fn card(&self, object: ObjectId) -> Result<usize, PolicyInputError> {
        self.cards.get(&object).copied().ok_or_else(|| {
            PolicyInputError::projection("offer names a card outside the viewer's board")
        })
    }

    fn target(&mut self, target: Target) -> usize {
        if let Some(&node) = self.targets.get(&target) {
            return node;
        }
        let card = match target {
            Target::GraveyardCard(object) => Some(object),
            Target::ExiledCard(object) => self.view.game.state.discarded_card_now(object),
            _ => None,
        };
        if let Some(&node) = card.and_then(|object| self.cards.get(&object)) {
            return node;
        }
        // A reference can outlast the appearance it names.
        let reference = self.view.target(target).reference;
        let data = match target {
            Target::Permanent(id)
                if self.card_frames && self.view.game.permanent_object(id).is_none() =>
            {
                self.view
                    .game
                    .departed_permanent_lki(id)
                    .map(Self::departed_frame)
            }
            Target::StackSpell(object)
            | Target::GraveyardCard(object)
            | Target::ExiledCard(object) => Some(self.reference_frame(object, reference)),
            _ => None,
        };
        let node = self.node(
            NodeData::Object(data.unwrap_or_default()),
            reference.definition.map(CardDefId),
            vec![],
        );
        self.targets.insert(target, node);
        node
    }

    fn reference_node(&mut self, object: ObjectId, reference: VisibleReference) -> usize {
        self.node(
            NodeData::Object(self.reference_frame(object, reference)),
            reference.definition.map(CardDefId),
            vec![],
        )
    }

    fn reference_frame(&self, object: ObjectId, reference: VisibleReference) -> ObjectNode {
        if !self.card_frames || reference == VisibleReference::default() {
            return ObjectNode::default();
        }
        if let Some(lki) = self.view.game.object_lki(object) {
            return Self::departed_frame(lki);
        }
        if reference.definition.is_some() {
            if let Some(spell) = self.view.game.state.spell_lki.get(&object) {
                return ObjectNode {
                    frame: Some(CardFrame {
                        mana_value: spell.mana_value.into(),
                        ..CardFrame::default()
                    }),
                    ..ObjectNode::default()
                };
            }
            if let Ok(card) = self.view.game.state.object(object) {
                return self.live_frame(object, card, card.keywords);
            }
        }
        ObjectNode::default()
    }

    fn departed_frame(lki: &PermanentLki) -> ObjectNode {
        ObjectNode::with_frame(
            (lki.power, lki.toughness),
            CardFrame {
                plus_one_counters: lki.counters.get(CounterKind::PlusOnePlusOne),
                ..CardFrame::new(
                    &lki.battlefield.types,
                    lki.battlefield.is_legendary,
                    lki.keywords,
                    lki.battlefield.mana_value,
                )
            },
        )
    }

    fn edge(&mut self, source: usize, target: usize, (kind, label): Relation) -> &mut Edge {
        self.edges.push(Edge {
            kind: kind.word(),
            source,
            target,
            span: None,
            slot: 0,
            label,
            literal: Vec::new(),
            offered: None,
        });
        self.edges.last_mut().unwrap()
    }

    fn instruction_edge(
        &mut self,
        node: usize,
        span: Span,
        relation: Relation,
        target: usize,
        slot: usize,
    ) -> &mut Edge {
        let edge = self.edge(node, target, relation);
        edge.span = Some(span);
        edge.slot = slot;
        edge
    }

    fn program_span(&mut self, node: usize, text: Program) -> Span {
        let programs = &mut self.nodes[node].programs;
        let span = Span {
            text: programs.len(),
            start: 0,
            end: text.len(),
        };
        programs.push(text);
        span
    }

    fn pile(&mut self, side: Option<Word>, members: &[usize], count: usize) -> usize {
        let mut text = vec![TextTerm::Pile.word()];
        text.extend(side);
        text.extend(number(count as i32));
        let pile = self.node(NodeData::Effect(EffectNode::default()), None, text);
        for &member in members {
            self.edge(pile, member, answer(AnswerLabel::Cards));
        }
        pile
    }

    fn ask_on(&mut self, holder: usize) {
        self.holder = Some(holder);
    }

    fn object_edge(&mut self, source: usize, object: ObjectId, role: Relation) {
        if let Some(&target) = self.cards.get(&object) {
            self.edge(source, target, role);
        }
    }

    fn triggering_edge(&mut self, source: usize, context: Option<Target>) {
        let Some(context) = context else { return };
        if self.view.target(context).reference != VisibleReference::default() {
            let target = self.target(context);
            self.edge(source, target, answer(AnswerLabel::Context));
        }
    }

    fn bind(
        &mut self,
        source: usize,
        text: &Instructions<'_>,
        targets: &[Target],
        requirements: &[crate::state::bound_program::ClauseId],
        divisions: &[i32],
    ) -> Result<(), PolicyInputError> {
        for (slot, target) in targets.iter().enumerate() {
            let requirement = *requirements
                .get(slot)
                .ok_or_else(|| PolicyInputError::projection("target missing clause"))?;
            self.bind_target(
                source,
                text,
                requirement,
                *target,
                answer(AnswerLabel::Target),
                divisions.get(slot),
            )?;
        }
        Ok(())
    }

    fn bind_target(
        &mut self,
        source: usize,
        text: &Instructions<'_>,
        requirement: crate::state::bound_program::ClauseId,
        target: Target,
        role: Relation,
        division: Option<&i32>,
    ) -> Result<(), PolicyInputError> {
        let (span, operand) = text.binding(requirement, &self.nodes[source].programs[0])?;
        let target = self.target(target);
        let edge = self.instruction_edge(source, span, role, target, operand);
        if let Some(&amount) = division.filter(|&&amount| amount > 0) {
            edge.literal.extend(number(amount));
        }
        Ok(())
    }
}

/// Read the full viewer-safe position and its published question. The caller
/// can request a first-legal prefix after enforcing its own action capacity.
#[cfg(test)]
pub(crate) fn project(game: &Game) -> Result<PolicyInput, PolicyInputError> {
    project_with_offer_limit(game, usize::MAX, true)
}

pub(crate) fn project_with_offer_limit(
    game: &Game,
    limit: usize,
    card_frames: bool,
) -> Result<PolicyInput, PolicyInputError> {
    let space = game
        .action_space()
        .ok_or_else(|| PolicyInputError::projection("policy input requires a decision"))?;
    let viewer = space
        .player
        .ok_or_else(|| PolicyInputError::projection("policy input requires a chooser"))?;
    project_view(game, viewer, Some((space, limit)), card_frames)
}

/// Project the current state for one fixed viewer without following the acting
/// seat. When the viewer is the current chooser, the projection matches
/// `project_with_offer_limit`; otherwise it projects only the viewer-safe board
/// with zero offered actions (for critic bootstrapping at a rollout cut).
pub(crate) fn project_for_player(
    game: &Game,
    viewer: PlayerId,
    limit: usize,
    card_frames: bool,
) -> Result<PolicyInput, PolicyInputError> {
    let decision = game
        .action_space()
        .filter(|space| space.player == Some(viewer))
        .map(|space| (space, limit));
    project_view(game, viewer, decision, card_frames)
}

fn project_view(
    game: &Game,
    viewer: PlayerId,
    decision: Option<(&crate::agent::action::ActionSpace, usize)>,
    card_frames: bool,
) -> Result<PolicyInput, PolicyInputError> {
    let full_actions = decision.map_or(&[][..], |(space, _)| space.actions.as_slice());
    let actions = decision.map_or(&[][..], |(space, limit)| {
        &space.actions[..space.actions.len().min(limit)]
    });
    let visible = game.view(viewer).map_err(|_| {
        PolicyInputError::projection(format!("player index {} is out of bounds", viewer.0))
    })?;
    let mut view = Projection {
        adds_types: game.has_off_battlefield_creature_types(),
        view: &visible,
        reads: game.history_reads(),
        card_frames,
        has_outside_game: false,
        targets: HashMap::new(),
        cards: HashMap::new(),
        remembered_library: Vec::new(),
        nodes: Vec::new(),
        edges: Vec::new(),
        offers: Vec::new(),
        turn: 0,
        holder: None,
        ask_text: Vec::new(),
        ask_term: None,
        ask_span: None,
        remaining: None,
        ask_slot: 0,
        context: Vec::new(),
    };
    view.board(full_actions)?;
    view.play_permissions()?;
    view.delayed_triggers()?;
    let clock = &game.state.turn;
    let playing = game.state.opening().is_none();
    let priority_empty_stack = game
        .action_space()
        .is_some_and(|space| space.kind == crate::agent::action::ActionSpaceKind::Priority)
        && game.state.stack_objects.is_empty();
    let turn = Turn {
        turn: clock.turn_number as i32,
        phase: if playing {
            clock.current_phase_kind() as i32 + 1
        } else {
            0
        },
        step: if playing {
            game.visible_step() as i32 + 1
        } else {
            0
        },
        step_after_passes: if priority_empty_stack {
            game.step_after_passes() as i32 + 1
        } else {
            0
        },
        remaining: 0,
    };
    let day_night = clock
        .day_night
        .as_ref()
        .map(program)
        .transpose()?
        .unwrap_or_default();
    view.turn = view.node(NodeData::Turn(turn), None, day_night);
    if let Some((space, _)) = decision {
        view.decision(space.kind, actions)?;
    } else if let Some(Decision::ManaUpfront { activation, .. }) =
        game.state.suspended_decision.as_ref().map(|s| &s.decision)
    {
        // X is public. The waiting seat sees neither the available values
        // nor the payer's ways to fund the announced cost.
        if activation.needs_x() || activation.announced_x.is_some() {
            view.ask_term = Some(AskTerm::X);
            if let Some(x) = activation.announced_x {
                view.ask_text = number(i32::from(x));
            }
        }
    }
    // Split progress is public even when this viewer has no offered actions.
    if let Some(split) = game
        .state
        .suspended_decision
        .as_ref()
        .and_then(|suspended| suspended.mana_split())
    {
        view.ask_term = Some(AskTerm::AddMana);
        view.ask_text = program(&split.chosen_mana())?;
        view.remaining = Some(i32::from(split.remaining));
    }
    let holder = view.holder.unwrap_or(view.turn);
    view.link_resolving_ability(holder);
    // The ballot is public, even when only the other seat has offers.
    let ballot = game.state.suspended_decision.as_ref().map(|s| &s.decision);
    if let Some(Decision::Vote { player, .. }) = ballot {
        view.ask_term = Some(AskTerm::Vote);
        let chooser = view.target(Target::Player(*player));
        view.context.push((answer(AnswerLabel::Player), chooser));
    } else if let Some(delegation) = game.delegation().filter(|d| d.chooser == viewer) {
        // Even a pass-only priority ask must identify whose resources are in play.
        let owner = view.target(Target::Player(delegation.player));
        view.context.push((answer(AnswerLabel::Player), owner));
    }
    let span = if let Some(span) = view.ask_span.take() {
        span
    } else {
        let programs = &mut view.nodes[holder].programs;
        let mut text = std::mem::take(&mut view.ask_text);
        if let Some(term) = view.ask_term {
            text.insert(0, term.word());
        }
        if let Some(amount) = view.remaining {
            text.extend(number(amount));
        }
        let end = text.len();
        let index = programs.iter().position(|p| *p == text).unwrap_or_else(|| {
            programs.push(text);
            programs.len() - 1
        });
        Span {
            text: index,
            start: 0,
            end,
        }
    };
    if let NodeData::Turn(turn) = &mut view.nodes[view.turn].data {
        turn.remaining = view.remaining.unwrap_or_default();
    }
    for (relation, target) in std::mem::take(&mut view.context) {
        let edge = view.edge(holder, target, relation);
        if holder != target {
            edge.span = Some(span);
        }
    }
    if let Some(Decision::Vote { votes, .. }) = ballot {
        for (slot, vote) in votes.iter().enumerate() {
            let voter = view.target(Target::Player(vote.voter));
            let object = view.card(vote.object)?;
            view.instruction_edge(holder, span, answer(AnswerLabel::By), voter, slot);
            view.instruction_edge(holder, span, answer(AnswerLabel::Voted), object, slot);
        }
    }
    let offers = std::mem::take(&mut view.offers);
    debug_assert_eq!(offers.len(), actions.len());
    for (action, (literal, target)) in offers.into_iter().enumerate() {
        view.edges.push(Edge {
            kind: EdgeKind::Answers.word(),
            source: holder,
            target: target.unwrap_or(holder),
            span: Some(span),
            slot: view.ask_slot,
            label: None,
            literal,
            offered: Some(action),
        });
    }
    let mut input = PolicyInput {
        viewer,
        nodes: view.nodes,
        edges: view.edges,
        turn: view.turn,
        ask: Ask {
            holder,
            span,
            remaining: view.remaining,
        },
        action_metadata: actions
            .iter()
            .map(|action| {
                (
                    action.action_type() as i32,
                    action.declared().unwrap_or(false),
                )
            })
            .collect(),
        writer_graph_changed: view.has_outside_game,
        card_frames,
    };
    stack_objects(&visible, &mut input, view.cards, &view.remembered_library);
    Ok(input)
}

/// Only fold appearances that have no individual graph bindings. A rules
/// equivalence class may still have one member named by a published offer.
fn stack_objects(
    visible: &View<'_>,
    view: &mut PolicyInput,
    objects: HashMap<ObjectId, usize>,
    remembered_library: &[usize],
) {
    let mut bound = vec![false; view.nodes.len()];
    bound[view.ask.holder] = true;
    for edge in &view.edges {
        bound[edge.source] = true;
        bound[edge.target] = true;
    }
    // A remembered rank fixes a card's position even when no edge names it.
    for &row in remembered_library {
        view.writer_graph_changed |= bound[row];
        bound[row] = true;
    }
    let mut candidates: Vec<_> = objects
        .into_iter()
        .filter(|&(_, row)| !bound[row])
        .collect();
    candidates.sort_unstable_by_key(|&(_, row)| row);
    let objects: Vec<_> = candidates.iter().map(|&(object, _)| object).collect();
    let Some(reps) = visible.game.interchangeable_object_reps(&objects, visible) else {
        return;
    };
    let mut removed = vec![false; view.nodes.len()];
    for (i, rep) in reps.into_iter().enumerate() {
        let Some(rep) = rep else { continue };
        let (_, row) = candidates[i];
        let (_, representative) = candidates[rep];
        let node = &view.nodes[row];
        let first = &view.nodes[representative];
        if (node.definition, &node.data, &node.programs)
            == (first.definition, &first.data, &first.programs)
        {
            view.nodes[representative].count += node.count;
            removed[row] = true;
        }
    }
    let mut next = 0;
    let indexes: Vec<_> = removed
        .iter()
        .map(|&removed| {
            let row = next;
            next += usize::from(!removed);
            row
        })
        .collect();
    let mut row = 0;
    view.nodes.retain(|_| {
        let keep = !removed[row];
        row += 1;
        keep
    });
    view.turn = indexes[view.turn];
    view.ask.holder = indexes[view.ask.holder];
    for edge in &mut view.edges {
        edge.source = indexes[edge.source];
        edge.target = indexes[edge.target];
    }
}

fn literal(term: Option<Word>, text: Program) -> Program {
    match term {
        Some(term) => [TextTerm::AnswerTerm.word(), term]
            .into_iter()
            .chain(text)
            .collect(),
        None => text,
    }
}

/// Empty clauses contribute neither words nor a separator to the learned text.
fn append_term(text: &mut Program, part: Program) {
    if part.is_empty() {
        return;
    }
    if !text.is_empty() {
        text.push(TextTerm::NextAnswerTerm.word());
    }
    text.extend(part);
}

/// The object a "source of your choice" replacement was pinned to (CR 609.7a).
fn chosen_damage_source(replacement: &ReplacementEffect) -> Option<ObjectId> {
    match replacement {
        ReplacementEffect::ModifyDamage {
            source: DamageSource::Exact(chosen),
            ..
        } => Some(*chosen),
        _ => None,
    }
}
