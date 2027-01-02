//! Collect catalog and per-face facts together. History is transitive through
//! created definitions, but a payment receipt belongs to its own spell.

use std::{any::Any, collections::BTreeSet};

use super::{CompiledFace, SpentManaRead};
use crate::{
    cards::{content_pack::ContentPack, ContentError},
    flow::{
        history_reads::{HistoryMask, PlayerHistoryFact as Player},
        statics::BoardFeatures,
    },
    state::{
        ability::{
            AttackSize, BoundController, Condition, Effect, EffectValue,
            HistoryTurn::{LastTurn, ThisTurn},
            ObjectProperty, ObjectSelector, Program, TriggerCondition, TriggerSubject,
            TurnOccurrence, TurnStep,
        },
        bound_program::SegmentFacts,
        card::{
            AlternativeCost, CardDefId, DamageTransform, Keyword, ObjectDefinition,
            PrintedCharacteristics, ReplacementEffect, TokenReplacement, TransformAction,
        },
        effect::Modification,
        permission::PlayScope,
        predicate::{CardPredicate, SourceRelation},
        walk::{Visitor, Walk},
    },
};

#[derive(Clone, Default)]
pub(crate) struct CatalogQueries {
    pub(crate) graveyard_order: Vec<CardPredicate>,
    pub(crate) mana_sources: Vec<CardPredicate>,
    pub(crate) cast_names: BTreeSet<Box<str>>,
}

fn include(predicates: &mut Vec<CardPredicate>, predicate: &CardPredicate) {
    if !predicates.contains(predicate) {
        predicates.push(predicate.clone());
    }
}

#[derive(Clone)]
pub(crate) enum Reference {
    Token(Box<str>),
    Emblem(Box<str>),
    Card(Box<str>),
}

impl Reference {
    fn resolve(&self, pack: &ContentPack) -> Option<CardDefId> {
        match self {
            Self::Token(key) => pack.token_id(key),
            Self::Emblem(key) => pack.emblem_id(key),
            Self::Card(name) => pack.definition_id(name),
        }
    }
}

#[derive(Default)]
struct Analysis<'a> {
    catalog: Option<&'a mut CatalogQueries>,
    references: Option<&'a mut Vec<Reference>>,
    runtime_op: Option<&'static str>,
    accesses_outside_game: bool,
    reads: HistoryMask,
    spent: Option<SpentManaRead>,
    cast_completed: Option<Box<Condition>>,
    conflicting_cast_conditions: bool,
    // Walk visits the comparison before its operands. Only the exact
    // operand covered by a turn flag can skip its object-history read.
    skip_value: Option<*const EffectValue>,
}

pub(crate) fn spent_mana_read(face: &PrintedCharacteristics) -> Option<SpentManaRead> {
    let mut analysis = Analysis::default();
    face.walk(&mut analysis);
    analysis.spent
}

pub(crate) fn history(program: &impl Walk) -> HistoryMask {
    let mut analysis = Analysis::default();
    program.walk(&mut analysis);
    analysis.reads
}

/// An edited printing can create different tokens from the registered face.
/// Resolve its references against the same closed catalog as the roster.
pub(crate) fn face_history(
    pack: &ContentPack,
    id: CardDefId,
    face: &PrintedCharacteristics,
) -> HistoryMask {
    if pack.compiled(id, face).is_some() {
        return pack.transitive_history(id);
    }
    let mut references = Vec::new();
    let mut analysis = Analysis {
        references: Some(&mut references),
        ..Default::default()
    };
    face.walk(&mut analysis);
    let mut reads = analysis.reads;
    let back = pack.definition(id).and_then(|row| row.back_face.as_deref());
    for child in history_children(pack, &references, back) {
        reads.include(child.map_or(HistoryMask::ALL, |child| pack.transitive_history(child)));
    }
    reads
}

pub(crate) fn history_children<'a>(
    pack: &'a ContentPack,
    references: &'a [Reference],
    back: Option<&'a str>,
) -> impl Iterator<Item = Option<CardDefId>> + 'a {
    references
        .iter()
        .map(|r| r.resolve(pack))
        .chain(back.map(|name| pack.definition_id(name)))
}

pub(crate) fn analyze_face(
    face: &PrintedCharacteristics,
    catalog: Option<&mut CatalogQueries>,
) -> Result<CompiledFace, ContentError> {
    let mut references = Vec::new();
    let mut analysis = Analysis {
        references: catalog.as_ref().map(|_| &mut references),
        catalog,
        ..Default::default()
    };
    face.walk(&mut analysis);
    if let Some(op) = analysis.runtime_op {
        return Err(ContentError(format!(
            "{} contains runtime-only Effect::{op}",
            face.name
        )));
    }
    // The catalog walk includes inset faces for dependencies. A spell only
    // inherits its own text, even when the other half has a capture.
    if face.inset.is_some() && analysis.cast_completed.is_some() {
        let mut spell = Analysis::default();
        face.spell_effects.walk(&mut spell);
        analysis.cast_completed = spell.cast_completed;
        analysis.conflicting_cast_conditions = spell.conflicting_cast_conditions;
    }
    if analysis.conflicting_cast_conditions {
        return Err(ContentError(format!(
            "{} has more than one distinct AsCast condition (v61 stores one)",
            face.name
        )));
    }
    let segment = |program: &Program| match program {
        Program::Effects(effects) => SegmentFacts::of(effects)
            .map(Some)
            .ok_or_else(|| ContentError(format!("{} has too many target clauses", face.name))),
        Program::Modes(_) => Ok(None),
    };
    Ok(CompiledFace {
        history: analysis.reads,
        spell: segment(&face.spell_effects)?,
        triggers: face
            .abilities
            .iter()
            .map(|ability| {
                Ok(super::CompiledTrigger {
                    reads: ability.trigger_rule().context_reads(),
                    segment: segment(&ability.program)?,
                })
            })
            .collect::<Result<_, ContentError>>()?,
        spent: analysis.spent,
        board: BoardFeatures::of(face),
        payment: crate::flow::mana::PaymentProfileBuilder::printed(face),
        cast_completed: analysis.cast_completed,
        #[cfg(any(feature = "python", test))]
        accesses_outside_game: analysis.accesses_outside_game,
        references: references.into_boxed_slice(),
    })
}

impl Analysis<'_> {
    fn reference(&mut self, kind: fn(Box<str>) -> Reference, name: &str) {
        if let Some(references) = &mut self.references {
            references.push(kind(name.into()));
        }
    }

    fn effect(&mut self, effect: &Effect) {
        match effect {
            // Runtime-only until Phase 5 (move to RuntimeOp).
            Effect::BindColor { .. } => self.runtime_op = Some("BindColor"),
            Effect::RestoreController(_) => self.runtime_op = Some("RestoreController"),
            Effect::EnterRoom { .. } => self.runtime_op = Some("EnterRoom"),
            Effect::ChooseRingBearer { .. } => self.runtime_op = Some("ChooseRingBearer"),
            Effect::Enlist => self.runtime_op = Some("Enlist"),
            Effect::Learn => self.accesses_outside_game = true,
            Effect::SetDayNight(_) => self.reads.include(Player::SpellsCast.bit(LastTurn)),
            Effect::NoteManaTypeSpent => {
                self.spent.get_or_insert_default().colors = true;
                self.reads.include(HistoryMask::MANA_SPENT);
            }
            Effect::CreateEmblem { key } => self.reference(Reference::Emblem, key),
            Effect::MeldExiled { result, .. } => self.reference(Reference::Card, result),
            Effect::Investigate { token }
            | Effect::CreateToken { token, .. }
            | Effect::Endure { token, .. }
            | Effect::Fabricate { token, .. }
            | Effect::Incubate { token, .. }
            | Effect::Amass { token, .. } => self.reference(Reference::Token, token),
            _ => {}
        }
    }
}

fn modification<N>(change: &Modification<N>) -> HistoryMask {
    match change {
        Modification::FirstCoinFlipWins => Player::FlippedCoin.bit(ThisTurn),
        Modification::ReuseExhaustOnceEachTurn => Player::ExhaustActivations.bit(ThisTurn),
        _ => HistoryMask::EMPTY,
    }
}

pub(super) fn predicate_history(reads: &mut HistoryMask, p: &CardPredicate) {
    use crate::state::predicate::PredicateDomain as D;
    for (read, fact) in [
        (D::DAMAGE_TAKEN, HistoryMask::DAMAGE_TAKEN),
        (D::DAMAGE_DEALT, HistoryMask::DAMAGE_DEALT),
        (D::COUNTERS_PUT, HistoryMask::COUNTERS_PUT),
        (D::CREWED, HistoryMask::CREWED),
        (D::SADDLED, HistoryMask::SADDLED),
        (D::ATTACKS, HistoryMask::ATTACKS),
        (D::ENTRY, HistoryMask::ENTRY),
        (D::FROM_GRAVEYARD_MOVE, HistoryMask::GRAVEYARD_ARRIVAL),
        (D::DISCARDED, HistoryMask::DISCARDED),
    ] {
        if p.reads(read) {
            reads.include(fact);
        }
    }
}

pub(super) fn value_history(value: &EffectValue) -> HistoryMask {
    match value {
        EffectValue::PermanentsEnteredThisTurn { .. } => HistoryMask::ENTERED_PERMANENTS,
        EffectValue::TurnHistory { count, turn, .. } => Player::count_reads(*count, *turn),
        EffectValue::CreaturesDiedThisTurn { .. } => HistoryMask::DIED_THIS_TURN,
        EffectValue::AttackedThisTurn(_) | EffectValue::AttackedThisTurnBy { .. } => {
            HistoryMask::ATTACKS
        }
        EffectValue::DamageDealtThisTurn { .. } => HistoryMask::DAMAGE_DEALT_LOG,
        EffectValue::DamageSourcesThisTurn { .. } => {
            HistoryMask::DAMAGE_DEALT_LOG.union(HistoryMask::DAMAGE_SOURCES)
        }
        EffectValue::SpellsCastThisTurn { .. } => Player::SpellsCast.bit(ThisTurn),
        _ => HistoryMask::EMPTY,
    }
}

/// Only cast completion needs a predicate beyond the normal announcement,
/// trigger context and resolved continuous-effect records.
#[derive(Debug, PartialEq, Eq)]
enum EvaluationTime {
    Announcement,
    CastCompleted(Box<Condition>),
    TriggerOccurrence,
    ResolutionStart,
    Continuous,
}

impl EvaluationTime {
    /// Classify the enclosing read, not all the operands in its subtree.
    /// For example, an X inside a damage floor is announced, while the
    /// comparison itself runs at each proposed damage event.
    fn of(node: &dyn Any) -> Option<Self> {
        if let Some(Condition::AsCast(inner)) = node.downcast_ref() {
            return Some(Self::CastCompleted(inner.clone()));
        }
        if let Some(value) = node.downcast_ref::<EffectValue>() {
            return match value {
                EffectValue::X => Some(Self::Announcement),
                EffectValue::TriggeringAmount | EffectValue::TriggeringSpellModes => {
                    Some(Self::TriggerOccurrence)
                }
                _ => None,
            };
        }
        if let Some(change) = node.downcast_ref::<Modification<EffectValue>>() {
            return match change {
                Modification::SpellCost(_) => Some(Self::ResolutionStart),
                Modification::NextSpellCost(_) => Some(Self::Announcement),
                _ => None,
            };
        }
        match node.downcast_ref::<DamageTransform>() {
            Some(DamageTransform::AtLeast(_) | DamageTransform::Add(_)) => Some(Self::Continuous),
            _ => None,
        }
    }
}

impl Visitor for Analysis<'_> {
    fn node(&mut self, node: &dyn Any) {
        let reads = if let Some(trigger) = node.downcast_ref::<TriggerCondition>() {
            match trigger {
                TriggerCondition::Expend(_) => Player::ManaSpentCasting.bit(ThisTurn),
                TriggerCondition::BecomesTapped {
                    first_this_turn: true,
                    ..
                } => HistoryMask::FIRST_TAP,
                TriggerCondition::PutsCountersOn {
                    first_this_turn: true,
                    ..
                } => HistoryMask::COUNTERS_PUT,
                TriggerCondition::BecomesTargeted {
                    first_this_turn: true,
                    ..
                } => HistoryMask::TARGETED_THIS_TURN,
                TriggerCondition::Attacks {
                    nth: Some(_),
                    attackers,
                    ..
                } => {
                    if matches!(attackers, AttackSize::TotalPowerAtLeast(_)) {
                        HistoryMask::ATTACKS.union(Player::MaxAttackBatchPower.bit(ThisTurn))
                    } else {
                        HistoryMask::ATTACKS
                    }
                }
                TriggerCondition::Draws { nth: Some(_), .. } => Player::CardsDrawn.bit(ThisTurn),
                TriggerCondition::Casts { nth: Some(_), .. }
                | TriggerCondition::Casts {
                    min_nth: Some(_), ..
                } => Player::SpellsCast.bit(ThisTurn),
                TriggerCondition::GainsLife { nth: Some(_), .. } => Player::LifeGains.bit(ThisTurn),
                TriggerCondition::BeginningOf {
                    step: TurnStep::SecondMain,
                    ..
                } => Player::PostcombatMains.bit(ThisTurn),
                _ => return,
            }
        } else if let Some(value) = node.downcast_ref::<EffectValue>() {
            if self.skip_value == Some(std::ptr::from_ref(value)) {
                self.skip_value = None;
                return;
            }
            match value {
                EffectValue::ManaSpentToCast { color, from } => {
                    let spent = self.spent.get_or_insert_default();
                    spent.colors |= color.is_some();
                    match from {
                        Some(p) => {
                            spent.sources = true;
                            if let Some(catalog) = &mut self.catalog {
                                include(&mut catalog.mana_sources, p);
                            }
                            HistoryMask::MANA_SPENT.union(HistoryMask::MANA_SOURCES)
                        }
                        None => HistoryMask::MANA_SPENT,
                    }
                }
                EffectValue::ColorsSpentToCast => {
                    self.spent.get_or_insert_default().colors = true;
                    HistoryMask::MANA_SPENT
                }
                _ => value_history(value),
            }
        } else if let Some(condition) = node.downcast_ref::<Condition>() {
            if let Some(EvaluationTime::CastCompleted(inner)) = EvaluationTime::of(condition) {
                match &self.cast_completed {
                    Some(first) => self.conflicting_cast_conditions |= *first != inner,
                    None => self.cast_completed = Some(inner),
                }
                return;
            }
            match condition {
                Condition::CastAnotherNamedThisGame { named } => {
                    if let Some(catalog) = &mut self.catalog {
                        catalog.cast_names.insert(named.clone());
                    }
                    Player::SpellsCast.bit(ThisTurn)
                }
                Condition::CastThisTurn {
                    from_hand: true, ..
                } => Player::SpellsCastFromHand.bit(ThisTurn),
                Condition::CastThisTurn { .. }
                | Condition::CastAnotherThisTurn(_)
                | Condition::FirstSpellOfGame => Player::SpellsCast.bit(ThisTurn),
                Condition::WarpedThisTurn { .. } => Player::Warped.bit(ThisTurn),
                Condition::BentAllFourThisTurn => Player::Bent.bit(ThisTurn),
                Condition::AttackedThisCombat { .. } => HistoryMask::ATTACKS,
                Condition::DealtCombatDamageBy { .. } => HistoryMask::COMBAT_HITS,
                Condition::PutCounterOnSourceThisTurn { .. } => HistoryMask::SOURCE_COUNTERS_PUT,
                Condition::SourceDealtCombatDamage => HistoryMask::SOURCE_COMBAT_DAMAGE,
                Condition::SourceDealtDamage => HistoryMask::SOURCE_DAMAGE,
                Condition::SourceDamagedCreatureThisTurn => HistoryMask::DAMAGE_PAIRS,
                Condition::SpellManaFrom(p) | Condition::TriggeringSpellManaFrom(p) => {
                    self.spent.get_or_insert_default().sources = true;
                    let spell = matches!(condition, Condition::SpellManaFrom(_));
                    if spell || p.source_relation() != Some(SourceRelation::This) {
                        if let Some(catalog) = &mut self.catalog {
                            include(&mut catalog.mana_sources, p);
                        }
                    }
                    if spell {
                        HistoryMask::MANA_SPENT.union(HistoryMask::MANA_SOURCES)
                    } else {
                        HistoryMask::MANA_SOURCES
                    }
                }
                Condition::PermanentLeftThisTurn { nonland, .. } => if *nonland {
                    Player::NonlandPermanentsLeft
                } else {
                    Player::PermanentsLeft
                }
                .bit(ThisTurn),
                Condition::PerformedThisTurn { any_of, .. } => Player::performed_reads(any_of),
                Condition::FirstOfTurn(TurnOccurrence::CombatPhase) => {
                    Player::CombatPhases.bit(ThisTurn)
                }
                Condition::FirstOfTurn(TurnOccurrence::EndStep) => Player::EndSteps.bit(ThisTurn),
                Condition::Compare { left, .. } if condition.is_default_attacked_this_turn() => {
                    self.skip_value = Some(std::ptr::from_ref(left.as_ref()));
                    Player::Attacked.bit(ThisTurn)
                }
                Condition::Compare { left, .. } if condition.is_land_entered_this_turn() => {
                    self.skip_value = Some(std::ptr::from_ref(left.as_ref()));
                    Player::LandEntered.bit(ThisTurn)
                }
                _ => return,
            }
        } else if let Some(p) = node.downcast_ref::<CardPredicate>() {
            return predicate_history(&mut self.reads, p);
        } else if let Some(effect) = node.downcast_ref::<Effect>() {
            return self.effect(effect);
        } else if let Some(PlayScope::OutsideGame) = node.downcast_ref::<PlayScope>() {
            self.accesses_outside_game = true;
            return;
        } else if let Some(selector) = node.downcast_ref::<ObjectSelector>() {
            match selector {
                ObjectSelector::OutsideGame => {
                    self.accesses_outside_game = true;
                    return;
                }
                ObjectSelector::DrawnThisTurn => HistoryMask::DRAWN,
                ObjectSelector::GraveyardTopMatching { predicate, .. } => {
                    if let Some(catalog) = &mut self.catalog {
                        include(&mut catalog.graveyard_order, predicate);
                    }
                    HistoryMask::GRAVEYARD_ORDER
                }
                _ => return,
            }
        } else if let Some(property) = node.downcast_ref::<ObjectProperty>() {
            match property {
                ObjectProperty::DamageDealtThisTurn => HistoryMask::DAMAGE_RECEIVED_AMOUNT,
                ObjectProperty::CrewersThisTurn => HistoryMask::CREWED,
                ObjectProperty::ManaSpent => HistoryMask::MANA_SPENT,
                ObjectProperty::ColorsSpent => {
                    self.spent.get_or_insert_default().colors = true;
                    HistoryMask::MANA_SPENT
                }
                _ => return,
            }
        } else if let Some(subject) = node.downcast_ref::<TriggerSubject>() {
            match subject {
                TriggerSubject::CrewedByThis { .. } => HistoryMask::CREWED,
                TriggerSubject::CreatureDamagedByThis => HistoryMask::DAMAGE_PAIRS,
                _ => return,
            }
        } else if let Some(change) = node.downcast_ref::<Modification>() {
            modification(change)
        } else if let Some(change) = node.downcast_ref::<Modification<EffectValue>>() {
            modification(change)
        } else if let Some(BoundController::DamagedBySourceInCombat) = node.downcast_ref() {
            HistoryMask::COMBAT_HITS
        } else if let Some(Keyword::Daybound | Keyword::Nightbound) = node.downcast_ref() {
            Player::SpellsCast.bit(LastTurn)
        } else if let Some(AlternativeCost::Surge(_)) = node.downcast_ref() {
            Player::SpellsCast.bit(ThisTurn)
        } else if let Some(replacement) = node.downcast_ref::<ReplacementEffect>() {
            match replacement {
                ReplacementEffect::ExileIfWouldDie { damaged_by, .. } if !damaged_by.is_any() => {
                    HistoryMask::DAMAGE_CONTROLLERS
                }
                ReplacementEffect::AddTokens { token, .. } => {
                    return self.reference(Reference::Token, token)
                }
                ReplacementEffect::AsEntersCreateEmblem { emblem } => {
                    return self.reference(Reference::Emblem, emblem)
                }
                _ => return,
            }
        } else if let Some(TransformAction::CreateEmblem { emblem }) = node.downcast_ref() {
            return self.reference(Reference::Emblem, emblem);
        } else if let Some(replacement) = node.downcast_ref::<TokenReplacement>() {
            match replacement {
                TokenReplacement::Token(key) => self.reference(Reference::Token, key),
                TokenReplacement::Each(keys) => {
                    for key in keys {
                        self.reference(Reference::Token, key);
                    }
                }
                _ => {}
            }
            return;
        } else if let Some(ObjectDefinition {
            back_face: Some(name),
            ..
        }) = node.downcast_ref()
        {
            return self.reference(Reference::Card, name);
        } else {
            return;
        };
        self.reads.include(reads);
    }
}

#[test]
fn evaluation_times_follow_the_rule_that_owns_the_read() {
    use crate::cards::content_pack::default_content_pack;
    use EvaluationTime::*;
    #[derive(Default)]
    struct Census(Vec<EvaluationTime>);
    impl Visitor for Census {
        fn node(&mut self, node: &dyn Any) {
            if let Some(time) = EvaluationTime::of(node) {
                if !self.0.contains(&time) {
                    self.0.push(time);
                }
            }
        }
    }
    let pack = default_content_pack();
    for (name, mut expected) in [
        ("Faerie Fencing", vec![Announcement]),
        ("Rowan, Scion of War", vec![ResolutionStart]),
        ("Ojer Axonil, Deepest Might", vec![Continuous]),
    ] {
        let id = pack.definition_id(name).unwrap();
        let face = &pack.definition(id).unwrap().printed;
        let capture = &pack.compiled(id, face).unwrap().cast_completed;
        assert_eq!(capture.is_some(), name == "Faerie Fencing");
        if let Some(condition) = capture {
            expected.push(CastCompleted(condition.clone()));
        }
        let mut census = Census::default();
        face.walk(&mut census);
        assert_eq!(census.0, expected, "{name}");
    }
    assert_eq!(
        EvaluationTime::of(&EffectValue::TriggeringAmount),
        Some(TriggerOccurrence)
    );
}

#[test]
fn edited_spell_captures_deduplicate_and_preserve_the_v61_limit() {
    let check = |condition| Effect::If {
        condition: Box::new(Condition::AsCast(Box::new(condition))),
        then: vec![],
        otherwise: vec![],
    };
    let mut face = PrintedCharacteristics {
        spell_effects: vec![check(Condition::YourTurn), check(Condition::YourTurn)].into(),
        ..Default::default()
    };
    let compiled = analyze_face(&face, None).unwrap();
    assert_eq!(
        compiled.cast_completed.as_deref(),
        Some(&Condition::YourTurn)
    );
    face.spell_effects = vec![check(Condition::YourTurn), check(Condition::DuringCombat)].into();
    assert!(analyze_face(&face, None).is_err());
    // A second predicate on the inset belongs to a different spell.
    face.spell_effects = vec![check(Condition::DuringCombat)].into();
    face.inset = Some(crate::state::card::InsetSpell::Adventure(
        std::sync::Arc::new(face.clone()),
    ));
    face.spell_effects = vec![check(Condition::YourTurn)].into();
    assert_eq!(
        analyze_face(&face, None).unwrap().cast_completed,
        compiled.cast_completed
    );
    face.spell_effects = Default::default();
    assert!(analyze_face(&face, None).unwrap().cast_completed.is_none());
}
