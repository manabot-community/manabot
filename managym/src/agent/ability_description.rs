//! Human descriptions derived from the same ability/effect definitions that resolve.
//! Offers, public stack inspection and text capture share this projection. It never
//! evaluates hidden state or predicts an outcome; unbound quantities remain symbolic.
use crate::state::ability::{GreatestProperty, Program, TriggerCarrier, TriggerRuleBody};
use crate::state::permission::{LeaveStack, PlayCost, PlayDuration, PlayKeyword};
use crate::state::stack_object::AdditionalCostKind;

use std::borrow::Cow;

use crate::cards::content_pack::default_content_pack;
use crate::flow::{trigger::PendingTrigger, view::View};
use crate::state::ability::{EachSelector, Modes, WhenKicked, SELECT_EXACTLY_MAX};
use crate::state::payment::Toward;
use crate::state::stack_object::{TriggerOccurrence, TriggeredAbilityOnStack};
use crate::state::{
    ability::{
        Actor, Aggregate, ArithmeticOp, AttachHost, AttackSize, BoundController, CastFrom,
        CastManaValue, CastWindow, CompareOp, Condition, CopyTargets, DamageKind,
        DamageRecipientFilter, DayNight, DelayedEventRef, DelayedExpiry, DelayedFrequency, Effect,
        EffectValue, EntersUnder, EntryCounters, Except, ExileStop, ExileViewer, HistoryTurn,
        KeywordAction, LibraryEnd, LinkedChooser, LinkedExile, LookDuration, ManaTypeSource,
        ObjectClause, ObjectProperty, ObjectSelector, PaymentCost, Per, PlayerQuantity,
        PlayerSelector, SpellTargetFilter, SpellTargetQuantifier, StackAbilityKind, TargetChooser,
        TargetRequirement, TargetSpec, TargetsTogether, TriggerCondition, TriggerRule,
        TriggerSubject, TriggeredAbility, TurnCount, TurnOccurrence, TurnStep, Whose,
    },
    card::{
        ActivatedAbilityDefinition, ActivationRestrictions, ActivationZone, AdditionalCost,
        BlockRestriction, CardType, DamageRecipient, DamageSource, DamageTransform, GraveyardMover,
        Keyword, Keywords, NameFilter, PrintedCharacteristics, ReplacementEffect, ReplacementZone,
        Restriction, Skipped, SourceQuality, StateBasedAction, StaticAbility, StaticRestriction,
        StaticScope, ValueChoiceKind,
    },
    cost_modification::{
        CastOrigin, CostChange, CostModification, CostSubject, CostTarget, ManaAmount,
    },
    effect::{CopyException, EffectDuration, MaxHandSize, Modification},
    mana::{Color, Mana, ManaCost, ManaSpending, SpendEffect},
    payment::How,
    permanent::CounterKind,
    predicate::{CardPredicate, SourceRelation},
    zone::ZoneType,
};

mod static_ability;
pub(crate) use static_ability::{
    landwalk_description, play_terms_description, static_ability_description, ward_description,
};

/// Bindings available when describing a particular occurrence of a trigger.
#[derive(Clone, Copy)]
struct TriggerText<'a> {
    noun: &'static str,
    amount: i32,
    /// The event counted something other than damage or life lost, so an
    /// unbound triggering amount reads "that many".
    amount_counted: bool,
    moved_plural: bool,
    selected_plural: bool,
    x: Option<(&'static str, i32)>,
    /// Bit `n` set: target clause `n` may choose more than one player, so
    /// `PlayerSelector::TargetClause(n)` reads "each target player".
    multi_player_clauses: u64,
    /// The spec a back-reference such as `ObjectSelector::Target(None)` reads.
    active_target: Option<&'a TargetSpec>,
}

impl TriggerText<'_> {
    fn symbolic(noun: &'static str) -> Self {
        Self {
            noun,
            amount: 0,
            amount_counted: false,
            x: None,
            moved_plural: false,
            selected_plural: true,
            multi_player_clauses: 0,
            active_target: None,
        }
    }

    fn selecting(self, max: &EffectValue) -> Self {
        Self {
            selected_plural: *max != EffectValue::Fixed(1),
            ..self
        }
    }

    /// "target creature", whether this use declares it or refers back to it.
    fn chosen(self, declared: &Option<Box<TargetSpec>>) -> Option<String> {
        declared
            .as_deref()
            .or(self.active_target)
            .map(target_description)
    }

    /// The symbolic context for an instruction's amount, which reads the
    /// enclosing targeting clause and nothing else of the trigger.
    fn targeting_only(self) -> Self {
        TriggerText {
            active_target: self.active_target,
            ..TriggerText::symbolic("permanent")
        }
    }
}

/// One entry per projection. CR 113.7a: two appearances of the same
/// definition can have different faces. Borrow the exact face for this pass.
#[derive(Default)]
pub(crate) struct TriggerDescriptions<'a> {
    previous: Option<(&'a PrintedCharacteristics, &'a TriggerOccurrence, String)>,
}

impl<'a> TriggerDescriptions<'a> {
    fn describe(
        &mut self,
        visible: &View<'_>,
        trigger: &'a TriggerOccurrence,
        face: Option<&'a PrintedCharacteristics>,
        rule: TriggerRule<'_>,
        modes: Option<&[usize]>,
    ) -> Cow<'_, str> {
        let render = || {
            trigger_description(
                face,
                trigger
                    .source_object()
                    .map_or("Player", |source| visible.game.unnamed_label(source)),
                rule,
                modes,
                trigger.x,
                trigger.triggering_amount,
            )
        };
        let Some(face) = face.filter(|face| {
            !face.name.is_empty()
                // CR 700.2: even an empty selection differs from the full menu.
                && (modes.is_none() || rule.modes().is_none())
                && (trigger.inline.is_none() || matches!(rule.event, TriggerCarrier::Delayed))
        }) else {
            return Cow::Owned(render());
        };
        let hit = self.previous.as_ref().is_some_and(|(last_face, last, _)| {
            std::ptr::eq(*last_face, face)
                && last.ability_index == trigger.ability_index
                && last.x == trigger.x
                && last.triggering_amount == trigger.triggering_amount
                // Delayed occurrences share a slot even when their rules differ.
                && last.inline == trigger.inline
        });
        if !hit {
            self.previous = None;
        }
        let (_, _, text) = self
            .previous
            .get_or_insert_with(|| (face, trigger, render()));
        Cow::Borrowed(text)
    }

    pub(crate) fn pending(
        &mut self,
        visible: &View<'a>,
        trigger: &'a PendingTrigger,
    ) -> Option<Cow<'_, str>> {
        let modes = trigger.bound.chosen_modes();
        Some(self.describe(
            visible,
            trigger,
            visible.game.pending_trigger_face(trigger),
            visible.game.pending_trigger_rule(trigger)?,
            (trigger.modes_chosen || !modes.is_empty()).then_some(modes.as_slice()),
        ))
    }

    pub(super) fn stacked(
        &mut self,
        visible: &View<'_>,
        trigger: &'a TriggeredAbilityOnStack,
    ) -> String {
        let rule = crate::flow::resolution::stacked_trigger_rule(trigger);
        // A spell's cast trigger it acquired from a static names its grantor.
        let grantor = matches!(
            rule.event,
            TriggerCarrier::Condition(condition) if *condition.leaf() == TriggerCondition::YouCastThis
        )
        .then(|| visible.game.state.permanents[trigger.acquired?.grantor()?].as_ref())
        .flatten();
        let text = self.describe(
            visible,
            trigger,
            crate::flow::resolution::stacked_trigger_face(trigger),
            rule,
            Some(&trigger.bound.chosen_modes()),
        );
        match grantor {
            Some(permanent) => format!(
                "{text} (granted by {})",
                visible.game.observed_object_name(permanent.object)
            ),
            None => text.into_owned(),
        }
    }
}

/// A triggered ability's text with its X filled in where its event binds
/// one (`bound_x`). A trigger announces no X (CR 107.3); an entering
/// permanent's own trigger reads its spell's X (CR 107.3m).
fn trigger_description(
    object: Option<&PrintedCharacteristics>,
    unnamed: &str,
    rule: TriggerRule<'_>,
    chosen_modes: Option<&[usize]>,
    x: i32,
    triggering_amount: i32,
) -> String {
    let room = match rule.event {
        TriggerCarrier::DungeonRoom(dungeon, room) => Some((dungeon, room)),
        _ => None,
    };
    let name = match (room, object) {
        (Some((dungeon, _)), _) => dungeon.name(),
        (None, Some(object)) if !object.name.is_empty() => &object.name,
        _ => unnamed,
    };
    let (event, triggering) = match rule.event {
        TriggerCarrier::Condition(condition) => {
            let attached = if object
                .is_some_and(|object| object.subtypes.iter().any(|subtype| subtype == "Equipment"))
            {
                "equipped creature"
            } else {
                "enchanted creature"
            };
            (
                Some(condition_description(condition, attached)),
                TriggerText {
                    amount: triggering_amount,
                    amount_counted: matches!(
                        condition.leaf(),
                        TriggerCondition::GainsLife { .. }
                            | TriggerCondition::PutsCountersOn { .. }
                            | TriggerCondition::NthCounter { .. }
                            | TriggerCondition::Chapter { .. }
                    ),
                    x: bound_x(condition).map(|label| (label, x)),
                    ..TriggerText::symbolic(triggering_noun(condition))
                },
            )
        }
        event => (
            match event {
                TriggerCarrier::Madness => Some("Madness".into()),
                TriggerCarrier::Delayed => Some("delayed ability".into()),
                TriggerCarrier::DungeonRoom(dungeon, room) => default_content_pack()
                    .dungeon_room(dungeon, room)
                    .map(|room| room.name.into()),
                _ => None,
            },
            TriggerText {
                amount: triggering_amount,
                x: Some(("that many", x)),
                ..TriggerText::symbolic("permanent")
            },
        ),
    };
    let intervening = rule
        .intervening_if
        .map(|condition| condition_text_in(triggering, condition));
    // A chosen modal trigger reads as the modes it will run (CR 700.2).
    let program = match (rule.modes(), chosen_modes) {
        (Some(_), Some([])) => "no modes chosen".into(),
        (Some(_), Some(chosen_modes)) => {
            let modes: Vec<_> = chosen_modes
                .iter()
                .map(|mode| (mode + 1).to_string())
                .collect();
            format!(
                "chosen mode {}: {}",
                modes.join(", "),
                effects_description_in(triggering, &rule.program.selected(chosen_modes))
            )
        }
        _ => trigger_program_description_in(triggering, rule.program),
    };
    match (event, intervening) {
        (Some(event), Some(if_text)) => format!("{name} — {event}, if {if_text}: {program}"),
        (Some(event), None) => format!("{name} — {event}: {program}"),
        (None, Some(if_text)) => format!("{name} — if {if_text}: {program}"),
        (None, None) => format!("{name} — {program}"),
    }
}

pub(super) fn trigger_body_description(body: &TriggerRuleBody) -> String {
    let triggering = TriggerText::symbolic("permanent");
    let program = trigger_program_description_in(triggering, &body.program);
    match &body.intervening_if {
        Some(condition) => format!("If {}, {program}", condition_text_in(triggering, condition)),
        None => program,
    }
}

pub(crate) fn program_description(program: &Program) -> String {
    trigger_program_description_in(TriggerText::symbolic("permanent"), program)
}
fn trigger_program_description_in(triggering: TriggerText, program: &Program) -> String {
    match program {
        Program::Effects(effects) => effects_description_in(triggering, effects),
        Program::Modes(modes) => modes_description(triggering, modes, None),
    }
}

pub(crate) fn conditional_spell_modes(
    face: &PrintedCharacteristics,
    cost: &AdditionalCost,
) -> Option<String> {
    let rule = face.spell_modes()?;
    rule.when_kicked.as_ref()?;
    let triggering = TriggerText::symbolic("spell");
    let condition = match cost {
        AdditionalCost::Gift(_) => condition_text_in(
            triggering,
            &Condition::AdditionalCostPaid(AdditionalCostKind::Gift),
        ),
        _ => {
            let (taken, _) = cost.kicked_words()?;
            format!("it was {taken}")
        }
    };
    Some(modes_description(triggering, rule, Some(&condition)))
}

fn modes_description(triggering: TriggerText, rule: &Modes, condition: Option<&str>) -> String {
    let Modes {
        modes,
        min,
        up_to,
        unchosen,
        unchosen_this_turn,
        allow_repeat,
        when_kicked,
        costs,
        escalate,
        pawprint_budget,
        pawprints,
    } = rule;
    let unchosen = *unchosen || *unchosen_this_turn;
    let kicked_rider = if let Some(change) = when_kicked {
        let condition = condition.unwrap_or("an optional additional cost was paid");
        match (change, modes.as_slice()) {
            (WhenKicked::Instead, [base, replacement]) => {
                return format!(
                    "{}. If {condition}, instead {}",
                    effects_description_in(triggering, base),
                    effects_description_in(triggering, replacement)
                )
            }
            (WhenKicked::Instead, _) => format!(". If {condition}, use the second instead"),
            (WhenKicked::ChooseAll, _) => format!(". If {condition}, choose all of them instead"),
            (WhenKicked::ChooseAnyNumber, _) => {
                format!(". If {condition}, choose any number of them instead")
            }
        }
    } else {
        String::new()
    };
    let repeat = if *allow_repeat {
        ". You may choose the same mode more than once."
    } else {
        ""
    };
    let escalate = escalate.as_deref().map_or_else(String::new, |cost| {
        format!("Escalate — {}. ", printed_cost_description(cost))
    });
    format!(
        "{escalate}Choose {}{repeat} — {}{kicked_rider}",
        match (min, up_to, &unchosen, pawprint_budget) {
            (_, _, _, Some(budget)) => format!("up to {budget} {{P}} worth of modes"),
            (min, Some(EffectValue::Fixed(max)), _, _) if *min > 0 && *min == *max as usize => {
                format!("{min}")
            }
            (min, Some(value), _, _) if *min > 0 =>
                format!("{min} to {}", value_description(triggering, value)),
            (_, Some(value), _, _) => format!("up to {}", value_description(triggering, value)),
            (_, None, true, _) if *unchosen_this_turn =>
                "one that hasn't been chosen this turn".into(),
            (_, None, true, _) => "one that hasn't been chosen".into(),
            (_, None, false, _) => "one".into(),
        },
        modes
            .iter()
            .enumerate()
            .map(|(index, mode)| {
                let effect = effects_description_in(triggering, mode);
                match (pawprints.get(index), costs.get(index)) {
                    (Some(&weight), _) => {
                        format!("{} — {effect}", "{P}".repeat(usize::from(weight)))
                    }
                    (_, Some(cost)) => format!("{} — {effect}", cost_description(cost)),
                    _ => effect,
                }
            })
            .collect::<Vec<_>>()
            .join("; or ")
    )
}

/// What a trigger's event calls its triggering object: a cast's spell, a
/// graveyard arrival's card, otherwise a permanent.
fn triggering_noun(condition: &TriggerCondition) -> &'static str {
    match condition.leaf() {
        TriggerCondition::Casts { .. }
        | TriggerCondition::YouCastThis
        | TriggerCondition::SpellTargetsOnlyThis { .. } => "spell",
        TriggerCondition::PutIntoGraveyard { .. } => "card",
        TriggerCondition::AnyOf(_) => "object",
        TriggerCondition::BecomesTargeted { spell: Some(_), .. } => "spell",
        TriggerCondition::BecomesTargeted {
            abilities_only: true,
            ..
        } => "ability",
        TriggerCondition::BecomesTargeted { .. } => "spell or ability",
        _ => "permanent",
    }
}

/// An entering permanent reads its spell's X (CR 107.3m).
fn bound_x(condition: &TriggerCondition) -> Option<&'static str> {
    match condition.leaf() {
        TriggerCondition::EntersTheBattlefield {
            subject: TriggerSubject::This,
            ..
        } => Some("X"),
        _ => None,
    }
}

/// `attached` names the object an attached source watches ("enchanted
/// creature" for an Aura, "equipped creature" for Equipment).
fn event_player_condition_text(condition: Option<&Condition>) -> String {
    condition.map_or_else(String::new, |condition| {
        format!(
            " (if the acting player meets “{}”)",
            condition_text("card", condition)
        )
    })
}

fn delayed_event_description(
    event: DelayedEventRef<'_>,
    triggering: TriggerText,
    remember: Option<&ObjectSelector>,
) -> String {
    match event {
        DelayedEventRef::Dies | DelayedEventRef::DiesUnderControl(_) => {
            let subject = remember.map_or_else(
                || "that creature".into(),
                |what| {
                    let name = selector_description(triggering, what);
                    if plural_objects(triggering, what) {
                        format!("one of {name}")
                    } else {
                        name
                    }
                },
            );
            let control = match event {
                DelayedEventRef::DiesUnderControl(Actor::You) => " under your control",
                DelayedEventRef::DiesUnderControl(Actor::Opponent) => {
                    " under an opponent's control"
                }
                _ => "",
            };
            format!("When {subject} dies{control}")
        }
        DelayedEventRef::Whenever(condition) => condition_description(condition, ""),
        DelayedEventRef::OnNextTurn(condition) => {
            format!("{} on the next turn", condition_description(condition, ""))
        }
        DelayedEventRef::OnYourNextTurn(condition) => {
            format!("{} on your next turn", condition_description(condition, ""))
        }
    }
}

/// The "that targets ..." clause a trigger's target filter adds (CR 115.1).
fn spell_targets_suffix(targets: &SpellTargetFilter) -> String {
    match targets {
        SpellTargetFilter::Any => String::new(),
        SpellTargetFilter::Single => " with a single target".to_owned(),
        SpellTargetFilter::Matches {
            quantifier,
            player,
            permanent,
        } => {
            let only = match quantifier {
                SpellTargetQuantifier::Any => "",
                SpellTargetQuantifier::Only => " only",
            };
            let player = player.map(|who| actor_noun(who).to_owned());
            let permanent = permanent
                .as_ref()
                .map(|subject| subject_description(subject, "the attached permanent"));
            let subjects = player.into_iter().chain(permanent).collect::<Vec<_>>();
            format!(" that targets{only} {}", subjects.join(" or "))
        }
    }
}

pub(super) fn condition_description(condition: &TriggerCondition, attached: &str) -> String {
    match condition {
        TriggerCondition::AnyOf(alternatives) => alternatives
            .iter()
            .map(|alternative| condition_description(alternative, attached))
            .collect::<Vec<_>>()
            .join(" or "),
        TriggerCondition::WasCast { condition } => {
            format!("{} (if this was cast)", condition_description(condition, attached))
        }
        TriggerCondition::WasCreated { condition } => {
            format!("{} (if it was created)", condition_description(condition, attached))
        }
        TriggerCondition::OnceEachTurn { condition, max } => {
            let times = match max {
                1 => "once".to_string(),
                2 => "twice".to_string(),
                n => format!("{n} times"),
            };
            format!("{} ({times} each turn)", condition_description(condition, attached))
        }
        TriggerCondition::Once { condition } => {
            format!("{} (only once)", condition_description(condition, attached))
        }
        TriggerCondition::While { holds, condition } => format!(
            "{} (while {})",
            condition_description(condition, attached),
            condition_text(triggering_noun(condition), holds)
        ),
        TriggerCondition::Sacrificed {
            subject,
            per: Per::Object,
        } => format!("Whenever {} is sacrificed", subject_description(subject, attached)),
        TriggerCondition::Sacrificed {
            subject,
            per: Per::Batch,
        } => format!(
            "Whenever {} sacrificed",
            one_or_more(subject, "permanents", attached)
        ),
        TriggerCondition::Trains { subject } => {
            format!("Whenever {} trains", subject_description(subject, attached))
        }
        TriggerCondition::Exploits { subject, sacrificed } => format!(
            "Whenever {} exploits a {}",
            subject_description(subject, attached),
            predicate_description(sacrificed, "creature")
        ),
        TriggerCondition::Championed { subject, exiled } => format!(
            "When {} is championed with {}",
            predicate_description(exiled, "permanent"),
            subject_description(subject, attached)
        ),
        TriggerCondition::Expend(amount) => format!("Whenever you expend {amount}"),
        TriggerCondition::YouCastThis => "When you cast this spell".into(),
        TriggerCondition::YouCycleThis => "When you cycle this card".into(),
        TriggerCondition::BecomesPlotted => "When this card becomes plotted".into(),
        TriggerCondition::ChosenPlayerLoses => "When the chosen player loses the game".into(),
        TriggerCondition::State(condition) => {
            format!("When {}", condition_text("this", condition))
        }
        TriggerCondition::SpellTargetsOnlyThis { predicate } => format!(
            "Whenever a player casts a {} that targets only this",
            predicate_description(predicate, "spell")
        ),
        TriggerCondition::EntersTheBattlefield { subject, per } => match per {
            Per::Object => format!(
                "When {} enters the battlefield",
                subject_description(subject, attached)
            ),
            Per::Batch => format!(
                "Whenever {} enter the battlefield",
                one_or_more(subject, "permanents", attached)
            ),
        },
        TriggerCondition::BecomesAttached {
            subject,
            host_whose,
            host,
            host_mana_value_at_most_attachment,
        } => {
            let mut text = format!(
                "Whenever {} becomes attached to a {}{}",
                subject_description(subject, attached),
                predicate_description(host, "permanent"),
                whose_description(*host_whose, false)
            );
            if *host_mana_value_at_most_attachment {
                text.push_str(" with mana value at most its mana value");
            }
            text
        }
        TriggerCondition::TurnedFaceUp { subject, by } => {
            let when = if matches!(subject, TriggerSubject::This) {
                "When"
            } else {
                "Whenever"
            };
            let subject = subject_description(subject, attached);
            match by {
                Actor::You => format!("{when} you turn {subject} face up"),
                Actor::Opponent => format!("{when} an opponent turns {subject} face up"),
                Actor::AnyPlayer => format!("{when} {subject} is turned face up"),
            }
        }
        TriggerCondition::UnlocksDoor { .. } => "When you unlock this door".to_string(),
        TriggerCondition::FullyUnlocksRoom { who } => {
            format!("Whenever {} a Room", actor_does(*who, "fully unlock", "fully unlocks"))
        }
        TriggerCondition::Transforms { subject, into, or_enters } => {
            let who = subject_description(subject, attached);
            let enters = if *or_enters { "enters or " } else { "" };
            let into = into.as_ref().map_or_else(String::new, |predicate| {
                if let Some(name) = &predicate.fast().named {
                    let named = CardPredicate::default().with(|fields| fields.named = Some(*name));
                    if *predicate == named {
                        return format!(" into {name}");
                    }
                }
                let face = predicate_description(predicate, "permanent");
                format!(" into {}", with_indefinite_article(&face))
            });
            format!("Whenever {who} {enters}transforms{into}")
        }
        TriggerCondition::Dies {
            subject,
            per: Per::Object,
        } => format!("When {} dies", subject_description(subject, attached)),
        TriggerCondition::Dies {
            subject,
            per: Per::Batch,
        } => format!("Whenever {} die", one_or_more(subject, "permanents", attached)),
        TriggerCondition::ControlChanged { subject, from, to } => {
            let subject = subject_description(subject, attached);
            let side = |actor: &Actor| match actor {
                Actor::You => "you",
                Actor::Opponent => "an opponent",
                Actor::AnyPlayer => "a player",
            };
            format!(
                "Whenever {} loses control of {subject} to {}",
                side(from),
                side(to)
            )
        }
        TriggerCondition::CrewsOrSaddles {
            subject,
            crew,
            saddle,
        } => {
            let subject = subject_description(subject, attached);
            match (crew, saddle) {
                (true, true) => format!("Whenever {subject} saddles a Mount or crews a Vehicle"),
                (false, true) => format!("Whenever {subject} saddles a Mount"),
                _ => format!("Whenever {subject} crews a Vehicle"),
            }
        }
        TriggerCondition::Blocks { subject, attacker } => {
            let subject = subject_description(subject, attached);
            match attacker {
                Some(predicate) => format!(
                    "Whenever {subject} blocks {}",
                    with_indefinite_article(&predicate_description(predicate, "creature"))
                ),
                None => format!("Whenever {subject} blocks"),
            }
        }
        TriggerCondition::BecomesBlocked { subject, by } => {
            let subject = subject_description(subject, attached);
            match by {
                Some(predicate) => format!(
                    "Whenever {subject} becomes blocked by {}",
                    with_indefinite_article(&predicate_description(predicate, "creature"))
                ),
                None => format!("Whenever {subject} becomes blocked"),
            }
        }
        TriggerCondition::AttacksUnblocked { subject, per, attacked, attacked_kind } => {
            let (attack, verb) = match per {
                Per::Object => (format!("{} attacks", subject_description(subject, attached)), "isn't"),
                Per::Batch => (format!("{} attack", one_or_more(subject, "creatures", attached)), "aren't"),
            };
            let attack = attack_with_defender(attack, *attacked, *attacked_kind);
            format!("Whenever {attack} and {verb} blocked")
        }
        TriggerCondition::Attacks {
            subject,
            per,
            attackers, nth, attacked, attacked_kind,
        } => {
            let attack = match per {
                Per::Object => format!("{} attacks", subject_description(subject, attached)),
                Per::Batch => format!("{} attack", one_or_more(subject, "permanents", attached)),
            };
            let attack = attack_with_defender(attack, *attacked, *attacked_kind);
            let prefix = nth.map_or_else(|| "Whenever".to_string(), |n| format!("On attack {n} this turn, when"));
            match attackers {
                AttackSize::Any => format!("{prefix} {attack}"),
                AttackSize::Alone => format!("{prefix} {attack} alone"),
                AttackSize::AloneAtDefender => format!("{prefix} {attack} as that defender’s only attacker"),
                AttackSize::AtLeastAtDefender(n) => {
                    format!("{prefix} {attack} with at least {n} attackers at that defender")
                }
                AttackSize::AtLeastAtPlayerAndPlaneswalkers(n) => {
                    format!("{prefix} {attack} with at least {n} attackers at that player and their planeswalkers")
                }
                AttackSize::AtLeast(n) => {
                    format!("{prefix} {attack} with at least {n} attackers")
                }
                AttackSize::MatchingAtLeast(n) => {
                    format!("{prefix} {attack} with at least {n} matching attackers")
                }
                AttackSize::WithGreaterPower => {
                    format!("{prefix} {attack} with another creature with greater power")
                }
                AttackSize::Exact(n) => {
                    format!("{prefix} {attack} with exactly {n} attackers")
                }
                AttackSize::TotalPowerAtLeast(n) => {
                    let first = if nth.is_some() { " for the first time this turn" } else { "" };
                    format!("Whenever {attack} with total power {n} or greater{first}")
                }
            }
        }
        TriggerCondition::FromZone {
            zone,
            owner,
            condition,
        } => format!(
            "{} (from {}{})",
            condition_description(condition, attached),
            match owner {
                Actor::You => "your ",
                Actor::Opponent => "an opponent's ",
                Actor::AnyPlayer => "",
            },
            zone_word(*zone)
        ),
        TriggerCondition::EnteredOrCastFrom { zone, condition } => format!(
            "{} (entered or cast from {})",
            condition_description(condition, attached),
            zone_word(*zone)
        ),
        TriggerCondition::Prepared { condition } => {
            format!("{} (a prepared spell)", condition_description(condition, attached))
        }
        TriggerCondition::BecomesTapped { subject, toward, per, first_this_turn, by } => {
            let paying = match toward {
                None => String::new(),
                Some(Toward::Teamwork) => " to pay a teamwork cost".into(),
                Some(other) => format!(" to pay a {} cost", toward_words(*other)),
            };
            let paying = if *first_this_turn {
                format!("{paying} for the first time each turn")
            } else {
                paying
            };
            let tapper = match by {
                Actor::You => Some(("you", "tap")),
                Actor::Opponent => Some(("an opponent", "taps")),
                Actor::AnyPlayer => None,
            };
            match (per, tapper) {
                (Per::Object, Some((who, verb))) => format!(
                    "When {who} {verb} {}{paying}",
                    subject_description(subject, attached)
                ),
                (Per::Object, None) => format!(
                    "When {} becomes tapped{paying}",
                    subject_description(subject, attached)
                ),
                (Per::Batch, Some((who, verb))) => format!(
                    "Whenever {who} {verb} {}{paying}",
                    one_or_more(subject, "permanents", attached)
                ),
                (Per::Batch, None) => format!(
                    "Whenever {} become tapped{paying}",
                    one_or_more(subject, "permanents", attached)
                ),
            }
        }
        TriggerCondition::BecomesUntapped { subject, per } => match per {
            Per::Object => {
                format!("When {} becomes untapped", subject_description(subject, attached))
            }
            Per::Batch => format!(
                "Whenever {} become untapped",
                one_or_more(subject, "permanents", attached)
            ),
        },
        TriggerCondition::TappedForMana { subject } => {
            format!("When {} is tapped for mana", subject_description(subject, attached))
        }
        TriggerCondition::BecomesTargeted { subject, by, spell, players, abilities_only, spells, first_this_turn } => {
            let targeting = spell.as_ref().map_or_else(
                || if *abilities_only { "ability" } else { "spell or ability" }.to_string(),
                |predicate| predicate_description(predicate, "spell"),
            );
            let controlled = match by {
                Actor::You => " you control",
                Actor::Opponent => " an opponent controls",
                Actor::AnyPlayer => "",
            };
            let subject = if let Some(who) = players {
                let player = match who {
                    Actor::You => "you",
                    Actor::Opponent => "an opponent",
                    Actor::AnyPlayer => "a player",
                };
                format!("{player} or {}", subject_description(subject, attached))
            } else if *spells {
                format!(
                    "{} or a spell like it",
                    subject_description(subject, attached)
                )
            } else {
                subject_description(subject, attached)
            };
            let first = if *first_this_turn { " for the first time each turn" } else { "" };
            format!(
                "When {} becomes the target of {}{controlled}{first}",
                subject,
                with_indefinite_article(&targeting)
            )
        }
        TriggerCondition::YourAttackingCreatureTriggers => "Whenever a creature you control attacking causes a triggered ability of that creature to trigger".into(),
        TriggerCondition::BecomesMonstrous { subject } => {
            format!("When {} becomes monstrous", subject_description(subject, attached))
        }
        TriggerCondition::ScryToBottom { who } => format!(
            "Whenever {} {} and put one or more cards on the bottom",
            actor_noun(*who),
            keyword_action_text(*who, KeywordAction::Scry)
        ),
        TriggerCondition::Explores { subject, revealed } => {
            let subject = subject_description(subject, attached);
            match revealed {
                None => format!("Whenever {subject} explores"),
                Some(predicate) => format!(
                    "Whenever {subject} explores and reveals {}",
                    with_indefinite_article(&predicate_description(predicate, "card"))
                ),
            }
        }
        TriggerCondition::BecomesSaddled { subject } => {
            format!("Whenever {} becomes saddled", subject_description(subject, attached))
        }
        TriggerCondition::Enlists { subject } => {
            format!("Whenever {} enlists a creature", subject_description(subject, attached))
        }
        TriggerCondition::BecomesClassLevel(level) => format!("When this Class becomes level {level}"),
        TriggerCondition::LastCounterRemoved { subject, kind } => format!(
            "When the last {} counter is removed from {}",
            kind.name(),
            subject_description(subject, attached)
        ),
        TriggerCondition::NthCounter { kind, nth } => format!("When the number of {} counters on this reaches {}", kind.name(), nth),
        TriggerCondition::Chapter { chapter } => format!("Chapter {}", roman(*chapter)),
        TriggerCondition::LeavesTheBattlefield { subject, to, except_to, per, while_activating_craft } => {
            let mut suffix = to.map_or_else(String::new, |zone| format!(" and is put into {}", zone_phrase(zone)));
            if except_to == &Some(ZoneType::Graveyard) {
                suffix.push_str(" without dying");
            } else if let Some(zone) = except_to {
                suffix.push_str(&format!(" without being put into {}", zone_phrase(*zone)));
            }
            if *while_activating_craft {
                suffix.push_str(" while you're activating a craft ability");
            }
            match per {
                Per::Object => format!(
                    "When {} leaves the battlefield{}",
                    subject_description(subject, attached),
                    suffix
                ),
                Per::Batch => format!(
                    "Whenever {} leave the battlefield{}",
                    one_or_more(subject, "permanents", attached),
                    suffix
                ),
            }
        }
        TriggerCondition::PutsCountersOn { who, kind, subject, first_this_turn, .. } => format!(
            "Whenever {} one or more {}counters on {}{}",
            actor_does(*who, "put", "puts"),
            kind.map_or_else(String::new, |kind| format!("{} ", counter_description(kind))),
            subject_description(subject, attached),
            if *first_this_turn { " for the first time this turn" } else { "" }
        ),
        TriggerCondition::ActivatesAbility {
            who,
            source,
            exhaust_only,
            nonmana_only,
            targets,
            any_zone,
        } => format!(
            "Whenever {} {}{}{}",
            actor_does(*who, "activate", "activates"),
            match (*exhaust_only, *nonmana_only) {
                (true, true) => "an exhaust ability that isn't a mana ability",
                (true, false) => "an exhaust ability",
                (false, true) => "an ability that isn't a mana ability",
                (false, false) => "an ability",
            },
            if *any_zone && source.is_default() {
                String::new()
            } else {
                format!(
                    " of {}",
                    with_indefinite_article(&predicate_description(
                        source,
                        if *any_zone { "source" } else { "permanent" }
                    ))
                )
            },
            spell_targets_suffix(targets)
        ),
        TriggerCondition::CopiesSpell { who, predicate } => format!(
            "Whenever {} {}",
            match who {
                Actor::You => "you copy",
                Actor::Opponent => "an opponent copies",
                Actor::AnyPlayer => "a player copies",
            },
            with_indefinite_article(&predicate_description(predicate, "spell"))
        ),
        TriggerCondition::Casts {
            owner,
            who,
            predicate,
            nth,
            min_nth,
            targets,
            cast_from,
            cast_outside_hand,
            card_only,
            not_owned_by_caster,
            modal,
        } => {
            let noun = if *card_only { "card" } else { "spell" };
            let mut spell = predicate_description(predicate, noun);
            if *modal {
                spell.insert_str(0, "modal ");
            }
            let spell = describe_play_origin(spell, *who, *cast_from, *cast_outside_hand);
            let spell = match owner {
                Actor::AnyPlayer => spell,
                Actor::You => format!("{spell} you own"),
                Actor::Opponent => format!("{spell} you don't own"),
            };
            let spell = if *not_owned_by_caster {
                format!("{spell} that player doesn't own")
            } else {
                spell
            };
            let spell = format!("{spell}{}", spell_targets_suffix(targets));
            let casts = actor_does(*who, "cast", "casts");
            match nth.or(*min_nth) {
                None => format!("Whenever {casts} a {spell}"),
                Some(n) => format!(
                    "Whenever {casts} {} {}{} {spell} each turn",
                    actor_possessive(*who),
                    ordinal(n),
                    if nth.is_none() { " or later" } else { "" },
                ),
            }
        }
        TriggerCondition::LosesLife { who } => format!("Whenever {} life", actor_does(*who, "lose", "loses")),
        TriggerCondition::GainsLife { who, nth, player_condition } => {
            let ordinal = nth.map_or_else(String::new, |n| format!(" for the {} time each turn", ordinal(n)));
            let restriction = event_player_condition_text(player_condition.as_deref());
            format!("Whenever {} life{ordinal}{restriction}", actor_does(*who, "gain", "gains"))
        }
        TriggerCondition::CommitsCrime { who } => {
            format!("Whenever {} a crime", actor_does(*who, "commit", "commits"))
        }
        TriggerCondition::ActivatesLoyaltyAbility {
            who,
            min_counters_removed,
        } => {
            let activates = format!(
                "Whenever {} a loyalty ability",
                actor_does(*who, "activate", "activates")
            );
            match min_counters_removed {
                0 => activates,
                n => format!(
                    "{activates}, if {} removed {} or more loyalty counters to activate it",
                    match who {
                        Actor::You => "you",
                        Actor::Opponent | Actor::AnyPlayer => "that player",
                    },
                    n
                ),
            }
        }
        TriggerCondition::Draws { who, nth, player_condition, except_first_in_draw_step } => {
            let exception = match (*except_first_in_draw_step, who) {
                (false, _) => "",
                (true, Actor::You) => " except the first one you draw in each of your draw steps",
                (true, _) => " except the first one they draw in each of their draw steps",
            };
            let draws = actor_does(*who, "draw", "draws");
            let restriction = event_player_condition_text(player_condition.as_deref());
            match nth {
                None => format!("Whenever {draws} a card{exception}{restriction}"),
                Some(n) => format!(
                    "Whenever {draws} {} {} card each turn{exception}{restriction}",
                    actor_possessive(*who),
                    ordinal(*n)
                ),
            }
        }
        TriggerCondition::BeginningOf {
            step,
            whose,
            attached_controller,
            chosen_player,
        } => {
            let whose = match whose {
                _ if *chosen_player => "the chosen player's".into(),
                // A player Aura's host already names the player.
                _ if *attached_controller && attached.contains("player") => format!("{attached}'s"),
                _ if *attached_controller => format!("{attached}'s controller's"),
                Actor::You => "your".into(),
                Actor::Opponent => "each opponent's".into(),
                Actor::AnyPlayer => "each player's".into(),
            };
            let step = match step {
                TurnStep::Upkeep => "upkeep",
                TurnStep::Draw => "draw step",
                TurnStep::FirstMain => "first main phase",
                TurnStep::Combat => "combat",
                TurnStep::End => "end step",
                TurnStep::EndOfCombat => "end of combat step",
                TurnStep::SecondMain => "second main phase",
                TurnStep::Cleanup => "cleanup step",
                TurnStep::PostcombatMain => "postcombat main phase",
            };
            format!("At the beginning of {whose} {step}")
        }
        TriggerCondition::Performs { who, any_of } => {
            let actions: Vec<String> = any_of
                .iter()
                .map(|action| keyword_action_text(*who, *action))
                .collect();
            format!(
                "Whenever {} {}",
                actor_noun(*who),
                alternatives(&actions)
            )
        }
        TriggerCondition::Discards { who, per, card } => {
            let verb = if *who == Actor::You { "discard" } else { "discards" };
            match card {
                TriggerSubject::This => format!("When {} {verb} this card", actor_noun(*who)),
                _ => {
                    let (quantity, cards) = match per {
                        Per::Batch => (["one or more", "one or more other"], "cards"),
                        Per::Object => (["a", "another"], "card"),
                    };
                    format!(
                        "Whenever {} {verb} {}",
                        actor_noun(*who),
                        subject_phrase(card, quantity, cards, attached)
                    )
                }
            }
        }
        TriggerCondition::PutIntoGraveyard {
            whose,
            predicate,
            except_from,
            per } => format!(
            "Whenever {} {} into {} from anywhere{}",
            match per {
                Per::Object => format!("a {}", predicate_description(predicate, "card")),
                Per::Batch => format!("one or more {}", predicate_description(predicate, "cards")),
            },
            match per {
                Per::Object => "is put",
                Per::Batch => "are put",
            },
            match whose {
                Actor::You => "your graveyard",
                Actor::Opponent => "an opponent's graveyard",
                Actor::AnyPlayer => "a graveyard",
            },
            except_from.map_or(String::new(), |zone| format!(" other than {}", zone_phrase(zone)))
        ),
        TriggerCondition::LeavesGraveyard { whose, predicate, per } => {
            let graveyard = match whose {
                Actor::You => "your graveyard",
                Actor::Opponent => "an opponent's graveyard",
                Actor::AnyPlayer => "a graveyard",
            };
            match per {
                Per::Object => format!(
                    "Whenever a {} leaves {graveyard}",
                    predicate_description(predicate, "card")
                ),
                Per::Batch => format!(
                    "Whenever one or more {} leave {graveyard}",
                    predicate_description(predicate, "cards")
                ),
            }
        }
        TriggerCondition::PutIntoLibrary => {
            "Whenever one or more cards are put into a library from anywhere other than a library"
                .to_string()
        }
        TriggerCondition::PutIntoExile {
            from,
            whose,
            predicate,
            include_tokens,
            controlled_on_battlefield,
        } => {
            let zones: Vec<_> = from.iter().map(|zone| match zone {
                ZoneType::Graveyard => "graveyards".to_string(),
                ZoneType::Battlefield => "the battlefield".to_string(),
                zone => zone_phrase(zone).to_string(),
            }).collect();
            let owned = match whose {
                Actor::AnyPlayer => "",
                Actor::You if *controlled_on_battlefield => " you control or own",
                Actor::You => " you own",
                Actor::Opponent if *controlled_on_battlefield => " an opponent controls or owns",
                Actor::Opponent => " an opponent owns",
            };
            let noun = match (*include_tokens, predicate.is_default()) {
                (true, true) => "cards and tokens".to_string(),
                (false, true) => "cards".to_string(),
                (_, false) => predicate_description(predicate, "objects"),
            };
            format!(
                "Whenever one or more {noun}{owned} are put into exile from {}",
                zones.join(" and/or ")
            )
        }
        TriggerCondition::DealsCombatDamage { subject, to, per } => {
            let to = to
                .map(|to| format!(" to {}", actor_noun(to)))
                .unwrap_or_default();
            match per {
                Per::Object => format!(
                    "Whenever {} deals combat damage{to}",
                    subject_description(subject, attached)
                ),
                Per::Batch => format!(
                    "Whenever {} deal combat damage{to}",
                    one_or_more(subject, "creatures", attached)
                ),
            }
        }
        TriggerCondition::DealsDamage { kind, source, to, per, min_amount, max_amount, equal_to_recipient_toughness } => {
            let kind = match kind {
                DamageKind::Any => "",
                DamageKind::Combat => "combat ",
                DamageKind::Noncombat => "noncombat ",
            };
            let to = match to {
                DamageRecipientFilter::Player(who) => actor_noun(*who).to_string(),
                DamageRecipientFilter::PlayerOrPlaneswalker(who) => match who {
                    Actor::You => "you or a planeswalker you control".to_string(),
                    Actor::Opponent => "an opponent or a planeswalker an opponent controls".to_string(),
                    Actor::AnyPlayer => "a player or planeswalker".to_string(),
                },
                DamageRecipientFilter::This => "this permanent".to_string(),
                DamageRecipientFilter::Any => "a player or permanent".to_string(),
                DamageRecipientFilter::EnchantedPlayer => "enchanted player".to_string(),
                DamageRecipientFilter::Permanent(recipient) => {
                    subject_description(recipient, attached)
                }
                DamageRecipientFilter::OnlyTargetPermanent(recipient) => format!(
                    "{} (the only target of the spell)",
                    subject_description(recipient, attached)
                ),
            };
            let equal = if *equal_to_recipient_toughness {
                " equal to that creature's toughness"
            } else {
                ""
            };
            let kind = match (min_amount, max_amount) {
                (Some(n), Some(m)) if n == m => format!("exactly {n} {kind}"),
                (Some(n), _) => format!("{n} or more {kind}"),
                _ => kind.to_string(),
            };
            match per {
                Per::Batch if matches!(source, TriggerSubject::This) => format!(
                    "Whenever {} deals {kind}damage",
                    subject_phrase(source, ["a", "another"], "source", attached)
                ),
                Per::Object => format!(
                    "Whenever {} deals {kind}damage to {to}{equal}",
                    subject_phrase(source, ["a", "another"], "source", attached)
                ),
                Per::Batch => format!(
                    "Whenever {} deal {kind}damage to {to}",
                    one_or_more(source, "sources", attached)
                ),
            }
        }
        TriggerCondition::IsDealtDamage { subject, kind, min_amount, excess_only, per } => {
            let kind = match kind {
                DamageKind::Any => "",
                DamageKind::Combat => "combat ",
                DamageKind::Noncombat => "noncombat ",
            };
            let threshold = min_amount
                .map(|min| format!("{min} or more "))
                .unwrap_or_default();
            let excess = if *excess_only { "excess " } else { "" };
            if *per == Per::Batch {
                format!(
                    "Whenever {} are dealt {threshold}{excess}{kind}damage",
                    one_or_more(subject, "permanents", attached)
                )
            } else {
                format!(
                    "Whenever {} is dealt {threshold}{excess}{kind}damage",
                    subject_phrase(subject, ["a", "another"], "permanent", attached)
                )
            }
        }
        TriggerCondition::PlaysExiledWithThis { who } => format!(
            "Whenever {} a card exiled with this",
            actor_does(*who, "play", "plays")
        ),
        TriggerCondition::PlaysLand {
            who,
            min_nth,
            predicate,
            played_from,
            outside_hand,
            another,
        } => {
            let land = describe_play_origin(
                predicate_description(predicate, "land"),
                *who,
                *played_from,
                *outside_hand,
            );
            let player = if *who == Actor::You { "you" } else { "they" };
            let clause = match min_nth {
                None => String::new(),
                Some(2) => format!(", if it wasn't the first land {player} played this turn"),
                Some(n) => format!(", if it was at least the {} land {player} played this turn", ordinal(*n)),
            };
            format!(
                "Whenever {} {} {land}{clause}",
                actor_does(*who, "play", "plays"),
                if *another { "another" } else { "a" }
            )
        }
        TriggerCondition::InGraveyard { condition } => {
            format!(
                "{} (while this is in your graveyard)",
                condition_description(condition, attached)
            )
        }
    }
}

fn subject_description(subject: &TriggerSubject, attached: &str) -> String {
    subject_phrase(subject, ["a", "another"], "permanent", attached)
}

/// A subject read as a batch ("one or more other Allies you control"); a
/// single object reads as itself.
fn one_or_more(subject: &TriggerSubject, plural: &str, attached: &str) -> String {
    subject_phrase(
        subject,
        ["one or more", "one or more other"],
        plural,
        attached,
    )
}

/// "[quantity] [objects] [controller controls]", where `quantity` is the
/// words for any object and for another one; any player's objects name no
/// controller.
fn subject_phrase(
    subject: &TriggerSubject,
    quantity: [&str; 2],
    objects: &str,
    attached: &str,
) -> String {
    match subject {
        TriggerSubject::ThisOr(other) => {
            format!(
                "this or {}",
                subject_phrase(other, quantity, objects, attached)
            )
        }
        TriggerSubject::This => "this".into(),
        TriggerSubject::CreatureDamagedByThis => {
            "a creature dealt damage by this creature this turn".into()
        }
        TriggerSubject::CrewedByThis { predicate } => format!(
            "{} {} crewed by this this turn",
            quantity[0],
            predicate_description(predicate, objects)
        ),
        TriggerSubject::GreatestPower(inner) => format!(
            "{} with the greatest power among creatures its controller controls",
            subject_phrase(inner, quantity, objects, attached)
        ),
        TriggerSubject::Attached => attached.into(),
        TriggerSubject::Remembered => "that permanent".into(),
        TriggerSubject::ChosenBySource => "the chosen creature".into(),
        TriggerSubject::Matching {
            whose,
            predicate,
            another,
        } => format!(
            "{} {}{}",
            quantity[usize::from(*another)],
            predicate_description(predicate, objects),
            whose_description(*whose, false),
        ),
    }
}

fn whose_description(whose: Whose, collective: bool) -> String {
    let controlled = match whose.controlled_by {
        Actor::You => " you control",
        Actor::Opponent if collective => " your opponents control",
        Actor::Opponent => " an opponent controls",
        Actor::AnyPlayer => "",
    };
    let owned = match whose.owned_by {
        Actor::You => " you own",
        Actor::Opponent if collective => " your opponents own",
        Actor::Opponent => " an opponent owns",
        Actor::AnyPlayer => "",
    };
    match (whose.controlled_by, whose.owned_by) {
        (Actor::AnyPlayer, _) => owned.into(),
        (_, Actor::AnyPlayer) => controlled.into(),
        (Actor::Opponent, Actor::You) => format!("{owned} that{controlled}"),
        _ => format!("{controlled} that{owned}"),
    }
}

/// A trigger actor as the subject of a sentence.
fn actor_noun(who: Actor) -> &'static str {
    match who {
        Actor::You => "you",
        Actor::Opponent => "an opponent",
        Actor::AnyPlayer => "a player",
    }
}

fn attack_with_defender(
    attack: String,
    attacked: Actor,
    attacked_kind: crate::state::ability::AttackedKind,
) -> String {
    use crate::state::ability::AttackedKind;
    match (attacked, attacked_kind) {
        (Actor::AnyPlayer, AttackedKind::Any) => attack,
        (Actor::AnyPlayer, AttackedKind::Monarch) => format!("{attack} the monarch"),
        (_, AttackedKind::EnchantedPlayer) => format!("{attack} enchanted player"),
        (Actor::You, AttackedKind::Monarch) => format!("{attack} you while you're the monarch"),
        (Actor::Opponent, AttackedKind::Monarch) => {
            format!("{attack} an opponent who is the monarch")
        }
        (who, AttackedKind::Player) => format!("{attack} {}", actor_noun(who)),
        (Actor::You, AttackedKind::PlayerOrPlaneswalker) => {
            format!("{attack} you or a planeswalker you control")
        }
        (Actor::Opponent, AttackedKind::PlayerOrPlaneswalker) => {
            format!("{attack} an opponent or a planeswalker they control")
        }
        (Actor::AnyPlayer, AttackedKind::PlayerOrPlaneswalker) => {
            format!("{attack} a player or a planeswalker")
        }
        (Actor::You, AttackedKind::Any) => {
            format!("{attack} you or a planeswalker you control")
        }
        (Actor::Opponent, AttackedKind::Any) => {
            format!("{attack} an opponent or a planeswalker they control")
        }
    }
}

fn actor_possessive(who: Actor) -> &'static str {
    match who {
        Actor::You => "your",
        Actor::Opponent | Actor::AnyPlayer => "their",
    }
}

/// The verb form agreeing with its actor: "cast" for you, "casts" otherwise.
fn agree<'a>(who: Actor, plain: &'a str, third_person: &'a str) -> &'a str {
    if who == Actor::You {
        plain
    } else {
        third_person
    }
}

/// "you cast", "an opponent casts".
fn actor_does(who: Actor, plain: &str, third_person: &str) -> String {
    format!("{} {}", actor_noun(who), agree(who, plain, third_person))
}

/// A keyword action's verb phrase agreeing with its actor.
fn keyword_action_text(who: Actor, action: KeywordAction) -> String {
    let (plain, third_person) = match action {
        KeywordAction::Search => {
            return format!(
                "{} {} library",
                agree(who, "search", "searches"),
                actor_possessive(who)
            );
        }
        KeywordAction::Scry => ("scry", "scries"),
        KeywordAction::Proliferate => ("proliferate", "proliferates"),
        KeywordAction::Surveil => ("surveil", "surveils"),
        KeywordAction::ManifestDread => ("manifest dread", "manifests dread"),
        KeywordAction::Connive => ("connive", "connives"),
        KeywordAction::Discover => ("discover", "discovers"),
        KeywordAction::Investigate => ("investigate", "investigates"),
        KeywordAction::Forage => ("forage", "forages"),
        KeywordAction::CollectEvidence => ("collect evidence", "collects evidence"),
        KeywordAction::SolveCase => ("solve a Case", "solves a Case"),
        KeywordAction::Waterbend => ("waterbend", "waterbends"),
        KeywordAction::Earthbend => ("earthbend", "earthbends"),
        KeywordAction::Firebend => ("firebend", "firebends"),
        KeywordAction::Airbend => ("airbend", "airbends"),
        KeywordAction::Discard => ("discard a card", "discards a card"),
        KeywordAction::FaceDilemma => ("face a dilemma", "faces a dilemma"),
        KeywordAction::GiveGift => ("give a gift", "gives a gift"),
    };
    agree(who, plain, third_person).into()
}

/// "a or b"; "a, b, or c".
fn alternatives(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [first, second] => format!("{first} or {second}"),
        [rest @ .., last] => format!("{}, or {last}", rest.join(", ")),
    }
}

/// "second", as printed in "your second spell each turn".
fn ordinal(n: u32) -> String {
    match n {
        1 => "first".into(),
        2 => "second".into(),
        3 => "third".into(),
        4 => "fourth".into(),
        5 => "fifth".into(),
        n => format!("{n}th"),
    }
}

/// A this-turn count threshold in printed form ("2 or more creatures died
/// this turn"): one clause per `TurnCount`, with an integer `> k` read as
/// `>= k + 1`. Thresholds that always hold, and readers without a plain
/// subject (a chosen target), keep the general comparison.
fn turn_history_at_least_text(
    left: &EffectValue,
    op: CompareOp,
    right: &EffectValue,
) -> Option<String> {
    let (
        EffectValue::TurnHistory {
            who,
            count,
            turn,
            aggregate,
        },
        EffectValue::Fixed(k),
    ) = (left, right)
    else {
        return None;
    };
    if *turn == HistoryTurn::LastTurn && *count != TurnCount::NoncombatDamageTaken {
        return None;
    }
    let n = match op {
        CompareOp::Ge => *k,
        CompareOp::Gt => k.checked_add(1)?,
        _ => return None,
    };
    if n < 1 {
        return None;
    }
    let subject = match (who, aggregate) {
        (PlayerSelector::You, Aggregate::Sum) => "you",
        (PlayerSelector::EachOpponent, Aggregate::Sum) => "an opponent",
        (PlayerSelector::EachPlayer, Aggregate::Sum) => "players",
        (PlayerSelector::TriggeringPlayer, Aggregate::Sum) => "that player",
        // The greatest single player's count reaching it.
        (PlayerSelector::EachPlayer, Aggregate::Max)
            if matches!(count, TurnCount::CombatDamageTaken | TurnCount::LifeLost) =>
        {
            "a player"
        }
        _ => return None,
    };
    // "a creature" at one, "2 or more creatures" above.
    let amount = |one: &str, many: &str| {
        if n == 1 {
            one.to_string()
        } else {
            format!("{n} or more {many}")
        }
    };
    let possessive = match who {
        PlayerSelector::You => "your",
        PlayerSelector::EachPlayer => "a player's",
        PlayerSelector::EachOpponent => "an opponent's",
        _ => "that player's",
    };
    let clause = match count {
        TurnCount::SpellsCast | TurnCount::SpellsCastFromHand => return None,
        TurnCount::LifeGained => format!("{subject} gained {}", amount("life", "life")),
        TurnCount::LifeLost => format!("{subject} lost {}", amount("life", "life")),
        TurnCount::DamageTaken | TurnCount::CombatDamageTaken | TurnCount::NoncombatDamageTaken => {
            let were = if matches!(subject, "you" | "players") {
                "were"
            } else {
                "was"
            };
            let damage = match count {
                TurnCount::CombatDamageTaken => "combat damage",
                TurnCount::NoncombatDamageTaken => "noncombat damage",
                _ => "damage",
            };
            format!("{subject} {were} dealt {}", amount(damage, damage))
        }
        TurnCount::LoyaltyActivations => format!(
            "{subject} activated {}",
            amount("a loyalty ability", "loyalty abilities")
        ),
        TurnCount::CardsLeftGraveyard => format!(
            "{} left {} graveyard",
            amount("a card", "cards"),
            match who {
                PlayerSelector::You => "your",
                PlayerSelector::EachPlayer => "a",
                PlayerSelector::EachOpponent => "an opponent's",
                _ => "that player's",
            }
        ),
        TurnCount::CardsPutIntoExile => {
            let cards = amount("a card was", "cards were");
            match who {
                PlayerSelector::EachPlayer => format!("{cards} put into exile"),
                _ => format!("{cards} {subject} owned put into exile"),
            }
        }
        TurnCount::PlaysOutsideHand => format!(
            "{subject} played {}",
            amount(
                "a land or cast a spell from anywhere other than a hand",
                "lands or spells from anywhere other than a hand"
            )
        ),
        TurnCount::PlaysFromExile => format!(
            "{subject} played {}",
            amount(
                "a land or cast a spell from exile",
                "lands or spells from exile"
            )
        ),
        TurnCount::TokensCreated => format!("{subject} created {}", amount("a token", "tokens")),
        TurnCount::DilemmasFaced => {
            format!("{subject} faced {}", amount("a dilemma", "dilemmas"))
        }
        TurnCount::CreaturesLeft => format!(
            "{} left the battlefield under {} control",
            amount("a creature", "creatures"),
            possessive
        ),
        TurnCount::CreaturesExiled => format!(
            "{} exiled from the battlefield under {} control",
            amount("a creature was", "creatures were"),
            possessive
        ),
        TurnCount::FaceDownPermanentsEntered => format!(
            "{} entered the battlefield face down under {} control",
            amount("a permanent", "permanents"),
            possessive
        ),
        TurnCount::PermanentsTurnedFaceUp => format!(
            "{subject} turned {} face up",
            amount("a permanent", "permanents")
        ),
        TurnCount::ArtifactsDied => format!(
            "{} put into {} graveyard from the battlefield",
            amount("an artifact was", "artifacts were"),
            possessive
        ),
        TurnCount::CreatureCardsPutIntoGraveyard => format!(
            "{} put into {} graveyard from anywhere",
            amount("a creature card was", "creature cards were"),
            possessive
        ),
        TurnCount::CrimesCommitted => {
            format!("{subject} committed {}", amount("a crime", "crimes"))
        }
        TurnCount::AttackedPlayerOrPlaneswalker => {
            format!("{subject} attacked a player or planeswalker")
        }
        TurnCount::Descended => format!(
            "{} put into {} graveyard from anywhere",
            amount("a permanent card was", "permanent cards were"),
            possessive
        ),
        TurnCount::PermanentsReturnedToHand => format!(
            "{} returned to {} hand from the battlefield",
            amount("a permanent was", "permanents were"),
            possessive
        ),
        TurnCount::EquipActivations => format!(
            "{subject} activated {}",
            amount("an equip ability", "equip abilities")
        ),
        TurnCount::CardsDiscarded => {
            format!("{subject} discarded {}", amount("a card", "cards"))
        }
        TurnCount::CardsDrawn => format!("{subject} drew {}", amount("a card", "cards")),
        TurnCount::PermanentsSacrificed => format!(
            "{subject} sacrificed {}",
            amount("a permanent", "permanents")
        ),
        TurnCount::FoodsSacrificed => {
            format!("{subject} sacrificed {}", amount("a Food", "Foods"))
        }
        TurnCount::ArtifactsSacrificed => {
            format!(
                "{subject} sacrificed {}",
                amount("an artifact", "artifacts")
            )
        }
        TurnCount::CountersPutOnCreatures => format!(
            "{subject} put {}",
            amount("a counter on a creature", "counters on creatures")
        ),
        TurnCount::PlusOneCountersPutOnCreatures => format!(
            "{subject} put {}",
            amount(
                "one or more +1/+1 counters on a creature",
                "+1/+1 counters on creatures"
            )
        ),
        TurnCount::NontokenCreaturesDied => {
            let creatures = amount("a nontoken creature", "nontoken creatures");
            match who {
                PlayerSelector::EachPlayer => format!("{creatures} died"),
                _ => format!("{creatures} {subject} controlled died"),
            }
        }
        TurnCount::CreaturesDied => {
            let creatures = amount("a creature", "creatures");
            match who {
                PlayerSelector::EachPlayer => format!("{creatures} died"),
                _ => format!("{creatures} {subject} controlled died"),
            }
        }
        TurnCount::CardsFromLibraryToGraveyard => {
            let cards = amount("a card was", "cards were");
            let route = match who {
                PlayerSelector::You => "your graveyard from your library",
                PlayerSelector::EachPlayer => "graveyards from libraries",
                PlayerSelector::EachOpponent => "an opponent's graveyard from their library",
                _ => "that player's graveyard from their library",
            };
            format!("{cards} put into {route}")
        }
    };
    Some(format!("{clause} {}", history_turn_text(*turn)))
}

pub(crate) fn condition_text(noun: &'static str, condition: &Condition) -> String {
    condition_text_in(TriggerText::symbolic(noun), condition)
}

fn additional_cost_name(kind: AdditionalCostKind) -> &'static str {
    use AdditionalCostKind::*;
    match kind {
        AnyNumber => "the additional cost",
        Kicker => "its kicker cost",
        Optional => "its optional cost",
        Bargain => "its bargain cost",
        Gift => "its gift cost",
        FlashSurcharge => "its flash surcharge",
        Replicate => "its replicate cost",
        Entwine => "its entwine cost",
        Offspring => "its offspring cost",
        Buyback => "its buyback cost",
        Squad => "its squad cost",
        Casualty => "its casualty cost",
        CollectEvidence => "its collect evidence cost",
    }
}

fn solved_source(predicate: &CardPredicate) -> bool {
    *predicate
        == (CardPredicate::default()
            .with(|fields| fields.designation = Some(crate::state::permanent::Designation::Solved)))
}

fn condition_text_in(triggering: TriggerText, condition: &Condition) -> String {
    let (condition, negative) = match condition {
        Condition::Not(inner)
            if matches!(
                inner.as_ref(),
                Condition::CastFrom { .. }
                    | Condition::CastThisTurn { .. }
                    | Condition::TargetMatches { .. }
                    | Condition::AttachedTo { .. }
            ) =>
        {
            (inner.as_ref(), true)
        }
        _ => (condition, false),
    };
    let is = if negative { "isn't" } else { "is" };
    match condition {
        Condition::YourTurn => "it is your turn".into(),
        Condition::PutCounterOnSourceThisTurn { kind: None } => {
            "you put a counter on this permanent this turn".into()
        }
        Condition::PutCounterOnSourceThisTurn { kind: Some(kind) } => {
            format!(
                "you put a {} counter on this permanent this turn",
                counter_description(*kind)
            )
        }
        Condition::CompletedDungeon => "you've completed a dungeon".into(),
        Condition::HasEnduringStory => "you have an enduring story".into(),
        Condition::HasCitysBlessing => "you have the city's blessing".into(),
        Condition::Monarch {
            who: PlayerSelector::You,
        } => "you are the monarch".into(),
        Condition::Monarch {
            who: PlayerSelector::EachOpponent,
        } => "an opponent is the monarch".into(),
        Condition::Monarch {
            who: PlayerSelector::EachPlayer,
        } => "a player is the monarch".into(),
        Condition::Monarch {
            who: PlayerSelector::AttachedController,
        } => "that player is the monarch".into(),
        Condition::Monarch { .. } => "a player is the monarch".into(),
        Condition::HasMaxSpeed => "your speed is 4".into(),
        Condition::DayNight(DayNight::Day) => "it's day".into(),
        Condition::DayNight(DayNight::Night) => "it's night".into(),
        Condition::Always => "always".into(),
        Condition::DuringCombat => "during combat".into(),
        Condition::BeforeCombatDamage => "before the combat damage step".into(),
        Condition::AttackingYou(predicate) => format!(
            "{} is attacking you",
            with_indefinite_article(&predicate_description(predicate, "creature"))
        ),
        Condition::RememberedAttackersAtYou(n) => format!(
            "{n} or more of those creatures are attacking you and/or planeswalkers you control"
        ),
        Condition::DuringMainPhase => "during a main phase".into(),
        Condition::DuringEndStep => "during an end step".into(),
        Condition::DuringUntapStep => "during an untap step".into(),
        Condition::FirstOfTurn(TurnOccurrence::CombatPhase) => {
            "it's the first combat phase of the turn".into()
        }
        Condition::FirstOfTurn(TurnOccurrence::Upkeep) => {
            "it's the first upkeep of the turn".into()
        }
        Condition::FirstOfTurn(TurnOccurrence::EndStep) => {
            "it's the first end step of the turn".into()
        }
        Condition::AnyGraveyardAtLeast { count } => {
            format!("a graveyard has {count} or more cards in it")
        }
        Condition::ControlsDistinctNamesAtLeast {
            count,
            predicate,
            split_names,
        } => {
            let things = predicate_description(predicate, "permanent");
            if *split_names {
                format!("{count} or more different names among the unlocked doors of {things}s you control")
            } else {
                format!("you control {count} or more {things}s with different names")
            }
        }
        Condition::UnspentManaAtLeast { count } => {
            format!("you have {count} or more unspent mana")
        }
        Condition::CastThisTurn {
            who,
            spell,
            from_hand,
        } => {
            let subject = match (who, negative) {
                (Actor::You, false) => "you've",
                (Actor::You, true) => "you haven't",
                (Actor::Opponent, false) => "an opponent has",
                (Actor::Opponent, true) => "no opponent has",
                (Actor::AnyPlayer, false) => "a player has",
                (Actor::AnyPlayer, true) => "no player has",
            };
            let spell = with_indefinite_article(&predicate_description(spell, "spell"));
            if *from_hand {
                format!(
                    "{subject} cast {spell} from {} hand this turn",
                    actor_possessive(*who)
                )
            } else {
                format!("{subject} cast {spell} this turn")
            }
        }
        Condition::FirstSpellOfGame => "this spell is the first spell you've cast this game".into(),
        Condition::CastAnotherNamedThisGame { named: name } => {
            format!("you've cast another spell named {name} this game")
        }
        Condition::CastAnotherThisTurn(predicate) => format!(
            "you've cast another {} this turn",
            predicate_description(predicate, "spell")
        ),
        Condition::Compare { .. }
            if let Some(EffectValue::PermanentsEnteredThisTurn {
                predicate, another, ..
            }) = condition.at_least_one_value() =>
        {
            let noun = predicate_description(predicate, "permanent");
            let subject = if *another {
                format!("another {noun}")
            } else {
                with_indefinite_article(&noun)
            };
            format!("{subject} entered the battlefield under your control this turn")
        }
        Condition::Compare { .. }
            if let Some(EffectValue::AttackedThisTurn(predicate)) =
                condition.at_least_one_value() =>
        {
            if predicate.is_default() {
                "you attacked this turn".into()
            } else {
                format!(
                    "you attacked with {} this turn",
                    with_indefinite_article(&predicate_description(predicate, "creature"))
                )
            }
        }
        Condition::AttackedThisCombat {
            count: 1,
            predicate,
        } => format!(
            "{} attacked this combat",
            with_indefinite_article(&predicate_description(predicate, "creature"))
        ),
        Condition::AttackedThisCombat { count, predicate } => format!(
            "{count} or more {}s attacked this combat",
            predicate_description(predicate, "creature")
        ),
        Condition::BentAllFourThisTurn => {
            "you've waterbent, earthbent, firebent and airbent this turn".into()
        }
        Condition::PermanentLeftThisTurn { who, nonland } => format!(
            "a {}permanent{} left the battlefield this turn",
            if *nonland { "nonland " } else { "" },
            match who {
                Actor::You => " you controlled",
                Actor::Opponent => " an opponent controlled",
                Actor::AnyPlayer => "",
            }
        ),
        Condition::WarpedThisTurn { who } => {
            format!("{} cast a spell for warp this turn", actor_noun(*who))
        }
        Condition::PerformedThisTurn { who, any_of } => format!(
            "{} {} this turn",
            actor_noun(*who),
            alternatives(
                &any_of
                    .iter()
                    .map(|action| {
                        match action {
                            KeywordAction::Search => {
                                format!("searched {} library", actor_possessive(*who))
                            }
                            KeywordAction::Scry => "scried".into(),
                            KeywordAction::Surveil => "surveilled".into(),
                            KeywordAction::ManifestDread => "manifested dread".into(),
                            KeywordAction::Connive => "connived".into(),
                            KeywordAction::Discover => "discovered".into(),
                            KeywordAction::Investigate => "investigated".into(),
                            KeywordAction::Forage => "foraged".into(),
                            KeywordAction::CollectEvidence => "collected evidence".into(),
                            KeywordAction::SolveCase => "solved a Case".into(),
                            KeywordAction::GiveGift => "gave a gift".into(),
                            KeywordAction::Waterbend => "waterbent".into(),
                            KeywordAction::Earthbend => "earthbent".into(),
                            KeywordAction::Firebend => "firebent".into(),
                            KeywordAction::Airbend => "airbent".into(),
                            KeywordAction::Discard => "discarded a card".into(),
                            KeywordAction::Proliferate => "proliferated".into(),
                            KeywordAction::FaceDilemma => "faced a dilemma".into(),
                        }
                    })
                    .collect::<Vec<_>>()
            )
        ),
        Condition::Compare { .. }
            if let Some((predicate, count)) = condition.control_count_threshold()
                && count > 0 =>
        {
            if count == 1 {
                format!(
                    "you control a {}",
                    predicate_description(predicate, "permanent")
                )
            } else {
                format!(
                    "you control {count} or more {}",
                    predicate_description(predicate, "permanents")
                )
            }
        }
        Condition::Compare {
            left,
            op: CompareOp::Ge,
            right,
        } if let (
            EffectValue::Property {
                of,
                property: ObjectProperty::Counters(kind),
                aggregate: Aggregate::Sum,
            },
            EffectValue::Fixed(count),
        ) = (left.as_ref(), right.as_ref())
            && matches!(of.as_ref(), ObjectSelector::This | ObjectSelector::Attached) =>
        {
            format!(
                "{} has {count} or more {} counters",
                selector_description(triggering, of),
                counter_description(*kind)
            )
        }
        Condition::Compare {
            left,
            op: CompareOp::Eq,
            right,
        } if let (
            EffectValue::Property {
                of,
                property: ObjectProperty::Counters(kind),
                aggregate: Aggregate::Sum,
            },
            EffectValue::Fixed(0),
        ) = (left.as_ref(), right.as_ref())
            && matches!(of.as_ref(), ObjectSelector::This | ObjectSelector::Attached) =>
        {
            format!(
                "{} has no {} counters on it",
                selector_description(triggering, of),
                counter_description(*kind)
            )
        }
        Condition::Compare { left, op, right }
            if let Some(text) = turn_history_at_least_text(left, *op, right) =>
        {
            text
        }
        Condition::IsPrime(value) => {
            format!("{} is a prime number", value_description(triggering, value))
        }
        Condition::Compare { left, op, right } => format!(
            "{} {} {}",
            value_description(triggering, left),
            match op {
                CompareOp::Eq => "is",
                CompareOp::Ge => "is at least",
                CompareOp::Le => "is at most",
                CompareOp::Gt => "is greater than",
                CompareOp::Lt => "is less than",
            },
            value_description(triggering, right)
        ),
        Condition::DealtCombatDamageBy { who, source } => format!(
            "{} {} dealt combat damage by {} this turn",
            actor_noun(*who),
            agree(*who, "were", "was"),
            with_indefinite_article(&predicate_description(source, "creature"))
        ),
        Condition::SourceDealtCombatDamage => "this permanent has dealt combat damage".into(),
        Condition::SourceDealtDamage => "this permanent has dealt damage".into(),
        Condition::SourceDamagedCreatureThisTurn => {
            "this permanent dealt damage to another creature this turn".into()
        }
        Condition::AllOf(conditions) => conditions
            .iter()
            .map(|condition| condition_text_in(triggering, condition))
            .collect::<Vec<_>>()
            .join(" and "),
        Condition::AnyOf(conditions) => conditions
            .iter()
            .map(|condition| condition_text_in(triggering, condition))
            .collect::<Vec<_>>()
            .join(" or "),
        Condition::CastFrom { zone, owner } => {
            let cast = if negative {
                "you didn't cast it"
            } else {
                "you cast it"
            };
            let was = if negative { "wasn't" } else { "was" };
            match (zone, owner) {
                (None, None) => cast.into(),
                (None, Some(Actor::You)) => format!("{cast} from a zone you own"),
                (None, Some(Actor::Opponent)) => format!("{cast} from an opponent's zone"),
                (None, Some(Actor::AnyPlayer)) => format!("it {was} cast"),
                (Some(zone), None | Some(Actor::AnyPlayer)) => {
                    format!("this spell {was} cast from {}", zone_phrase(*zone))
                }
                (Some(zone), Some(who)) => {
                    let owner = if *who == Actor::You {
                        "your"
                    } else {
                        "an opponent's"
                    };
                    format!("{cast} from {owner} {}", zone_word(*zone))
                }
            }
        }
        Condition::Not(inner) => match inner.as_ref() {
            Condition::Not(positive) => condition_text_in(triggering, positive),
            Condition::YourTurn => "it's an opponent's turn".into(),
            Condition::AllOf(parts)
                if matches!(
                    parts.as_slice(),
                    [Condition::YourTurn, Condition::DuringMainPhase]
                        | [Condition::DuringMainPhase, Condition::YourTurn]
                ) =>
            {
                "it isn't your main phase".into()
            }
            Condition::SourceTapped => "this is untapped".into(),
            Condition::SourceDealtCombatDamage => {
                "this permanent hasn't dealt combat damage".into()
            }
            Condition::SourceDealtDamage => "this permanent hasn't dealt damage".into(),
            Condition::SourceAttackingAlone => "it isn't attacking alone".into(),
            Condition::Moved => "you don't".into(),
            Condition::SourceMatches(predicate) if solved_source(predicate) => {
                "this isn't solved".into()
            }
            Condition::SourceMatches(predicate) => {
                if let Some(keyword) = predicate
                    .fast()
                    .keyword
                    .filter(|&k| *predicate == CardPredicate::keyword(k))
                {
                    return format!("this doesn't have {}", keyword.printed());
                }
                if *predicate
                    == (CardPredicate::default().with(|fields| {
                        fields.counters = crate::state::predicate::CounterPresence::Absent
                    }))
                {
                    return "this has a counter on it".into();
                }
                format!(
                    "this isn't {}",
                    with_indefinite_article(&predicate_description(predicate, "permanent"))
                )
            }
            Condition::Compare { .. }
                if let Some((predicate, 1)) = inner.control_count_threshold() =>
            {
                format!(
                    "you don't control {}",
                    with_indefinite_article(&predicate_description(predicate, "permanent"))
                )
            }
            Condition::IsPrime(value) => format!(
                "{} isn't a prime number",
                value_description(triggering, value)
            ),
            Condition::Compare { left, op, right } => format!(
                "{} {} {}",
                value_description(triggering, left),
                match op {
                    CompareOp::Eq => "isn't",
                    CompareOp::Ge => "is less than",
                    CompareOp::Gt => "is at most",
                    CompareOp::Le => "is greater than",
                    CompareOp::Lt => "is at least",
                },
                value_description(triggering, right)
            ),
            condition => format!(
                "it isn't the case that {}",
                condition_text_in(triggering, condition)
            ),
        },
        Condition::AsCast(inner) => {
            format!("{} as it was cast", condition_text_in(triggering, inner))
        }
        Condition::Kicked => "it was kicked".into(),
        Condition::GiftPromised | Condition::OffspringPaid | Condition::AdditionalCostPaid(_) => {
            match condition.additional_cost_paid() {
                Some(AdditionalCostKind::Gift) => "its gift was promised".into(),
                Some(AdditionalCostKind::Bargain) => "it was bargained".into(),
                Some(AdditionalCostKind::CollectEvidence) => "evidence was collected".into(),
                Some(kind) => format!("{} was paid", additional_cost_name(kind)),
                None => unreachable!("matched an additional cost condition"),
            }
        }
        Condition::PaidToward(Toward::Alternative) => {
            "it was cast using an alternative cost's payment".into()
        }
        Condition::PaidToward(toward) => {
            format!("it paid a {} cost", toward_words(*toward))
        }
        Condition::CastWithKeyword(keyword) => {
            format!("its {} cost was paid", play_keyword_words(*keyword))
        }
        Condition::AllTargetsLegal => "all targets are still legal".into(),
        Condition::TargetMatches {
            whose,
            another,
            predicate,
        } => {
            if *whose == Whose::controlled_by(Actor::You) && !another && predicate.is_default() {
                return if negative {
                    "you didn't control that target"
                } else {
                    "you controlled that target"
                }
                .into();
            }
            let kind = predicate_description(predicate, "permanent");
            let target = if *another {
                format!("another {kind}")
            } else {
                with_indefinite_article(&kind)
            };
            format!(
                "that target {is} {target}{}",
                whose_description(*whose, false)
            )
        }
        Condition::OwnsMeldPair { partner } => {
            format!("you own and control this and a creature named {partner}")
        }
        Condition::SourceMatches(predicate) if solved_source(predicate) => "this is solved".into(),
        Condition::SourceMatches(predicate) => {
            format!("this is {}", predicate_description(predicate, "permanent"))
        }
        Condition::SourceUnprepared => "this is unprepared".into(),
        Condition::SourceHarnessed => "this is harnessed".into(),
        Condition::SourceTapped => "this is tapped".into(),
        Condition::SourceSuspended => "this card is suspended".into(),
        Condition::SourceOnBattlefield => "this is on the battlefield".into(),
        Condition::SourceAttackingAlone => "it's attacking alone".into(),
        Condition::SourceAttacking => "it's attacking".into(),
        Condition::SourceAttackedThisCombat => "this attacked this combat".into(),
        Condition::SourceSaddled => "this is saddled".into(),
        Condition::SourceClassLevel(level) => format!("this Class is level {level}"),
        Condition::SourceChosenAnchorWord(word) => format!("{word} was chosen"),
        Condition::SourceClassLevelAtLeast(level) => {
            format!("this Class is level {level} or greater")
        }
        Condition::TriggeringHadCounters => "it had counters on it".into(),
        Condition::TriggeringMatches(predicate) => {
            format!("it was {}", predicate_description(predicate, "permanent"))
        }
        Condition::MovedMatching {
            whose,
            another,
            predicate,
        } => {
            let whose = if whose.is_any() {
                ""
            } else if *whose == Whose::controlled_by(Actor::You) {
                " you controlled"
            } else {
                " of that player"
            };
            let described = predicate_description(predicate, "permanent");
            let described = if *another {
                format!("another {described}")
            } else {
                with_indefinite_article(&described)
            };
            format!("{described}{whose} was moved this way")
        }
        Condition::CardsThisWayMatch(predicate) => format!(
            "the cards found this way include a {}",
            predicate_description(predicate, "card")
        ),
        Condition::AttachedTo {
            attachment,
            host,
            predicate,
        } if attachment.is_this() && host.is_any() => format!(
            "the attached permanent {is} {}",
            with_indefinite_article(&predicate_description(predicate, "permanent"))
        ),
        Condition::AttachedTo {
            attachment,
            host,
            predicate,
        } => format!(
            "{} {is} attached to {}{}",
            selector_description(triggering, attachment),
            with_indefinite_article(&predicate_description(predicate, "permanent")),
            whose_description(*host, false)
        ),
        Condition::ObjectsShareColor { of } => format!(
            "at least two of {} share a color",
            selector_description(triggering, of)
        ),
        Condition::ObjectsShareName { of } => format!(
            "at least two of {} have the same name",
            selector_description(triggering, of)
        ),
        Condition::ObjectsShareCardType { of, any_pair } => format!(
            "{} of {} share a card type",
            if *any_pair { "at least two" } else { "all" },
            selector_description(triggering, of)
        ),
        Condition::SpellManaFrom(predicate) => format!(
            "mana from a {} was spent to cast this spell",
            predicate_description(predicate, "permanent")
        ),
        Condition::TriggeringSpellManaFrom(predicate) => format!(
            "mana from a {} was spent to cast it",
            predicate_description(predicate, "permanent")
        ),
        Condition::TriggeringSpellMatches(predicate) => format!(
            "that spell is a {}",
            predicate_description(predicate, "spell")
        ),
        Condition::TargetCardExiled(predicate) => format!(
            "a {} was exiled this way",
            predicate_description(predicate, "card")
        ),
        Condition::Moved => "you do".into(),
        Condition::WonFlip => "you win the flip".into(),
        Condition::CountersPut => "you put counters this way".into(),
        Condition::Suspected => "you do".into(),
    }
}

pub(crate) fn card_type(t: CardType) -> &'static str {
    match t {
        CardType::Creature => "creature",
        CardType::Instant => "instant",
        CardType::Sorcery => "sorcery",
        CardType::Planeswalker => "planeswalker",
        CardType::Land => "land",
        CardType::Enchantment => "enchantment",
        CardType::Artifact => "artifact",
        CardType::Kindred => "kindred",
        CardType::Battle => "battle",
        CardType::Conspiracy => "conspiracy",
    }
}

pub(crate) fn color_word(color: Color) -> &'static str {
    match color {
        Color::White => "white",
        Color::Blue => "blue",
        Color::Black => "black",
        Color::Red => "red",
        Color::Green => "green",
        Color::Colorless => "colorless",
        Color::Generic => "generic",
    }
}

pub(crate) fn with_indefinite_article(phrase: &str) -> String {
    let article = if phrase.starts_with(['a', 'e', 'i', 'o', 'u', 'A', 'E', 'I', 'O', 'U']) {
        "an"
    } else {
        "a"
    };
    format!("{article} {phrase}")
}

/// "If [a matching] spell is countered this way, exile it instead ..."
fn countered_exile_description(exile_if: Option<&CardPredicate>) -> String {
    let Some(predicate) = exile_if else {
        return String::new();
    };
    let subject = if *predicate == CardPredicate::default() {
        "it".into()
    } else {
        with_indefinite_article(&predicate_description(predicate, "spell"))
    };
    format!(". If {subject} is countered this way, exile it instead of putting it into its owner's graveyard")
}

pub(crate) fn predicate_description(p: &CardPredicate, noun: &str) -> String {
    let crate::state::predicate::WirePredicate {
        source_relation,
        named,
        keyword,
        counters,
        in_combat,
        attacking_alone,
        blocking,
        blocked,
        token,
        with_counter,
        attacking,
        attacking_you,
        tapped,
        designation,
        untapped,
        face_down,
        entered_this_turn,
        from_battlefield_this_turn,
        put_into_graveyard_this_turn,
        discarded_this_turn,
        warped,
        subtypes_any,
        colors_any,
        min_colors,
        mana_cost,
        has_mana_symbol,
        could_produce,
        has_x_in_mana_cost,
        has_adventure,
        no_abilities,
        has_disguise,
        has_unearth,
        has_activated_ability,
        play_keyword,
        cast_with,
        even_mana_value,
        no_name,
        supertype,
        any_of,
        none_of,
        min_power,
        min_toughness,
        card_type: kind,
        card_types_any,
        subtype,
        max_power,
        max_toughness,
        max_power_plus_toughness,
        toughness_greater_than_power,
        attacked_this_turn,
        was_dealt_damage_this_turn,
        has_dealt_damage_this_turn,
        counter_put_by_you_this_turn,
        crewed_source_this_turn,
        saddled_source_this_turn,
        equipped,
        enchanted,
        enchanted_by_you,
        power_greater_than_base_power,
        modified,
        min_mana_value,
        max_mana_value,
    } = &p.wire();
    let mut terms = Vec::new();
    if *tapped {
        terms.push("tapped".into());
    }
    if let Some(d) = designation {
        terms.push(d.name().replace('_', "-"));
    }
    if *untapped {
        terms.push("untapped".into());
    }
    if *face_down {
        terms.push("face-down".into());
    }
    if *equipped {
        terms.push("equipped".into());
    }
    if *enchanted {
        terms.push("enchanted".into());
    }
    if *enchanted_by_you {
        terms.push("enchanted by an Aura you control".into());
    }
    if *power_greater_than_base_power {
        terms.push("with power greater than its base power".into());
    }
    if *modified {
        terms.push("modified".into());
    }
    if !colors_any.is_empty() {
        terms.push(
            colors_any
                .iter()
                .map(|color| color_word(*color))
                .collect::<Vec<_>>()
                .join(" or "),
        );
    }
    if let Some(count) = min_colors {
        terms.push(match count {
            2 => "multicolored".into(),
            count => format!("{count}-or-more-color"),
        });
    }
    if let Some(keyword) = keyword {
        terms.push(keyword.printed().into());
    }
    terms.extend(supertype.iter().map(ToString::to_string));
    let mut suffixes = Vec::new();
    for excluded in none_of {
        if *excluded == CardPredicate::keyword(Keyword::Flying) {
            suffixes.push("without flying".into());
        } else {
            terms.push(exclusion_description(excluded));
        }
    }
    terms.extend(subtype.iter().map(ToString::to_string));
    if !subtypes_any.is_empty() {
        terms.push(format!("({})", subtypes_any.join(" or ")));
    }
    // A noun naming the same card type replaces it ("one or more creatures").
    if let Some(t) = kind.filter(|t| noun.strip_suffix('s').unwrap_or(noun) != card_type(*t)) {
        let name = card_type(t);
        terms.push(match (noun, t) {
            ("permanents", CardType::Sorcery) => "sorceries".into(),
            ("permanents", _) => format!("{name}s"),
            _ => name.into(),
        });
    }
    if !any_of.is_empty() {
        terms.push(format!(
            "({})",
            any_of
                .iter()
                .map(|alternative| predicate_description(alternative, ""))
                .map(|text| text.trim().to_string())
                .collect::<Vec<_>>()
                .join(" or ")
        ));
    }
    if !card_types_any.is_empty() {
        terms.push(format!(
            "({})",
            card_types_any
                .iter()
                .map(|t| card_type(*t))
                .collect::<Vec<_>>()
                .join(" or ")
        ));
    }
    if !noun.is_empty() && (kind.is_none() || !matches!(noun, "permanent" | "permanents")) {
        terms.push(noun.into());
    }
    if let Some(relation) = source_relation {
        terms.push(
            match relation {
                SourceRelation::Namesake => "with the same name as this permanent",
                SourceRelation::ChosenColor => "of the chosen color",
                SourceRelation::SharesColorWithSource => "that shares a color with this spell",
                SourceRelation::ChosenSubtype => "of the chosen type",
                SourceRelation::ChosenCardType => "of the chosen card type",
                SourceRelation::ChosenName => "with the chosen name",
                SourceRelation::ExiledWithSourceName => {
                    "with the same name as a card exiled with this"
                }
                SourceRelation::SharesCardTypeWithExiledWithSource => {
                    "that shares a card type with a card exiled with this"
                }
                SourceRelation::SharesNoLandTypeWithYourLands => {
                    "that doesn't share a land type with a land you control"
                }
                SourceRelation::ChosenParity => "with mana value of the chosen quality",
                SourceRelation::ManaValueEqualsChosenNumber => {
                    "with mana value equal to the chosen number"
                }
                SourceRelation::PowerEqualsToughness => "with power equal to its toughness",
                SourceRelation::PowerEqualsChosenNumber => "with power equal to the chosen number",
                SourceRelation::ToughnessEqualsChosenNumber => {
                    "with toughness equal to the chosen number"
                }
                SourceRelation::ManaValueAtMostManaSpentToCast => {
                    "with mana value less than or equal to the mana spent to cast this permanent"
                }
                SourceRelation::ManaValueAtMostYourLands => {
                    "with mana value less than or equal to the number of lands you control"
                }
                SourceRelation::ManaValueAtMostSourcePower => {
                    "with mana value less than or equal to this permanent's power"
                }
                SourceRelation::ManaValueEqualsSourcePower => {
                    "with mana value equal to this permanent's power"
                }
                SourceRelation::PowerGreaterThanSource => {
                    "with power greater than this permanent's power"
                }
                SourceRelation::PowerLessThanSource => {
                    "with power less than this permanent's power"
                }
                SourceRelation::PowerAtMostSource => {
                    "with power less than or equal to this permanent's power"
                }
                SourceRelation::Other => "other than this permanent",
                SourceRelation::OtherThanGrantor => {
                    "other than the permanent granting this ability"
                }
                SourceRelation::This => "that is this permanent",
                SourceRelation::Attached => "that is attached to this permanent",
                SourceRelation::BlockedBySource => "blocked by this creature",
                SourceRelation::NamesakeOfLegendaryYouControl => {
                    "with the same name as a legendary permanent you control"
                }
                SourceRelation::SharesNameWithAnotherPermanentYouControl => {
                    "with the same name as another permanent you control"
                }
                SourceRelation::NamesakeOfTokenYouControl => {
                    "with the same name as a token you control"
                }
                SourceRelation::NamesakeOfRoomYouControl => {
                    "with the same name as a Room you control"
                }
            }
            .into(),
        );
    }
    if let Some(name) = named {
        terms.push(format!("named {name}"));
    }
    if *token {
        terms.push("token".into());
    }
    if let Some(n) = min_power {
        terms.push(format!("with power at least {n}"));
    }
    if let Some(n) = max_power {
        terms.push(format!("with power at most {n}"));
    }
    if *attacked_this_turn {
        terms.push("that attacked this turn".into());
    }
    if *was_dealt_damage_this_turn {
        terms.push("that was dealt damage this turn".into());
    }
    if *has_dealt_damage_this_turn {
        terms.push("that dealt damage this turn".into());
    }
    if let Some(kind) = counter_put_by_you_this_turn {
        terms.push(format!(
            "that you put a {} counter on this turn",
            counter_description(*kind)
        ));
    }
    if *crewed_source_this_turn {
        terms.push("that crewed it this turn".into());
    }
    if *saddled_source_this_turn {
        terms.push("that saddled it this turn".into());
    }
    if let Some(n) = min_toughness {
        terms.push(format!("with toughness {n} or greater"));
    }
    if let Some(n) = max_toughness {
        terms.push(format!("with toughness {n} or less"));
    }
    if let Some(n) = max_power_plus_toughness {
        terms.push(format!("with total power and toughness {n} or less"));
    }
    if *toughness_greater_than_power {
        terms.push("with toughness greater than its power".into());
    }
    if *no_abilities {
        terms.push("with no abilities".into());
    }
    if let Some(keyword) = play_keyword {
        terms.push(format!("with {}", play_keyword_words(*keyword)));
    }
    if let Some(keyword) = cast_with {
        terms.push(format!(
            "that was cast for its {} cost",
            play_keyword_words(*keyword)
        ));
    }
    if *even_mana_value {
        terms.push("with even mana value".into());
    }
    if *no_name {
        terms.push("that doesn't have a name".into());
    }
    if *has_x_in_mana_cost {
        terms.push("with {X} in its mana cost".into());
    }
    if *has_disguise {
        terms.push("with disguise".into());
    }
    if *has_unearth {
        terms.push("with unearth".into());
    }
    if *has_activated_ability {
        terms.push("with an activated ability".into());
    }
    if *has_adventure {
        terms.push("that has an Adventure".into());
    }
    if let Some(cost) = mana_cost {
        terms.push(format!(
            "with mana cost {}",
            cost_description(cost.as_cost())
        ));
    }
    if let Some(color) = has_mana_symbol {
        terms.push(format!(
            "with one or more {} mana symbols in its mana cost",
            color_word(*color)
        ));
    }
    if let Some(color) = could_produce {
        terms.push(format!("that could produce {{{}}}", color.symbol()));
    }
    terms.extend(suffixes);
    if let Some(n) = max_mana_value {
        terms.push(format!("with mana value {n} or less"));
    }
    if let Some(n) = min_mana_value {
        terms.push(format!("with mana value at least {n}"));
    }
    match counters {
        crate::state::predicate::CounterPresence::Unconstrained => {}
        crate::state::predicate::CounterPresence::Absent => {
            terms.push("with no counters on it".into())
        }
        crate::state::predicate::CounterPresence::Present => {
            terms.push("with one or more counters on it".into())
        }
    }
    if let Some(kind) = with_counter {
        terms.push(format!(
            "with a {} counter on it",
            counter_description(*kind)
        ));
    }
    if *entered_this_turn {
        terms.push("that entered this turn".into());
    }
    if *from_battlefield_this_turn {
        terms.push("put into a graveyard from the battlefield this turn".into());
    }
    if *put_into_graveyard_this_turn {
        terms.push("put into a graveyard this turn".into());
    }
    if *discarded_this_turn {
        terms.push("discarded this turn".into());
    }
    if *warped {
        terms.insert(0, "warped".into());
    }
    if *attacking_you {
        terms.insert(0, "attacking you".into());
    } else if *attacking {
        terms.insert(0, "attacking".into());
    }
    if *attacking_alone {
        terms.insert(0, "attacking alone".into());
    }
    if *blocked {
        terms.insert(0, "blocked".into());
    }
    if *blocking {
        terms.insert(0, "blocking".into());
    }
    if *in_combat {
        terms.insert(0, "attacking or blocking".into());
    }
    terms.join(" ")
}

fn exclusion_description(excluded: &CardPredicate) -> String {
    let w = excluded.wire();
    if !w.colors_any.is_empty()
        && *excluded
            == (CardPredicate::default().with(|fields| fields.colors_any = w.colors_any.clone()))
    {
        match w.colors_any.as_slice() {
            [color] => return format!("non{}", color_word(*color)),
            colors if colors == Color::COLORS => return "colorless".into(),
            _ => {}
        }
    }
    if *excluded == CardPredicate::token() {
        return "nontoken".into();
    }
    if let Some(kind) = w.card_type {
        if *excluded == CardPredicate::card_type(kind) {
            return format!("non{}", card_type(kind));
        }
    }
    if let Some(kind) = &w.subtype {
        if *excluded == CardPredicate::subtype(kind) {
            return format!("non-{kind}");
        }
    }
    if let Some(kind) = &w.supertype {
        if *excluded == CardPredicate::supertype(kind) {
            return format!("non{kind}");
        }
    }
    format!(
        "not ({})",
        predicate_description(excluded, "permanent").trim()
    )
}

pub(crate) fn counter_description(kind: CounterKind) -> &'static str {
    match kind {
        CounterKind::PlusOnePlusOne => "+1/+1",
        CounterKind::MinusOneMinusOne => "-1/-1",
        CounterKind::DoubleStrike => "double strike",
        CounterKind::Indestructible => "indestructible",
        CounterKind::FirstStrike => "first strike",
        _ => kind.name(),
    }
}

/// How a clause's targets stand to each other, as a suffix of the clause.
fn together_description(together: TargetsTogether) -> &'static str {
    match together {
        TargetsTogether::ShareCreatureType => " that share a creature type",
        TargetsTogether::ShareCardType => " that share a card type",
        TargetsTogether::DistinctCardTypes => " that each have a different card type",
        TargetsTogether::DistinctNames => " with different names",
        TargetsTogether::SameGraveyard => " from a single graveyard",
    }
}

fn relation_description(relation: Option<crate::state::ability::TargetRelation>) -> String {
    use crate::state::ability::TargetRelation;
    match relation {
        None => String::new(),
        Some(TargetRelation::DistinctFromEarlier) => ", other than the earlier targets".into(),
        Some(TargetRelation::AttachedToEarlier(clause)) => {
            format!(" attached to the target of clause {}", clause + 1)
        }
        Some(TargetRelation::SameControllerAs(clause)) => {
            format!(
                ", controlled by the player or permanent's controller from clause {}",
                clause + 1
            )
        }
        Some(TargetRelation::OtherThanTargeted) => " other than that permanent".into(),
        Some(TargetRelation::OtherThanTriggering) => " other than the triggering object".into(),
        Some(TargetRelation::OtherThanHost) => {
            " other than the enchanted or equipped permanent".into()
        }
        Some(TargetRelation::OwnedByEarlier(clause)) => {
            format!(" owned by the player targeted in clause {}", clause + 1)
        }
        Some(TargetRelation::OwnedByControllerOf(clause)) => {
            format!(
                " owned by the controller of the target in clause {}",
                clause + 1
            )
        }
        Some(TargetRelation::DifferentControllerFrom(clause)) => {
            format!(
                " controlled by a different player than the target of clause {}",
                clause + 1
            )
        }
    }
}

/// A single bounded target moved to the battlefield can be named in the
/// instruction itself. Clauses with other choices retain the separate prompt.
fn bounded_return_description(
    triggering: TriggerText,
    requirement: &TargetRequirement,
    effects: &[Effect],
) -> Option<String> {
    let TargetRequirement {
        spec,
        min: 1,
        max: 1,
        another: _,
        max_mana_value: Some(max),
        exact_mana_value: None,
        together: None,
        max_x: false,
        max_value: None,
        up_to_if_kicked: None,
        only_if_paid: None,
        total_mana_value_at_most: None,
        chooser: TargetChooser::Controller,
        condition: None,
        division: None,
        relation: None,
    } = requirement
    else {
        return None;
    };
    let [Effect::Move {
        what: ObjectSelector::Target(moved),
        to: ZoneType::Battlefield,
        tapped,
        transformed: false,
        attacking: false,
        under: None,
        with_counters,
        entry_modifications,
        linked: None,
        optional: false,
        library_end: None,
        library_depth: None,
        unrevealed: false,
        face_down: false,
        cloaked: false,
        shuffled: false,
        attacking_player: None,
        attach_to: None,
    }] = effects
    else {
        return None;
    };
    if !entry_modifications.is_empty() || !with_counters.is_empty() {
        return None;
    }
    if moved.as_deref().is_some_and(|moved| moved != spec)
        || !spec.accepts_zone(ZoneType::Graveyard)
    {
        return None;
    }
    let tapped = if *tapped { " tapped" } else { "" };
    let target = requirement_target_description(requirement);
    let max = value_description(triggering, max);
    Some(format!(
        "Put {target} with mana value at most {max} onto the battlefield{tapped}"
    ))
}

/// Describe source exclusion (CR 115, 602.2b) at the target choice.
/// References to that choice in the effect body use the spec alone.
fn requirement_target_description(requirement: &TargetRequirement) -> String {
    let target = target_description(&requirement.spec);
    if requirement.another {
        format!("another {target}")
    } else {
        target
    }
}

fn target_description(spec: &TargetSpec) -> String {
    if spec.is_any_target() {
        return "target any target".into();
    }
    let mut choices = Vec::new();
    if let Some(actor) = spec.player_selector() {
        choices.push(
            match actor {
                Actor::You => "you",
                Actor::Opponent => "opponent",
                Actor::AnyPlayer => "player",
            }
            .into(),
        );
    }
    let count = if spec.single_target {
        " with a single target"
    } else {
        ""
    };
    let nonstack = spec.permanent_clause().is_some();
    let combine_stack = spec.abilities.as_ref().is_some_and(|ability| {
        ability.kind.is_none()
            && spec.objects.branch_admits_zone(ZoneType::Stack)
            && spec.objects.any_of.is_empty()
            && spec.objects.predicate.is_default()
            && ability.source.is_none()
            && !ability.loyalty
            && spec.objects.whose == Whose::controlled_by(ability.controller)
            && !spec.objects.not_cast_from_owners_hand
    });
    if let Some(ability) = spec.abilities.as_ref().filter(|_| !combine_stack) {
        let noun = match ability.kind {
            _ if ability.loyalty => "loyalty ability",
            Some(StackAbilityKind::Activated) => "activated ability",
            Some(StackAbilityKind::Triggered) => "triggered ability",
            None => "activated or triggered ability",
        };
        let whose = whose_description(Whose::controlled_by(ability.controller), false);
        let from = ability.source.as_deref().map_or(String::new(), |source| {
            format!(" from {}", predicate_description(source, "source"))
        });
        choices.push(format!("{noun}{whose}{from}{count}"));
    }
    for branch in spec.objects.branches() {
        let spells = branch.branch_admits_zone(ZoneType::Stack);
        let permanents = nonstack && branch.branch_admits_zone(ZoneType::Battlefield);
        let graveyard = nonstack && branch.branch_admits_zone(ZoneType::Graveyard);
        let whose = whose_description(branch.whose, false);
        let origin = if branch.not_cast_from_owners_hand {
            " that wasn't cast from its owner's hand"
        } else {
            ""
        };
        if spells && combine_stack {
            let noun = if spec.single_target {
                "spell or ability"
            } else {
                "spell, activated ability, or triggered ability"
            };
            choices.push(format!("{noun}{whose}{count}"));
        } else if spells && permanents && !graveyard && origin.is_empty() {
            let object = predicate_description(&branch.predicate, "spell or permanent");
            choices.push(format!("{object}{whose}"));
            continue;
        } else if spells {
            let spell = predicate_description(&branch.predicate, "spell");
            let aimed = spec
                .targets_permanent
                .as_deref()
                .map_or(String::new(), |clause| {
                    let target = predicate_description(&clause.predicate, "permanent");
                    format!(
                        " that targets {}{}",
                        target,
                        whose_description(clause.whose, false)
                    )
                });
            let aimed = match spec.targets_player {
                Some(Actor::You) => format!("{aimed} that targets you"),
                Some(Actor::Opponent) => format!("{aimed} that targets an opponent"),
                Some(Actor::AnyPlayer) => format!("{aimed} that targets a player"),
                None => aimed,
            };
            choices.push(format!("{spell}{whose}{aimed}{count}{origin}"));
        }
        if permanents {
            let permanent = predicate_description(&branch.predicate, "permanent");
            let zone = if graveyard {
                " from the battlefield"
            } else {
                ""
            };
            choices.push(format!("{permanent}{whose}{zone}"));
        }
        if graveyard {
            let card = predicate_description(&branch.predicate, "card");
            let zone = match branch.whose.owned_by {
                Actor::You => " in your graveyard",
                Actor::Opponent => " from that player's graveyard",
                Actor::AnyPlayer => " from a graveyard",
            };
            choices.push(format!("{card}{zone}"));
        }
        if spec.exiled_with_source && branch.branch_admits_zone(ZoneType::Exile) {
            let card = predicate_description(&branch.predicate, "card");
            choices.push(format!("{card} exiled with this permanent"));
        }
    }
    format!("target {}", choices.join(" or "))
}

fn describe_play_origin(
    mut subject: String,
    who: Actor,
    from: Option<ZoneType>,
    outside_hand: bool,
) -> String {
    if outside_hand {
        subject.push_str(&format!(
            " from anywhere other than {} hand",
            actor_possessive(who)
        ));
    }
    if let Some(zone) = from {
        subject.push_str(" from ");
        subject.push_str(zone_phrase(zone));
    }
    subject
}

pub(crate) fn zone_word(zone: ZoneType) -> &'static str {
    match zone {
        ZoneType::Library => "library",
        ZoneType::Hand => "hand",
        ZoneType::Battlefield => "battlefield",
        ZoneType::Graveyard => "graveyard",
        ZoneType::Exile => "exile",
        ZoneType::Stack => "stack",
        ZoneType::Command => "command zone",
    }
}

pub(crate) fn zone_phrase(zone: ZoneType) -> &'static str {
    match zone {
        ZoneType::Graveyard => "a graveyard",
        ZoneType::Hand => "a hand",
        ZoneType::Library => "a library",
        ZoneType::Exile => "exile",
        ZoneType::Battlefield => "the battlefield",
        ZoneType::Stack => "the stack",
        ZoneType::Command => "the command zone",
    }
}

/// "you" -> "your"; any other noun phrase takes 's.
fn possessive(noun: &str) -> String {
    if noun == "you" {
        "your".into()
    } else {
        format!("{noun}'s")
    }
}

fn player_description(triggering: TriggerText, player: &PlayerSelector) -> String {
    match player {
        PlayerSelector::You => "you".into(),
        PlayerSelector::EachOpponent => "each opponent".into(),
        PlayerSelector::EachPlayer => "each player".into(),
        PlayerSelector::TriggeringPlayer => "that player".into(),
        PlayerSelector::TriggeringPlayersOpponents => "each of that player's opponents".into(),
        PlayerSelector::DamagedThisWay => "each player dealt damage this way".into(),
        PlayerSelector::Accepting => "each player who accepts".into(),
        PlayerSelector::Declining => "each player who doesn't".into(),
        PlayerSelector::TargetOwner => "its owner".into(),
        PlayerSelector::TargetController => "its controller".into(),
        PlayerSelector::TargetOrController => "that player or that permanent's controller".into(),
        PlayerSelector::TriggeringController => "that object's controller".into(),
        PlayerSelector::TargetClause(index)
            if *index < 64 && triggering.multi_player_clauses & 1 << index != 0 =>
        {
            "each target player".into()
        }
        PlayerSelector::TargetClause(_) => "target player".into(),
        PlayerSelector::Target(target) => triggering
            .chosen(target)
            .unwrap_or_else(|| "target player".into()),
        PlayerSelector::EnchantedPlayer => "enchanted player".into(),
        PlayerSelector::AttachedController => "the attached permanent's controller".into(),
        PlayerSelector::ChosenPlayer => "the chosen player".into(),
        PlayerSelector::SourceOwner => "this object's owner".into(),
        PlayerSelector::ResolvingController => "the controller of this ability".into(),
        PlayerSelector::ControlsMost(predicate) => format!(
            "each player who controls the most {}",
            predicate_description(predicate, "permanents")
        ),
        PlayerSelector::OwnerOf(what) => {
            format!(
                "{} owner",
                possessive(&selector_description(triggering, what))
            )
        }
        PlayerSelector::ControllerOf(what) => {
            format!(
                "{} controller",
                possessive(&selector_description(triggering, what))
            )
        }
    }
}

/// "Put X on top of / second from the top of / on the bottom of its owner's library".
fn library_placement(what: &str, end: LibraryEnd) -> String {
    match end {
        LibraryEnd::Top => format!("Put {what} on top of its owner's library"),
        LibraryEnd::Bottom => format!("Put {what} on the bottom of its owner's library"),
        LibraryEnd::BottomRandom => {
            format!("Put {what} on the bottom of its owner's library in a random order")
        }
        LibraryEnd::FromTop(n) => {
            format!(
                "Put {what} into its owner's library {} from the top",
                ordinal(n.into())
            )
        }
    }
}

fn selector_description(triggering: TriggerText, selector: &ObjectSelector) -> String {
    describe_selector(triggering, selector, false)
}

fn describe_selector(
    triggering: TriggerText,
    selector: &ObjectSelector,
    collection: bool,
) -> String {
    let each = if collection { "" } else { "each " };
    match selector {
        ObjectSelector::AllTargets => "all targets".into(),
        ObjectSelector::ClauseTarget(index) => format!("the targets of clause {}", index + 1),
        ObjectSelector::This => "this".into(),
        ObjectSelector::Affected => "the affected object".into(),
        ObjectSelector::Target(target) => triggering
            .chosen(target)
            .unwrap_or_else(|| "that target".into()),
        ObjectSelector::Targets => format!(
            "each chosen {}",
            triggering
                .active_target
                .map_or_else(|| "target".into(), target_description)
        ),
        ObjectSelector::TargetAndSameName(declared) => {
            let target = declared.as_deref().or(triggering.active_target);
            let permanent = target.is_some_and(|spec| spec.permanent_clause().is_some());
            let (noun, that) = if permanent {
                ("permanents", "permanent")
            } else {
                ("cards", "card")
            };
            format!(
                "{} and all other {noun} with the same name as that {that}",
                target.map_or_else(|| "that target".into(), target_description)
            )
        }
        ObjectSelector::Triggering => format!("that {}", triggering.noun),
        ObjectSelector::TriggeringSpellTargets => "the permanents it targeted".into(),
        ObjectSelector::TriggeringDamageRecipient => "that permanent or player".into(),
        ObjectSelector::AttackedDefender => "the player or planeswalker it's attacking".into(),
        ObjectSelector::Stack { controller } => match controller {
            Actor::You => "all spells and abilities you control".into(),
            Actor::Opponent => "all spells and abilities your opponents control".into(),
            _ => "all spells and abilities".into(),
        },
        ObjectSelector::Attached => "the permanent this is attached to".into(),
        ObjectSelector::AttachedTo(of) => format!(
            "the permanents attached to {}",
            describe_selector(triggering, of, false)
        ),
        ObjectSelector::CanEquip { equipment, hosts } => format!(
            "Equipment among {} that can attach to {}",
            describe_selector(triggering, equipment, true),
            describe_selector(triggering, hosts, true),
        ),
        ObjectSelector::CreatedThisWay => "that token".into(),
        ObjectSelector::Amassed => "the amassed Army".into(),
        ObjectSelector::GraveyardTopMatching { owner, predicate } => format!(
            "the top {} of {} graveyard",
            predicate_description(predicate, "card"),
            possessive(&player_description(triggering, owner))
        ),
        ObjectSelector::LibraryBottom(count) => format!(
            "the bottom {} cards of your library",
            value_description(triggering.targeting_only(), count)
        ),
        ObjectSelector::LibraryExceptBottom => "all but the bottom card of your library".into(),
        ObjectSelector::ExiledWithSource => "the cards exiled with this permanent".into(),
        ObjectSelector::Remembered => "the remembered objects".into(),
        ObjectSelector::Grantor => "the permanent granting this ability".into(),
        ObjectSelector::Moved if triggering.moved_plural => "them".into(),
        ObjectSelector::Moved => "it".into(),
        ObjectSelector::Departed => "the permanent that left the battlefield".into(),
        ObjectSelector::CountersPutThisWay => "the permanents you put counters on this way".into(),
        ObjectSelector::CardsThisWay => "cards moved by the latest mill or discard".into(),
        ObjectSelector::DamagedThisWay => "each permanent dealt damage this way".into(),
        ObjectSelector::Selected if !triggering.selected_plural => "the selected card".into(),
        ObjectSelector::Selected => "the selected cards".into(),
        ObjectSelector::Unselected => "the unselected cards".into(),
        ObjectSelector::DrawnThisTurn => "cards in your hand drawn this turn".into(),
        ObjectSelector::LibraryTop(count) | ObjectSelector::LibraryTopOf { count, .. } => {
            let owner = match selector {
                ObjectSelector::LibraryTopOf { player, .. } => {
                    possessive(&player_description(triggering, player))
                }
                _ => "your".into(),
            };
            if **count == EffectValue::Fixed(1) {
                format!("the top card of {owner} library")
            } else {
                format!(
                    "the top {} cards of {owner} library",
                    value_description(triggering.targeting_only(), count)
                )
            }
        }
        ObjectSelector::Paid(how) => {
            let action = match how {
                How::Tapped => "tapped",
                How::Sacrificed => "sacrificed",
                How::Exiled => "exiled",
                How::Discarded => "discarded",
                How::Returned => "returned",
                How::Beheld => "beheld",
                How::Revealed => "revealed",
                How::Blighted => "blighted",
                How::Exerted => "exerted",
                How::Chosen => "chosen",
                How::LibraryBottom => "put on the bottom of your library",
                How::Unattached => "unattached",
                How::CounterRemoved(kind) => {
                    return format!(
                        "the permanent you removed a {} counter from to pay",
                        counter_description(*kind)
                    )
                }
            };
            format!("the permanent {action} to pay")
        }
        ObjectSelector::PaidToward(toward) => {
            format!("each object that paid a {} cost", toward_words(*toward))
        }
        ObjectSelector::OutsideGame => "cards you own outside the game".into(),
        ObjectSelector::Matching {
            of,
            predicate,
            in_zone,
            owned_by,
            ..
        } => format!(
            "{}{}{} among {}{}",
            if collection { "" } else { "all " },
            match owned_by {
                Actor::You => "your ",
                Actor::Opponent => "opponent's ",
                Actor::AnyPlayer => "",
            },
            predicate_description(predicate, if collection { "cards" } else { "card" }),
            describe_selector(triggering, of, collection),
            in_zone.map_or_else(String::new, |zone| format!(" now in {}", zone_word(zone)))
        ),
        ObjectSelector::Zone(zone) if collection => {
            format!("cards in your {}", zone_word(*zone))
        }
        ObjectSelector::Zone(zone) => format!("your {}", zone_word(*zone)),
        ObjectSelector::ZoneOf { player, zone } => format!(
            "{} {}",
            possessive(&player_description(triggering, player)),
            zone_word(*zone)
        ),
        ObjectSelector::Union(members) => members
            .iter()
            .map(|member| describe_selector(triggering, member, collection))
            .collect::<Vec<_>>()
            .join(if collection { " or " } else { " and " }),
        ObjectSelector::Players(who) => player_description(triggering, who),
        ObjectSelector::NextSpellOfType(kind) => {
            format!("the next {} spell you cast", card_type(*kind))
        }
        ObjectSelector::CounteredAbilitySources => {
            "the sources of abilities countered this way".into()
        }
        ObjectSelector::NextSpellYouCast => "the next spell you cast".into(),
        ObjectSelector::Chosen { clause, except } => {
            let choices = clause
                .branches_in(ZoneType::Battlefield)
                .map(|branch| {
                    let noun = predicate_description(&branch.predicate, "permanent");
                    let whose = if branch.whose == Whose::controlled_by(Actor::You) {
                        String::new()
                    } else {
                        whose_description(branch.whose, false)
                    };
                    format!("{noun}{whose}")
                })
                .collect::<Vec<_>>()
                .join(" or ");
            let article = if except.is_some() { "another" } else { "a" };
            format!("{article} {choices}")
        }
        ObjectSelector::Each(selected) => {
            let EachSelector {
                clause,
                controller,
                except,
                max_mana_value,
                exact_mana_value,
                max_toughness,
                min_power,
                same_name_as_target,
            } = &**selected;
            let power = min_power.as_ref().map_or_else(String::new, |value| {
                format!(
                    " with power {} or greater",
                    value_description(triggering, value)
                )
            });
            let toughness = max_toughness.as_ref().map_or_else(String::new, |value| {
                format!(
                    " with toughness {} or less",
                    value_description(triggering, value)
                )
            });
            let mana = match (max_mana_value, exact_mana_value) {
                (Some(value), _) => format!(
                    " with mana value {} or less",
                    value_description(triggering, value)
                ),
                (None, Some(value)) => {
                    format!(" with mana value {}", value_description(triggering, value))
                }
                _ => String::new(),
            };
            let bound = match controller {
                None => "",
                Some(BoundController::DamagedBySourceInCombat) => {
                    " controlled by a player dealt combat damage by this source this turn"
                }
                Some(BoundController::ChosenPlayer) => " the chosen player controls",
                Some(BoundController::TargetPlayer) => " target player controls",
                Some(BoundController::AffectedPlayer | BoundController::TargetClause(_)) => {
                    " that player controls"
                }
                Some(BoundController::TriggeringPlayer) => " the triggering player controls",
                Some(BoundController::TargetController) => " that permanent's controller controls",
            };
            let same_name = if *same_name_as_target {
                " with the same name as that permanent"
            } else {
                ""
            };
            let mut choices = Vec::new();
            for branch in clause.branches() {
                for zone in ObjectClause::BATCH_ZONES {
                    if !branch.branch_admits_zone(zone)
                        || (controller.is_some()
                            && !matches!(zone, ZoneType::Battlefield | ZoneType::Stack))
                    {
                        continue;
                    }
                    let predicate = &branch.predicate;
                    if matches!(zone, ZoneType::Battlefield | ZoneType::Stack) {
                        let other = if except.is_some() { "other " } else { "" };
                        let noun = predicate_description(
                            predicate,
                            match (zone, collection) {
                                (ZoneType::Stack, true) => "spells",
                                (ZoneType::Stack, false) => "spell",
                                (_, true) => "permanents",
                                (_, false) => "permanent",
                            },
                        );
                        let whose = whose_description(branch.whose, true);
                        choices.push(format!(
                            "{other}{noun}{mana}{toughness}{power}{whose}{bound}{same_name}"
                        ));
                        continue;
                    }
                    let zone = zone_word(zone);
                    let location = match branch.whose.owned_by {
                        Actor::You => format!("your {zone}"),
                        Actor::Opponent => format!("your opponents' {zone}s"),
                        Actor::AnyPlayer => format!("all {zone}s"),
                    };
                    let noun =
                        predicate_description(predicate, if collection { "cards" } else { "card" });
                    let excluded = match except {
                        Some(Except::Moved) => " except the cards just moved".to_string(),
                        Some(Except::This) => " except this card".to_string(),
                        Some(Except::Triggering) => {
                            format!(" except that {}", triggering.noun)
                        }
                        Some(Except::Target) => " except the target".to_string(),
                        Some(Except::CreatedThisWay) => {
                            " except the tokens just created".to_string()
                        }
                        Some(Except::Remembered) => " except the remembered cards".to_string(),
                        Some(Except::Selected) => " except the chosen permanents".to_string(),
                        Some(Except::SelectedAndKin) => {
                            " except each chosen creature and those sharing a type with it"
                                .to_string()
                        }
                        Some(Except::Matching { .. }) | None => String::new(),
                    };
                    choices.push(format!("{noun}{mana}{toughness} in {location}{excluded}"));
                }
            }
            format!("{each}{}", choices.join(" or "))
        }
    }
}

fn plural_objects(triggering: TriggerText, selector: &ObjectSelector) -> bool {
    use ObjectSelector::*;
    match selector {
        LibraryTop(count) | LibraryBottom(count) | LibraryTopOf { count, .. } => {
            **count != EffectValue::Fixed(1)
        }
        Moved => triggering.moved_plural,
        Selected => triggering.selected_plural,
        ClauseTarget(_)
        | AllTargets
        | Unselected
        | Union(_)
        | Matching { .. }
        | ExiledWithSource
        | Remembered
        | CardsThisWay
        | DrawnThisTurn
        | CountersPutThisWay
        | TargetAndSameName(_)
        | TriggeringSpellTargets
        | Stack { .. }
        | AttachedTo(_)
        | OutsideGame
        | LibraryExceptBottom => true,
        _ => false,
    }
}

/// A selector as the subject of a sentence.
fn selector_subject(triggering: TriggerText, selector: &ObjectSelector) -> String {
    capitalized(match selector {
        ObjectSelector::Triggering => "It".to_string(),
        ObjectSelector::Moved if triggering.moved_plural => "They".into(),
        other => selector_description(triggering, other),
    })
}

pub(crate) fn capitalized(mut text: String) -> String {
    if let Some(first) = text.get(..1) {
        text.replace_range(..1, &first.to_uppercase());
    }
    text
}

/// One sentence for a `Move`: the verb the destination implies, then its
/// terms.
fn move_description(
    triggering: TriggerText,
    what: &ObjectSelector,
    to: ZoneType,
    tapped: bool,
    transformed: bool,
    attacking: Option<Option<&PlayerSelector>>,
    under: Option<&EntersUnder>,
    with_counters: &[EntryCounters],
    linked: Option<LinkedExile>,
) -> String {
    // For self-returns such as flicker, leave the owner's control implicit.
    let returns_itself = matches!(what, ObjectSelector::This);
    // Moved unmarked, another player's card enters under your control
    // (CR 110.2a), which its owner's graveyard doesn't suggest.
    let takes = matches!(what, ObjectSelector::Target(declared)
    if declared.as_deref().or(triggering.active_target).is_some_and(|spec| {
        spec.objects.branches().any(|branch| {
            branch.branch_admits_zone(ZoneType::Graveyard) && branch.whose.owned_by != Actor::You
        })
    }));
    let what = selector_description(triggering, what);
    match to {
        ZoneType::Hand => format!("Return {what} to its owner's hand"),
        ZoneType::Battlefield => {
            let mut text = if returns_itself {
                "Return this card to the battlefield".to_string()
            } else {
                format!("Put {what} onto the battlefield")
            };
            if tapped {
                text.push_str(" tapped");
            }
            if transformed {
                text.push_str(" transformed");
            }
            if let Some(attacked) = attacking {
                text.push_str(if tapped {
                    " and attacking"
                } else {
                    " attacking"
                });
                if let Some(player) = attacked {
                    text.push_str(&format!(" {}", player_description(triggering, player)));
                }
            }
            if takes && under.is_none() {
                text.push_str(" under your control");
            }
            for (index, entry) in with_counters.iter().enumerate() {
                text.push_str(if index == 0 { " with " } else { " and " });
                let kind = counter_description(entry.kind);
                if entry.count == EffectValue::Fixed(1) {
                    text.push_str(&format!("a {kind} counter"));
                } else {
                    text.push_str(&format!(
                        "{} {kind} counters",
                        value_description(triggering, &entry.count)
                    ));
                }
                if let Some(predicate) = &entry.if_entering {
                    text.push_str(&format!(
                        " if it is {}",
                        predicate_description(predicate, "permanent")
                    ));
                }
                if index + 1 == with_counters.len() {
                    text.push_str(" on it");
                }
            }
            match under {
                None => {}
                Some(EntersUnder::Owner) if returns_itself => {}
                Some(EntersUnder::Owner) => text.push_str(" under its owner's control"),
                Some(EntersUnder::Player(player)) => text.push_str(&format!(
                    " under the control of {}",
                    player_description(triggering, player)
                )),
            }
            text
        }
        ZoneType::Exile => {
            let mut text = format!("Exile {what}");
            match linked {
                Some(LinkedExile::WithSource) => text.push_str(" with this"),
                Some(LinkedExile::Champion) => text.push_str(" with this (champion)"),
                Some(LinkedExile::UntilSourceLeaves) => {
                    text.push_str(" until this leaves the battlefield")
                }
                Some(LinkedExile::UntilOpponentBecomesMonarch) => {
                    text.push_str(" until an opponent becomes the monarch")
                }
                None => {}
            }
            text
        }
        ZoneType::Library => format!("Shuffle {what} into its owner's library"),
        ZoneType::Graveyard => format!("Put {what} into its owner's graveyard"),
        ZoneType::Stack | ZoneType::Command => format!("Put {what} into {}", zone_phrase(to)),
    }
}

pub(crate) fn describe_value(value: &EffectValue) -> String {
    value_description(TriggerText::symbolic("permanent"), value)
}

fn value_description(triggering: TriggerText, value: &EffectValue) -> String {
    match value {
        EffectValue::SharedCardTypesWithExiledWithSource => {
            "the number of card types it shares with cards exiled with this".into()
        }
        EffectValue::MostPermanentsSharingName(predicate) => format!(
            "the greatest number of {} you control with the same name",
            predicate_description(predicate, "permanents"),
        ),
        EffectValue::DistinctPermanentNames(predicate) => format!(
            "the number of differently named {} you control",
            predicate_description(predicate, "permanents"),
        ),
        EffectValue::PermanentsEnteredThisTurn {
            predicate,
            another,
            except_triggering,
        } => format!(
            "the number of {}{} that entered the battlefield under your control this turn",
            if *another || *except_triggering {
                "other "
            } else {
                ""
            },
            predicate_description(predicate, "permanents"),
        ),
        EffectValue::AttackedThisTurn(predicate) => format!(
            "the number of {} you attacked with this turn",
            predicate_description(predicate, "creatures"),
        ),
        EffectValue::AttackedThisTurnBy { predicate, who } => format!(
            "the number of {} {} this turn",
            predicate_description(predicate, "creatures"),
            match who {
                Actor::You => "you attacked with",
                Actor::Opponent => "an opponent attacked with",
                Actor::AnyPlayer => "that attacked",
            },
        ),
        EffectValue::DamageSourcesThisTurn { who } => format!(
            "the number of sources controlled by {} that dealt damage this turn",
            player_description(triggering, who)
        ),
        EffectValue::SpellsCastThisTurn {
            who,
            predicate,
            another,
        } => format!(
            "the number of {}{}{} cast this turn",
            if *another { "other " } else { "" },
            predicate_description(predicate, "spells"),
            match who {
                PlayerSelector::You => " you".to_string(),
                PlayerSelector::EachOpponent => " your opponents".to_string(),
                PlayerSelector::EachPlayer => String::new(),
                who => format!(" {}", player_description(triggering, who)),
            }
        ),
        EffectValue::CreaturesDiedThisTurn { predicate, who } => format!(
            "the number of {} {} died this turn",
            predicate_description(predicate, "creatures"),
            match who {
                Actor::You => "you controlled that",
                Actor::Opponent => "an opponent controlled that",
                Actor::AnyPlayer => "that",
            },
        ),
        EffectValue::TimesAdditionalCostPaid(kind) => {
            format!(
                "the number of times {} was paid",
                additional_cost_name(*kind)
            )
        }
        EffectValue::TimesKicked => "the number of times it was kicked".into(),
        EffectValue::TimesPaid => "the number of times it was paid".into(),
        EffectValue::ChosenNumber => "the chosen number".into(),
        EffectValue::GraveyardsAtLeast { cards } => {
            format!("the number of graveyards with {cards} or more cards in them")
        }
        EffectValue::Devotion { who, colors } => {
            let whose = match who {
                PlayerSelector::You => "your".to_string(),
                _ => format!("{}'s", player_description(triggering, who)),
            };
            let colors = colors
                .iter()
                .map(|color| color_word(*color))
                .collect::<Vec<_>>()
                .join(" and ");
            format!("{whose} devotion to {colors}")
        }
        EffectValue::Fixed(value) => value.to_string(),
        EffectValue::Arithmetic { op, left, right } => {
            let operand = |value: &EffectValue| {
                let text = value_description(triggering, value);
                if matches!(value, EffectValue::Arithmetic { .. }) {
                    format!("({text})")
                } else {
                    text
                }
            };
            let l = operand(left);
            let r = operand(right);
            match op {
                ArithmeticOp::Add => format!("{l} plus {r}"),
                ArithmeticOp::Rem => format!("the remainder of {l} divided by {r}"),
                ArithmeticOp::Sub if **left == EffectValue::Fixed(0) => format!("minus {r}"),
                ArithmeticOp::Sub => format!("{l} minus {r}"),
                ArithmeticOp::Mul => format!("{l} times {r}"),
                ArithmeticOp::Pow => format!("{l} to the power of {r}"),
                ArithmeticOp::DivDown if **right == EffectValue::Fixed(2) => {
                    format!("half of {l}, rounded down")
                }
                ArithmeticOp::DivUp if **right == EffectValue::Fixed(2) => {
                    format!("half of {l}, rounded up")
                }
                ArithmeticOp::DivDown => format!("{l} divided by {r}, rounded down"),
                ArithmeticOp::DivUp => format!("{l} divided by {r}, rounded up"),
                ArithmeticOp::Min => format!("{l}, to a maximum of {r}"),
                ArithmeticOp::Max => format!("{l}, to a minimum of {r}"),
            }
        }
        EffectValue::Player {
            who,
            quantity,
            aggregate,
        } => {
            let text = player_value_description(triggering, who, *quantity);
            match aggregate {
                Aggregate::Max => format!("the greatest of {text}"),
                _ => text,
            }
        }
        EffectValue::X => match triggering.x {
            Some((label, x)) => format!("{label} ({x})"),
            None => "the announced value of X".into(),
        },
        EffectValue::Property {
            of,
            property,
            aggregate,
        } => {
            let objects = describe_selector(triggering, of, true);
            if let (ObjectProperty::Keywords(Some(listed)), Aggregate::Distinct) =
                (property, aggregate)
            {
                return format!(
                    "the number of abilities from among {} found among {objects}",
                    keywords_description(listed),
                );
            }
            let noun = match property {
                ObjectProperty::Power => "power".into(),
                ObjectProperty::BasePower => "base power".into(),
                ObjectProperty::Toughness => "toughness".into(),
                ObjectProperty::ManaValue => "mana value".into(),
                ObjectProperty::AnnouncedX => "announced X".into(),
                ObjectProperty::UnlockedDoors => "number of unlocked doors".into(),
                ObjectProperty::DamageDealtThisTurn => "damage dealt to it this turn".into(),
                ObjectProperty::CrewersThisTurn => {
                    "number of creatures that crewed it this turn".into()
                }
                ObjectProperty::ManaSpent => "mana spent to cast".into(),
                ObjectProperty::ColorsSpent => "colors of mana spent to cast".into(),
                ObjectProperty::ManaSymbols(color) => {
                    format!(
                        "number of {} mana symbols in the mana cost",
                        color_word(*color)
                    )
                }
                ObjectProperty::Keywords(_) => "keywords".into(),
                ObjectProperty::Colors => "colors".into(),
                ObjectProperty::ColorCombination => "color combinations".into(),
                ObjectProperty::BasicLandTypes => "basic land types".into(),
                ObjectProperty::Subtypes(category) => format!("{} types", subtype_word(*category)),
                ObjectProperty::Counters(kind) => {
                    format!("number of {} counters", counter_description(*kind))
                }
                ObjectProperty::TotalCounters => "number of counters".into(),
                ObjectProperty::CounterKinds => "kinds of counters".into(),
                ObjectProperty::CardTypes => "card types".into(),
                ObjectProperty::PermanentTypes => "permanent types".into(),
            };
            let is_set = matches!(
                property,
                ObjectProperty::Colors
                    | ObjectProperty::BasicLandTypes
                    | ObjectProperty::CardTypes
                    | ObjectProperty::PermanentTypes
                    | ObjectProperty::Keywords(_)
                    | ObjectProperty::Subtypes(_)
                    | ObjectProperty::CounterKinds
            );
            let count = if is_set { "number of " } else { "" };
            match aggregate {
                Aggregate::Distinct => {
                    let property = match property {
                        ObjectProperty::Colors => "colors".into(),
                        ObjectProperty::ManaValue => "different mana values".into(),
                        ObjectProperty::ColorCombination => "different color combinations".into(),
                        _ if is_set => format!("different {noun}"),
                        _ => format!("different {noun} values"),
                    };
                    format!("the number of {property} among {objects}")
                }
                Aggregate::MostCommon => {
                    let common = match property {
                        ObjectProperty::Colors => "a color".into(),
                        ObjectProperty::BasicLandTypes => "a basic land type".into(),
                        ObjectProperty::CardTypes => "a card type".into(),
                        ObjectProperty::Subtypes(category) => {
                            format!("the same {} type", subtype_word(*category))
                        }
                        ObjectProperty::Keywords(_) => "a keyword".into(),
                        _ => format!("the same {noun}"),
                    };
                    format!("the largest number of {objects} sharing {common}")
                }
                Aggregate::Max => format!("the greatest {count}{noun} of {objects}"),
                Aggregate::Min => format!("the least {count}{noun} among {objects}"),
                Aggregate::Sum if *property == ObjectProperty::ManaSpent => {
                    format!("the mana spent to cast {objects}")
                }
                Aggregate::Sum if *property == ObjectProperty::ColorsSpent => {
                    format!("the number of colors of mana spent to cast {objects}")
                }
                // "this permanent's power": power and toughness belong to one
                // creature, so the single-object reads take a possessive.
                Aggregate::Sum
                    if matches!(property, ObjectProperty::Power | ObjectProperty::Toughness)
                        && matches!(
                            of.as_ref(),
                            ObjectSelector::This
                                | ObjectSelector::Target(_)
                                | ObjectSelector::Triggering
                                | ObjectSelector::Attached
                        ) =>
                {
                    let owner = match of.as_ref() {
                        ObjectSelector::This => "this permanent".into(),
                        ObjectSelector::Triggering => "that creature".into(),
                        _ => objects,
                    };
                    format!("{owner}'s {noun}")
                }
                Aggregate::Sum
                    if matches!(
                        of.as_ref(),
                        ObjectSelector::This
                            | ObjectSelector::Affected
                            | ObjectSelector::Target(_)
                            | ObjectSelector::Triggering
                            | ObjectSelector::Attached
                    ) =>
                {
                    format!("the {count}{noun} of {objects}")
                }
                Aggregate::Sum => format!("the total {count}{noun} of {objects}"),
            }
        }
        EffectValue::Objects { of, in_zone } => {
            let (base, predicate) = match of.as_ref() {
                ObjectSelector::Matching { of, predicate, .. } => (of.as_ref(), Some(predicate)),
                selector => (selector, None),
            };
            if matches!(base, ObjectSelector::Moved)
                || matches!(base, ObjectSelector::CardsThisWay) && in_zone.is_some()
            {
                let noun = if in_zone.is_some() {
                    "cards"
                } else {
                    "objects"
                };
                let objects = predicate.map_or_else(
                    || noun.into(),
                    |predicate| predicate_description(predicate, "cards"),
                );
                return match in_zone {
                    None => format!("the number of {objects} moved this way"),
                    Some(zone) => format!(
                        "the number of {objects} put into {} this way",
                        zone_phrase(*zone)
                    ),
                };
            }
            let objects = describe_selector(triggering, of, true);
            match in_zone {
                Some(zone) => format!("the number of {objects} now in {}", zone_phrase(*zone)),
                None => format!("the number of {objects}"),
            }
        }
        EffectValue::CardsDrawnThisWay => "the number of cards drawn this way".into(),
        EffectValue::CardsRevealedThisWay => "the number of cards revealed this way".into(),
        EffectValue::CountersRemovedThisWay => "the number of counters removed this way".into(),
        EffectValue::SurveilledOnTop => {
            "the number of cards put back on top of your library".into()
        }
        EffectValue::CountersMovedThisWay => "the number of counters moved this way".into(),
        EffectValue::CoinsHeads => "the number of coins that came up heads".into(),
        EffectValue::DieResult => "the result".into(),
        EffectValue::CounteredThisWay => {
            "the number of spells and abilities countered this way".into()
        }
        EffectValue::ExcessDamage => "the excess damage dealt this way".into(),
        EffectValue::DamageDealtThisWay => "the damage dealt this way".into(),
        EffectValue::TriggeringAmount if triggering.amount > 0 => {
            format!("that many ({})", triggering.amount)
        }
        EffectValue::TriggeringAmount if triggering.amount_counted => "that many".into(),
        EffectValue::TriggeringAmount => {
            "the amount of the triggering event (damage dealt or life lost)".into()
        }
        EffectValue::TriggeringSpellModes => "the number of modes chosen for the spell".into(),
        EffectValue::LifeLostThisWay => "the life lost this way".into(),
        EffectValue::ManaSpentToCast { color, from } => {
            let mana =
                color.map_or_else(|| "mana".into(), |color| format!("{{{}}}", color.symbol()));
            let source = from.as_ref().map_or_else(String::new, |predicate| {
                format!(" from a {}", predicate_description(predicate, "permanent"))
            });
            format!("the amount of {mana}{source} spent to cast it")
        }
        EffectValue::ColorsSpentToCast => "the number of colors of mana spent to cast it".into(),
        EffectValue::StationAmount => "the tapped creature’s contribution to station".into(),
        EffectValue::SpellsCastBeforeTriggering { who, spells } => format!(
            "the number of {}{} cast before the triggering spell this turn",
            predicate_description(spells, "spells"),
            match who {
                Actor::You => " you",
                Actor::Opponent => " your opponents",
                Actor::AnyPlayer => "",
            }
        ),
        EffectValue::TurnHistory {
            who,
            count,
            turn,
            aggregate,
        } => turn_history_description(triggering, who, *count, *turn, *aggregate),
        EffectValue::DamageDealtThisTurn { who, kind, color } => {
            let kind = match kind {
                DamageKind::Any => "",
                DamageKind::Combat => "combat ",
                DamageKind::Noncombat => "noncombat ",
            };
            format!(
                "the {kind}damage dealt this turn by {} sources controlled by {}",
                color_word(*color),
                player_description(triggering, who)
            )
        }
        EffectValue::TargetDivision => "the divided amount".into(),
    }
}

fn history_turn_text(turn: HistoryTurn) -> &'static str {
    match turn {
        HistoryTurn::ThisTurn => "this turn",
        HistoryTurn::LastTurn => "last turn",
    }
}

fn turn_history_description(
    triggering: TriggerText,
    who: &PlayerSelector,
    count: TurnCount,
    turn: HistoryTurn,
    aggregate: Aggregate,
) -> String {
    let when = history_turn_text(turn);
    let player = player_description(triggering, who);
    let prefix = match aggregate {
        Aggregate::Sum => "",
        Aggregate::Max => "the greatest count for one of ",
        Aggregate::Min => "the least count for one of ",
        Aggregate::MostCommon => "the most common count for ",
        Aggregate::Distinct => "the distinct counts for ",
    };
    let by_player = |quantity| format!("{quantity} {when} by {prefix}{player}");
    let this_turn_sum = turn == HistoryTurn::ThisTurn && aggregate == Aggregate::Sum;
    match count {
        TurnCount::SpellsCast => match (who, aggregate) {
            (PlayerSelector::You, Aggregate::Sum) => {
                format!("the number of spells you've cast {when}")
            }
            (PlayerSelector::EachPlayer, Aggregate::Sum) => {
                format!("the number of spells cast {when}")
            }
            (PlayerSelector::EachPlayer, Aggregate::Max) => {
                format!("the most spells one player cast {when}")
            }
            (_, Aggregate::Sum) => format!("the number of spells cast by {player} {when}"),
            (_, Aggregate::Max) => format!("the most spells cast by any of {player} {when}"),
            (_, Aggregate::Min) => format!("the fewest spells cast by any of {player} {when}"),
            (_, Aggregate::MostCommon) => format!(
                "the number of players with the most common spell count among {player} {when}"
            ),
            (_, Aggregate::Distinct) => {
                format!("the number of distinct spell counts for {player} {when}")
            }
        },
        TurnCount::SpellsCastFromHand => {
            format!("the number of spells cast from hand by {player} {when}")
        }
        TurnCount::CreaturesDied if this_turn_sum && *who == PlayerSelector::EachPlayer => {
            "the number of creatures that died this turn".into()
        }
        TurnCount::CreaturesDied => format!(
            "the number of creatures that died under the control of {prefix}{player} {when}"
        ),
        TurnCount::NontokenCreaturesDied if this_turn_sum && *who == PlayerSelector::EachPlayer => {
            "the number of nontoken creatures that died this turn".into()
        }
        TurnCount::NontokenCreaturesDied => format!(
            "the number of nontoken creatures that died under the control of {prefix}{player} {when}"
        ),
        TurnCount::CardsFromLibraryToGraveyard => format!(
            "the number of cards put into the graveyard from the library of {prefix}{player} {when}"
        ),
        TurnCount::CardsDrawn if *who == PlayerSelector::You && aggregate == Aggregate::Sum => {
            format!("the number of cards you drew {when}")
        }
        TurnCount::PermanentsSacrificed if this_turn_sum && *who == PlayerSelector::You => {
            "the number of permanents you have sacrificed this turn".into()
        }
        TurnCount::LifeGained => by_player("life gained"),
        TurnCount::LifeLost => by_player("life lost"),
        TurnCount::DamageTaken => format!("damage dealt {when} to {prefix}{player}"),
        TurnCount::CombatDamageTaken => format!("combat damage dealt {when} to {prefix}{player}"),
        TurnCount::NoncombatDamageTaken => {
            format!("noncombat damage dealt {when} to {prefix}{player}")
        }
        TurnCount::LoyaltyActivations => by_player("loyalty abilities activated"),
        TurnCount::EquipActivations => by_player("equip abilities activated"),
        TurnCount::PlaysOutsideHand => {
            by_player("lands played and spells cast from anywhere other than a hand")
        }
        TurnCount::PlaysFromExile => by_player("lands played and spells cast from exile"),
        TurnCount::TokensCreated => by_player("the number of tokens created"),
        TurnCount::DilemmasFaced => by_player("the number of dilemmas faced"),
        TurnCount::CreaturesLeft => by_player("the number of creatures that left the battlefield"),
        TurnCount::CreaturesExiled => by_player("the number of creatures exiled from the battlefield"),
        TurnCount::FoodsSacrificed => by_player("the number of Foods sacrificed"),
        TurnCount::ArtifactsSacrificed => by_player("the number of artifacts sacrificed"),
        TurnCount::FaceDownPermanentsEntered => {
            by_player("the number of permanents that entered the battlefield face down")
        }
        TurnCount::PermanentsTurnedFaceUp => by_player("the number of permanents turned face up"),
        TurnCount::ArtifactsDied => {
            by_player("the number of artifacts put into a graveyard from the battlefield")
        }
        TurnCount::CreatureCardsPutIntoGraveyard => {
            by_player("the number of creature cards put into a graveyard from anywhere")
        }
        TurnCount::CrimesCommitted => by_player("the number of crimes committed"),
        TurnCount::AttackedPlayerOrPlaneswalker => {
            by_player("whether a player or planeswalker was attacked")
        }
        TurnCount::Descended => {
            by_player("the number of permanent cards put into a graveyard from anywhere")
        }
        TurnCount::PermanentsReturnedToHand => {
            by_player("the number of permanents returned to hand from the battlefield")
        }
        TurnCount::CardsDiscarded => by_player("the number of cards discarded"),
        TurnCount::CardsLeftGraveyard => by_player("the number of cards that left the graveyard"),
        TurnCount::CardsPutIntoExile => by_player("the number of cards put into exile"),
        TurnCount::PlusOneCountersPutOnCreatures => {
            by_player("the number of +1/+1 counters put on creatures")
        }
        TurnCount::CountersPutOnCreatures => by_player("the number of counters put on creatures"),
        TurnCount::CardsDrawn => by_player("the number of cards drawn"),
        TurnCount::PermanentsSacrificed => by_player("the number of permanents sacrificed"),
    }
}

fn player_value_description(
    triggering: TriggerText,
    who: &PlayerSelector,
    quantity: PlayerQuantity,
) -> String {
    let player = player_description(triggering, who);
    let possessive = || match who {
        PlayerSelector::You => "your".into(),
        _ if player.ends_with('s') => format!("{player}'"),
        _ => format!("{player}'s"),
    };
    match quantity {
        PlayerQuantity::TotalCounters => format!(
            "the number of counters on {}",
            player_description(triggering, who)
        ),
        PlayerQuantity::Count => format!("the number of {player}"),
        PlayerQuantity::PartySize => format!("the number of creatures in {} party", possessive()),
        PlayerQuantity::Counters(kind) => format!(
            "the number of {} counters on {}",
            counter_description(kind),
            player_description(triggering, who)
        ),
        PlayerQuantity::LifeTotal => format!("{} life total", possessive()),
        PlayerQuantity::StartingLife => format!("{} starting life total", possessive()),
        PlayerQuantity::RingTemptations => format!(
            "the number of times the Ring has tempted {}",
            player_description(triggering, who)
        ),
        PlayerQuantity::Speed => format!("{} speed", possessive()),
        PlayerQuantity::CardsInHand => format!("the number of cards in {} hand", possessive()),
        PlayerQuantity::CardsInLibrary => {
            format!("the number of cards in {} library", possessive())
        }
        PlayerQuantity::CardsInGraveyard => {
            format!("the number of cards in {} graveyard", possessive())
        }
        PlayerQuantity::ExtraTurnsBegun => {
            format!("the number of extra turns {player} has begun")
        }
        PlayerQuantity::TurnsTaken => format!("the number of turns {player} has taken"),
    }
}

/// Whether a modal effect only picks which color of one mana to add.
fn any_color_choice(options: &[Vec<Effect>]) -> bool {
    let choices: Option<Vec<Mana>> = options
        .iter()
        .map(|option| match option.as_slice() {
            [Effect::AddMana {
                mana,
                amount: EffectValue::Fixed(1),
                until_end_of_combat: false,
            }] => Some(mana.clone()),
            _ => None,
        })
        .collect();
    choices.is_some_and(|choices| mana_choices_description(&choices) == "any color")
}

pub(crate) fn mana_description(mana: &Mana) -> String {
    let mut text = mana_symbols(mana);
    describe_mana_classes(mana, &mut text);
    text
}

/// Describe the modes of one tap. A shared restriction or rider is stated once.
pub(crate) fn mana_choices_description(choices: &[Mana]) -> String {
    let Some(first) = choices.first() else {
        return "mana".into();
    };
    if choices.len() == 1 {
        if first.total() == 0 {
            return "no mana".into();
        }
        return mana_description(first);
    }
    let uniform = choices.iter().all(|mana| {
        mana.total() == first.total()
            && mana
                .classes()
                .iter()
                .map(|(class, _)| class)
                .eq(first.classes().iter().map(|(class, _)| class))
    });
    if !uniform {
        return choices
            .iter()
            .map(mana_description)
            .collect::<Vec<_>>()
            .join("/");
    }
    let mut text = if first.total() == 1 {
        let symbols: Vec<_> = choices.iter().map(mana_symbols).collect();
        if symbols.len() == 5
            && ["{W}", "{U}", "{B}", "{R}", "{G}"]
                .iter()
                .all(|pip| symbols.iter().any(|s| s == pip))
        {
            "any color".to_string()
        } else {
            symbols.join("/")
        }
    } else {
        format!("{} mana", first.total())
    };
    describe_mana_classes(first, &mut text);
    text
}

fn mana_symbols(mana: &Mana) -> String {
    let restricted = mana.restricted_colors();
    let unrestricted = mana.unrestricted_colors();
    let counts: [usize; 6] =
        std::array::from_fn(|i| usize::from(unrestricted[i]) + usize::from(restricted[i]));
    let mut text = String::with_capacity(counts.iter().sum::<usize>() * 3);
    for (symbol, count) in ["{W}", "{U}", "{B}", "{R}", "{G}", "{C}"]
        .into_iter()
        .zip(counts)
    {
        for _ in 0..count {
            text.push_str(symbol);
        }
    }
    text
}

fn describe_mana_classes(mana: &Mana, text: &mut String) {
    for (class, _) in mana.classes() {
        match class.expiry {
            crate::state::mana::ManaExpiry::Step => {}
            crate::state::mana::ManaExpiry::EndOfCombat => {
                text.push_str(" (expires at end of combat)");
            }
            crate::state::mana::ManaExpiry::EndOfTurn => {
                text.push_str(" (expires at end of turn)");
            }
        }
        if let Some(restriction) = &class.restriction {
            let spend = restriction.describe();
            // An exclusion already limits the mana: "(anything but spells from hand)".
            if matches!(
                restriction,
                crate::state::mana::ManaRestriction::Only(_)
                    | crate::state::mana::ManaRestriction::CannotPayGeneric
            ) {
                text.push_str(&format!(" ({spend} only)"));
            } else {
                text.push_str(&format!(" ({spend})"));
            }
        }
        if let Some(effect) = &class.effect {
            text.push_str(&format!(
                " (spend effect: {})",
                spend_effect_description(effect)
            ));
        }
    }
}

/// What a flash surcharge asks: "pay {2} more", "behold a dragon".
pub(crate) fn flash_surcharge_description(cost: &PaymentCost) -> String {
    match cost {
        PaymentCost::Mana(cost) => format!("pay {} more", cost_description(cost)),
        other => payment_description(other),
    }
}

pub(crate) fn payment_description(cost: &PaymentCost) -> String {
    match cost {
        PaymentCost::Mana(cost) => cost_description(cost),
        PaymentCost::Waterbend { generic, x: 0 } => format!("waterbend {generic}"),
        PaymentCost::Waterbend { .. } => {
            format!("waterbend {}", cost.waterbend_symbols().unwrap_or_default())
        }
        PaymentCost::Forage => "foraging".into(),
        PaymentCost::ExileFromGraveyard { predicate, count } => {
            format!(
                "{count} {} exiled from your graveyard",
                predicate_description(predicate, "card")
            )
        }
        PaymentCost::ExileFromGraveyardSymbols {
            predicate,
            color,
            min_symbols,
        } => format!(
            "any number of {} exiled from your graveyard with {min_symbols} or more {} mana symbols among their mana costs",
            predicate_description(predicate, "cards"),
            color_word(*color)
        ),
        PaymentCost::CollectEvidence(n) | PaymentCost::CollectEvidenceLinked(n) => {
            format!("collect evidence {n}")
        }
        PaymentCost::CollectEvidenceValue(value) => {
            format!("collect evidence equal to {}", describe_value(value))
        }
        PaymentCost::CollectEvidenceX => "collect evidence X".into(),
        PaymentCost::ExileTotalManaValueX { predicate, another } => format!(
            "{} with total mana value X exiled",
            predicate_description(predicate, if *another { "other permanents" } else { "permanents" })
        ),
        PaymentCost::ExileTotalManaValue { predicate, another, total } => format!(
            "{} with total mana value {total} exiled",
            predicate_description(predicate, if *another { "other permanents" } else { "permanents" })
        ),
        PaymentCost::ExileFromGraveyardCardTypes {
            predicate,
            min_types,
        } => format!(
            "any number of {} exiled from your graveyard with {min_types} or more card types among them",
            predicate_description(predicate, "cards"),
        ),
        PaymentCost::Craft { slots, .. } if !slots.is_empty() => format!(
            "craft with {}",
            slots
                .iter()
                .map(|slot| predicate_description(slot, "card"))
                .collect::<Vec<_>>()
                .join(", "),
        ),
        PaymentCost::Craft { predicate, min, .. } => format!(
            "craft with {min} or more {}",
            predicate_description(predicate, "cards"),
        ),
        // Read after "pays" and "You may pay": the amount only.
        PaymentCost::Discard => "a discarded card".into(),
        PaymentCost::DiscardAtRandom => "a card discarded at random".into(),
        PaymentCost::RevealChosen => "the creature type you chose revealed".into(),
        PaymentCost::DiscardHand => "your hand discarded".into(),
        PaymentCost::Reveal(predicate) => {
            format!("Reveal {}", predicate_description(predicate, "card"))
        }
        PaymentCost::ExileFromHand(predicate) => format!(
            "exiling {} from your hand",
            with_indefinite_article(&predicate_description(predicate, "card"))
        ),
        PaymentCost::ExileFromHandManaValueX(predicate) => format!(
            "exiling {} with mana value X from your hand",
            with_indefinite_article(&predicate_description(predicate, "card"))
        ),
        PaymentCost::Unattach(predicate) => format!(
            "unattaching {} from this permanent",
            with_indefinite_article(&predicate_description(predicate, "permanent"))
        ),
        PaymentCost::DiscardMatching(predicate) => {
            format!(
                "discarding {}",
                with_indefinite_article(&predicate_description(predicate, "card"))
            )
        }
        PaymentCost::Life(life) => format!("{life} life"),
        PaymentCost::OpponentGainsLife(life) => format!("an opponent gains {life} life"),
        PaymentCost::ObjectManaCost { of, reduce_generic } => format!(
            "the mana cost of {}, reduced by {{{reduce_generic}}}",
            object_selector_description(of)
        ),
        PaymentCost::GenericMana(value) => format!("{{X}}, where X is {}", describe_value(value)),
        PaymentCost::LifeValue(value) => format!("life equal to {}", describe_value(value)),
        PaymentCost::RemoveCountersValue { kind, count, .. } => {
            format!("{} {} counters", describe_value(count), kind.name())
        }
        PaymentCost::All(parts) | PaymentCost::AnyOf(parts) => parts
            .iter()
            .map(payment_description)
            .collect::<Vec<_>>()
            .join(if matches!(cost, PaymentCost::AnyOf(_)) {
                " or "
            } else {
                ", "
            }),
        PaymentCost::Sacrifice(cost) => format!("{} sacrificed permanents", cost.count),
        PaymentCost::SacrificeX(cost) => format!(
            "X sacrificed {}",
            predicate_description(&cost.predicate, "permanents")
        ),
        PaymentCost::SacrificeManaValueX(cost) => format!(
            "{} with mana value X sacrificed",
            predicate_description(&cost.predicate, "permanent")
        ),
        PaymentCost::SacrificePowerX(cost) => format!(
            "{} with power X or greater sacrificed",
            predicate_description(&cost.predicate, "permanent")
        ),
        PaymentCost::ExileFromGraveyardX { predicate } => format!(
            "X {} exiled from your graveyard",
            predicate_description(predicate, "cards")
        ),
        PaymentCost::DiscardX => "X discarded cards".into(),
        PaymentCost::ReturnToHand(cost) => format!("{} permanents returned to hand", cost.count),
        PaymentCost::RemoveCounters { kind, count, .. } => {
            format!(
                "{count} removed {} counters",
                kind.map(counter_description).unwrap_or("any kind of")
            )
        }
        PaymentCost::RemoveCountersX { kind, .. } => {
            format!("X removed {} counters", counter_description(*kind))
        }
        PaymentCost::Exile { .. } => "an exiled card".into(),
        PaymentCost::Object { what, how } => {
            format!("{} {}", paid_object_verb(*how), paid_object_name(what))
        }
        PaymentCost::Behold {
            predicate,
            count,
            exile,
        } => behold_description(predicate, *count, *exile).to_lowercase(),
        PaymentCost::Blight(count) => format!("blight {count}"),
        PaymentCost::BlightX { max } => format!("blight X, where X can't be greater than {}", describe_value(max)),
        PaymentCost::BeholdChosenType { predicate, count } => format!("choose a creature type and {} of that type", behold_description(predicate, *count, false).to_lowercase()),
        PaymentCost::Choose(clause) => choose_description(clause).to_lowercase(),
        PaymentCost::TapX(cost) => format!(
            "X {}tapped {}",
            if cost.another { "other " } else { "" },
            predicate_description(&cost.predicate, "permanents")
        ),
        PaymentCost::Tap(cost, _) => format!(
            "{} {}tapped permanents",
            cost.count,
            if cost.another { "other " } else { "" }
        ),
        PaymentCost::TapPower { power, .. } => format!("tapped creatures with power {power}"),
        PaymentCost::SacrificePower { power } => {
            format!("sacrificed creatures with total power {power}")
        }
        PaymentCost::AddCounters { kind, count } => {
            format!("{count} added {} counters", counter_description(*kind))
        }
        PaymentCost::Loyalty(cost) => format!("loyalty {cost}"),
        PaymentCost::GetCounters { kind, count } => {
            format!("getting {count} {} counters", counter_description(*kind))
        }
    }
}

/// "a creature", "another creature", "2 other creatures".
fn counted_description(count: usize, another: bool, predicate: &CardPredicate) -> String {
    match (count, another) {
        (1, false) => with_indefinite_article(&predicate_description(predicate, "permanent")),
        (1, true) => format!("another {}", predicate_description(predicate, "permanent")),
        (_, false) => format!("{count} {}", predicate_description(predicate, "permanents")),
        (_, true) => format!(
            "{count} other {}",
            predicate_description(predicate, "permanents")
        ),
    }
}

/// "a +1/+1 counter", "3 charge counters".
pub(crate) fn counters_description(count: u16, kind: Option<CounterKind>) -> String {
    let kind = kind
        .map(|kind| format!("{} ", counter_description(kind)))
        .unwrap_or_default();
    match count {
        1 => with_indefinite_article(&format!("{kind}counter")),
        _ => format!("{count} {kind}counters"),
    }
}

/// The one object a cost takes from a selector's candidates: "a creature you
/// control", never the "each" an effect over the same selector would read.
fn one_paid_object(triggering: TriggerText, what: &ObjectSelector) -> String {
    let text = selector_description(triggering, what);
    match text.strip_prefix("each ") {
        Some(rest) if rest.starts_with("other ") => format!("an{rest}"),
        Some(rest) => with_indefinite_article(rest),
        None => text,
    }
}

/// A cost as printed before an ability's colon or after "Ward—" (CR 118,
/// 602.1a): "{T}", "Pay 2 life", "Sacrifice another creature".
/// [`payment_description`] is the noun phrase read after "pays".
pub(crate) fn printed_cost_description(cost: &PaymentCost) -> String {
    let triggering = TriggerText::symbolic("permanent");
    let attached = |attached: bool| if attached { " attached to this" } else { "" };
    let other = |another: bool| if another { "other " } else { "" };
    let card = |predicate: &CardPredicate| {
        with_indefinite_article(&predicate_description(predicate, "card"))
    };
    match cost {
        PaymentCost::Mana(cost) => cost_description(cost),
        PaymentCost::Waterbend { .. } => {
            format!("Waterbend {}", cost.waterbend_symbols().unwrap_or_default())
        }
        PaymentCost::Life(life) => format!("Pay {life} life"),
        PaymentCost::OpponentGainsLife(life) => format!("An opponent gains {life} life"),
        PaymentCost::GetCounters { kind, count } => {
            format!("Get {}", counters_description(*count, Some(*kind)))
        }
        PaymentCost::GenericMana(_) | PaymentCost::ObjectManaCost { .. } => format!("Pay {}", payment_description(cost)),
        PaymentCost::RemoveCountersValue { from, kind, count } if from.is_you() => {
            format!("Pay {} {} counters", describe_value(count), kind.name())
        }
        PaymentCost::RemoveCountersValue { kind, count, .. } => {
            format!("Remove {} {} counters", describe_value(count), kind.name())
        }
        PaymentCost::LifeValue(value) => {
            format!("Pay life equal to {}", describe_value(value))
        }
        PaymentCost::Discard => "Discard a card".into(),
        PaymentCost::DiscardMatching(predicate) => format!("Discard {}", card(predicate)),
        PaymentCost::DiscardAtRandom => "Discard a card at random".into(),
        PaymentCost::RevealChosen => "Reveal the creature type you chose".into(),
        PaymentCost::DiscardHand => "Discard your hand".into(),
        PaymentCost::Reveal(predicate) => format!("Reveal {} from your hand", card(predicate)),
        PaymentCost::ExileFromHand(predicate) => {
            format!("Exile {} from your hand", card(predicate))
        }
        PaymentCost::ExileFromHandManaValueX(predicate) => {
            format!("Exile {} with mana value X from your hand", card(predicate))
        }
        PaymentCost::Unattach(predicate) => {
            format!("Unattach {} from this permanent", card(predicate))
        }
        PaymentCost::Forage => "Forage".into(),
        PaymentCost::All(parts) | PaymentCost::AnyOf(parts) => parts
            .iter()
            .map(printed_cost_description)
            .collect::<Vec<_>>()
            .join(if matches!(cost, PaymentCost::AnyOf(_)) {
                " or "
            } else {
                ", "
            }),
        PaymentCost::Sacrifice(cost) => format!(
            "Sacrifice {}{}{}",
            counted_description(cost.count, cost.another, &cost.predicate),
            attached(cost.attached_to_source),
            if cost.distinct_names { " with different names" } else { "" }
        ),
        PaymentCost::SacrificeX(cost) => format!(
            "Sacrifice X {}{}{}",
            other(cost.another),
            predicate_description(&cost.predicate, "permanents"),
            attached(cost.attached_to_source)
        ),
        PaymentCost::SacrificeManaValueX(cost) => format!(
            "Sacrifice {}{} with mana value X{}",
            if cost.another { "another " } else { "a " },
            predicate_description(&cost.predicate, "permanent"),
            attached(cost.attached_to_source)
        ),
        PaymentCost::SacrificePowerX(cost) => format!(
            "Sacrifice {}{} with power X or greater{}",
            if cost.another { "another " } else { "a " },
            predicate_description(&cost.predicate, "permanent"),
            attached(cost.attached_to_source)
        ),
        PaymentCost::ReturnToHand(cost) => format!(
            "Return {}{} you control to {} hand",
            counted_description(cost.count, cost.another, &cost.predicate),
            attached(cost.attached_to_source),
            if cost.count == 1 {
                "its owner's"
            } else {
                "their owners'"
            }
        ),
        PaymentCost::RemoveCounters { from, kind: Some(kind), count } if from.is_you() => format!("Pay {}", counters_description(*count, Some(*kind))),
        PaymentCost::RemoveCounters { from, kind, count } => format!(
            "Remove {} from {}",
            counters_description(*count, *kind),
            match from {
                // Several counters may come from several objects.
                ObjectSelector::Each { .. } if *count > 1 => {
                    format!("among {}", describe_selector(triggering, from, true))
                }
                _ => one_paid_object(triggering, from),
            }
        ),
        PaymentCost::RemoveCountersX { from, kind } if from.is_you() => {
            format!("Pay X {} counters", counter_description(*kind))
        }
        PaymentCost::RemoveCountersX { kind, .. } => format!(
            "Remove any number of {} counters from this",
            counter_description(*kind)
        ),
        PaymentCost::AddCounters { kind, count } => {
            format!("Put {} on this", counters_description(*count, Some(*kind)))
        }
        PaymentCost::Exile { what, .. } => {
            format!("Exile {}", one_paid_object(triggering, what))
        }
        PaymentCost::ExileFromGraveyard { predicate, count } => match count {
            1 => format!("Exile {} from your graveyard", card(predicate)),
            _ => format!(
                "Exile {count} {} from your graveyard",
                predicate_description(predicate, "cards")
            ),
        },
        PaymentCost::DiscardX => "Discard X cards".into(),
        PaymentCost::ExileFromGraveyardX { predicate } => format!(
            "Exile X {} from your graveyard",
            predicate_description(predicate, "cards")
        ),
        PaymentCost::ExileFromGraveyardSymbols {
            predicate,
            color,
            min_symbols,
        } => format!(
            "Exile any number of {} from your graveyard with {min_symbols} or more {} mana symbols among their mana costs",
            predicate_description(predicate, "cards"),
            color_word(*color)
        ),
        PaymentCost::CollectEvidence(n) | PaymentCost::CollectEvidenceLinked(n) => {
            format!("collect evidence {n}")
        }
        PaymentCost::CollectEvidenceValue(value) => {
            format!("collect evidence equal to {}", describe_value(value))
        }
        PaymentCost::CollectEvidenceX => "collect evidence X".into(),
        PaymentCost::ExileTotalManaValueX { predicate, another } => format!(
            "Exile one or more {} you control with total mana value X",
            predicate_description(predicate, if *another { "other permanents" } else { "permanents" })
        ),
        PaymentCost::ExileTotalManaValue { predicate, another, total } => format!(
            "Exile one or more {} you control with total mana value {total}",
            predicate_description(predicate, if *another { "other permanents" } else { "permanents" })
        ),
        PaymentCost::ExileFromGraveyardCardTypes {
            predicate,
            min_types,
        } => format!(
            "Exile any number of {} from your graveyard with {min_types} or more card types among them",
            predicate_description(predicate, "cards"),
        ),
        PaymentCost::Craft { .. } => capitalized(payment_description(cost)),
        PaymentCost::Behold {
            predicate,
            count,
            exile,
        } => behold_description(predicate, *count, *exile),
        PaymentCost::Blight(count) => format!("Blight {count}"),
        PaymentCost::BlightX { max } => format!(
            "Blight X, where X can't be greater than {}",
            describe_value(max)
        ),
        PaymentCost::BeholdChosenType { predicate, count } => {
            let beheld = behold_description(predicate, *count, false);
            format!(
                "Choose a creature type and {} of that type",
                beheld.replacen("Behold", "behold", 1)
            )
        }
        PaymentCost::Choose(clause) => choose_description(clause),
        PaymentCost::TapX(cost) => format!(
            "Tap X {}untapped {} you control",
            other(cost.another),
            predicate_description(&cost.predicate, "permanents")
        ),
        PaymentCost::Tap(cost, _) => match cost.count {
            1 => format!(
                "Tap {} untapped {} you control",
                if cost.another { "another" } else { "an" },
                predicate_description(&cost.predicate, "permanent")
            ),
            count => format!(
                "Tap {count} {}untapped {} you control",
                other(cost.another),
                predicate_description(&cost.predicate, "permanents")
            ),
        },
        PaymentCost::TapPower { power, .. } => {
            format!("Tap creatures with total power {power} or greater")
        }
        PaymentCost::SacrificePower { power } => {
            format!("Sacrifice any number of creatures you control with total power {power} or greater")
        }
        PaymentCost::Loyalty(cost) => cost.to_string(),
        PaymentCost::Object { what, how } => match (what, how) {
            (ObjectSelector::This, How::Tapped) => "{T}".into(),
            (_, How::Returned) => {
                format!("Return {} to its owner's hand", paid_object_name(what))
            }
            _ => format!("{} {}", paid_object_verb(*how), paid_object_name(what)),
        },
    }
}

/// "Choose a creature you control or a warped creature card you own in exile".
pub(crate) fn choose_description(clause: &ObjectClause) -> String {
    let choices = clause
        .branches()
        .flat_map(|branch| {
            ObjectClause::BATCH_ZONES
                .into_iter()
                .filter(|&zone| branch.branch_admits_zone(zone))
                .map(move |zone| {
                    if zone == ZoneType::Battlefield {
                        let noun = predicate_description(&branch.predicate, "permanent");
                        return format!(
                            "{}{}",
                            with_indefinite_article(&noun),
                            whose_description(branch.whose, false)
                        );
                    }
                    let noun = predicate_description(&branch.predicate, "card");
                    let owner = if branch.whose.owned_by == Actor::You {
                        " you own"
                    } else {
                        ""
                    };
                    let zone = zone_word(zone);
                    format!("{}{owner} in {zone}", with_indefinite_article(&noun))
                })
        })
        .collect::<Vec<_>>()
        .join(" or ");
    format!("Choose {choices}")
}

/// The imperative for paying with a named object ("Sacrifice this").
pub(crate) fn paid_object_verb(how: How) -> &'static str {
    match how {
        How::Tapped => "Tap",
        How::Sacrificed => "Sacrifice",
        How::Exiled => "Exile",
        How::Discarded => "Discard",
        How::Returned => "Return to hand",
        How::Beheld => "Behold",
        How::Revealed => "Reveal",
        How::Chosen => "Choose",
        How::Blighted => "Blight",
        How::Exerted => "Exert",
        How::Unattached => "Unattach",
        How::LibraryBottom => "Put on the bottom of your library",
        How::CounterRemoved(_) => "Remove a counter from",
    }
}

/// The object a `PaymentCost::Object` names.
pub(crate) fn paid_object_name(what: &ObjectSelector) -> &'static str {
    match what {
        ObjectSelector::Grantor => "the granting permanent",
        _ => "this",
    }
}

pub(crate) fn cost_description(cost: &ManaCost) -> String {
    let mut text = "{X}".repeat(usize::from(cost.x));
    let generic = cost.generic_requirement();
    if generic > 0 {
        text.push_str(&format!("{{{generic}}}"));
    }
    for (i, symbol) in ["W", "U", "B", "R", "G", "C"].into_iter().enumerate() {
        for _ in 0..cost.cost[i] {
            text.push_str(&format!("{{{symbol}}}"));
        }
    }
    for [a, b] in &cost.hybrid {
        text.push_str(&format!("{{{}/{}}}", a.symbol(), b.symbol()));
    }
    for color in cost.monocolored_hybrid() {
        text.push_str(&format!("{{2/{}}}", color.symbol()));
    }
    text.push_str(&"{Any}".repeat(usize::from(cost.any_mana)));
    append_phyrexian_symbols(&mut text, cost.phyrexian, cost.phyrexian_any);
    if text.is_empty() {
        text.push_str("{0}");
    }
    text
}

pub(crate) fn append_phyrexian_symbols(text: &mut String, counts: [u8; 5], any: u8) {
    for (color, count) in Color::COLORS.into_iter().zip(counts) {
        for _ in 0..count {
            text.push_str(&format!("{{{}/P}}", color.symbol()));
        }
    }
    for _ in 0..any {
        text.push_str("{P}");
    }
}

/// The effect recorded for a unit of mana when it is spent (CR 106.6).
pub(crate) fn spend_effect_description(effect: &SpendEffect) -> String {
    match effect {
        SpendEffect::CreatureEntersWithPlusOneCounter { without_subtype } => {
            format!("a +1/+1 counter on a non-{without_subtype} creature spell it casts")
        }
        SpendEffect::SpellGainsKeyword { spell, keyword } => format!(
            "{} until end of turn on {} it casts",
            keyword.printed(),
            predicate_description(spell, "spell").trim()
        ),
        SpendEffect::SpellCantBeCountered => "the spell can't be countered".into(),
        SpendEffect::CopySpell { spell } => format!(
            "a copy of {} it casts on the stack",
            predicate_description(spell, "spell").trim()
        ),
    }
}

pub(crate) fn keywords_description(k: &Keywords) -> String {
    k.iter()
        .map(Keyword::printed)
        .collect::<Vec<_>>()
        .join(", ")
}

/// Effect text outside a trigger, where the triggering object (if any) is a
/// permanent.
pub(crate) fn effects_description(effects: &[Effect]) -> String {
    effects_description_in(TriggerText::symbolic("permanent"), effects)
}

/// [`effects_description`] for instructions cut out of a program whose
/// targeting clause, declared outside them, chose `target`.
pub(crate) fn effects_description_for(target: Option<&TargetSpec>, effects: &[Effect]) -> String {
    let triggering = TriggerText {
        active_target: target,
        ..TriggerText::symbolic("permanent")
    };
    effects_description_in(triggering, effects)
}

/// Effect text whose `ObjectSelector::Triggering` reads "that [triggering]"
/// (see [`triggering_noun`]).
fn effects_description_in(triggering: TriggerText, effects: &[Effect]) -> String {
    let mut triggering = with_target_clauses(triggering, effects);
    let mut parts = Vec::new();
    let mut remaining = effects;
    while let Some((first, rest)) = remaining.split_first() {
        if let (
            Effect::If { .. },
            [Effect::PutCounters {
                amount,
                kind: CounterKind::Loyalty,
                ..
            }, tail @ ..],
        ) = (first, rest)
        {
            if remaining[..2] == Effect::empower_jace(amount.clone()) {
                parts.push(format!(
                    "Empower Jace {}",
                    value_description(triggering, amount)
                ));
                remaining = tail;
                continue;
            }
        }
        parts.extend(effect_description(triggering, first));
        // Moved survives until another instruction replaces the resolution frame's binding.
        match first {
            Effect::Move { what, .. }
            | Effect::Sacrifice { what, .. }
            | Effect::GainControl { what, .. }
            | Effect::Attach {
                attachment: what, ..
            } => {
                triggering.moved_plural = plural_objects(triggering, what);
            }
            Effect::RevealHandDiscardChosen { .. } => triggering.moved_plural = false,
            _ => {}
        }
        remaining = rest;
    }
    if parts.is_empty() {
        "Do nothing".into()
    } else {
        parts.join(". ")
    }
}

/// A list that declares target clauses numbers them in order; nested lists
/// keep the enclosing numbering. A list that declares no target of its own
/// reads the enclosing one.
fn with_target_clauses<'a>(triggering: TriggerText<'a>, effects: &'a [Effect]) -> TriggerText<'a> {
    let mut clauses = effects.iter().filter_map(|effect| match effect {
        Effect::TargetClause { requirement, .. } => Some(requirement),
        _ => None,
    });
    let Some(first) = clauses.next() else {
        return TriggerText {
            active_target: effects
                .iter()
                .find_map(Effect::declared_target)
                .or(triggering.active_target),
            ..triggering
        };
    };
    let active_target = Some(&first.spec);
    let multi_player_clauses = std::iter::once(first)
        .chain(clauses)
        .take(64)
        .enumerate()
        .filter(|(_, requirement)| {
            requirement.spec.players.is_some() && (requirement.max > 1 || requirement.max_x)
        })
        .fold(0, |mask, (index, _)| mask | 1 << index);
    TriggerText {
        multi_player_clauses,
        active_target,
        ..triggering
    }
}

/// "Create {quantity} [tapped] {noun}[s][ tapped and attacking]": one
/// wording for every count form, so an entry condition (CR 111.2, 508.4)
/// is never dropped from a variable count or a single-token mode.
pub(crate) fn token_creation_description(
    quantity: &str,
    plural: bool,
    token: &str,
    tapped: bool,
    tapped_and_attacking: bool,
) -> String {
    format!(
        "Create {quantity} {}{}{}{}",
        if tapped { "tapped " } else { "" },
        default_content_pack().token_noun(token),
        if plural { "s" } else { "" },
        if tapped_and_attacking {
            " tapped and attacking"
        } else {
            ""
        },
    )
}

/// Exhaustive matching makes new effect vocabulary require a human description.
/// The internal target-clause cursor is not itself an effect a person chooses.
/// "You may cast ..." as one sentence group: how the cards are found, which
/// spells may be cast and on what terms, then what happens without a cast.
fn cast_window_description(triggering: TriggerText, window: &CastWindow) -> String {
    let spell = predicate_description(&window.predicate, "spell");
    let (found, cards) = match &window.from {
        CastFrom::Hand => (String::new(), format!("a {spell} from your hand")),
        CastFrom::Graveyard => (String::new(), format!("a {spell} from your graveyard")),
        CastFrom::Objects(what) => {
            (String::new(), selector_description(triggering, what))
        }
        // A triggering spell may be long gone; paradigm copies it anyway.
        CastFrom::CopiesOf(ObjectSelector::Triggering) => {
            ("Copy that spell. ".into(), "the copy".into())
        }
        CastFrom::CopiesOf(what) => (
            format!("Copy {} in exile. ", selector_description(triggering, what)),
            "a copy".into(),
        ),
        CastFrom::ExiledWithSource { owner } => (
            String::new(),
            format!(
                "a {spell} from among cards{} exiled with this",
                whose_description(Whose::owned_by(*owner), true)
            ),
        ),
        CastFrom::ExiledWithCounter { counter, owner } => (
            String::new(),
            format!(
                "a {spell} from among cards{} in exile with {} counters",
                whose_description(Whose::owned_by(*owner), true),
                counter.name()
            ),
        ),
        CastFrom::LibraryTop => ("Look at the top card of your library. ".into(), "it".into()),
        CastFrom::LookLibraryTop(count) => (
            format!("Look at the top {} cards of your library. ", value_description(triggering.targeting_only(), count)),
            format!("a {spell} from among them"),
        ),
        CastFrom::EachLibraryTop => ("Exile the top card of each library. ".into(), "a spell from among those cards".into()),
        CastFrom::UntilNonland => (
            "Exile cards from the top of your library until you exile a nonland card. ".into(),
            "that card".into(),
        ),
        CastFrom::Cascade => (
            "Cascade: exile cards from the top of your library until you exile a nonland card that costs less. ".into(),
            "it".into(),
        ),
    };
    let cards = if window.any_number {
        match &window.from {
            CastFrom::ExiledWithSource { owner } => format!(
                "any number of spells from among cards{} exiled with this",
                whose_description(Whose::owned_by(*owner), true)
            ),
            CastFrom::CopiesOf(_) => "any number of spells from among the copies".into(),
            _ => "any number of spells from among those cards".into(),
        }
    } else {
        cards
    };
    let bound = match &window.mana_value {
        Some(CastManaValue::Below(value)) => {
            format!(
                " with mana value less than {}",
                value_description(triggering, value)
            )
        }
        Some(CastManaValue::TotalAtMost(value)) => format!(
            " with total mana value {} or less",
            value_description(triggering, value)
        ),
        None => String::new(),
    };
    let free = match (&window.cost, window.any_number) {
        (PlayCost::PayCountersManaValue(kind), _) => format!(
            " by paying {} counters equal to the spell’s mana value instead of its mana cost",
            counter_description(*kind)
        ),
        (PlayCost::Discard, _) => " by discarding a card rather than paying its mana cost".into(),
        (PlayCost::WithoutPayingManaCost, false) => " without paying its mana cost".into(),
        (PlayCost::WithoutPayingManaCost, true) => " without paying their mana costs".into(),
        (PlayCost::Mana(cost) | PlayCost::Miracle(cost), false) => {
            format!(
                " by paying {} rather than its mana cost",
                cost_description(cost)
            )
        }
        _ => String::new(),
    };
    let mut text = format!("{found}You may cast {cards}{bound}{free}");
    if window.spending.is_some() {
        text += ", and mana of any type can be spent to cast that spell";
    }
    if window.play_lands {
        text += ". You may play a land card from among them instead";
    }
    match window.leave_stack {
        crate::state::permission::LeaveStack::ExileInsteadOfGraveyard => {
            text += ". If an instant or sorcery spell cast this way would be put into your graveyard, exile it instead";
        }
        crate::state::permission::LeaveStack::BottomOfLibraryInsteadOfGraveyard => {
            text += ". If a spell cast this way would be put into a graveyard, put it on the bottom of its owner's library instead";
        }
        _ => {}
    }
    if !window.if_none_cast.is_empty() {
        text += &format!(
            ". If you don't, {}",
            effects_description_in(triggering, &window.if_none_cast)
        );
    }
    if !window.after_cast.is_empty() {
        text += &format!(
            ". If you do, {}",
            effects_description_in(triggering, &window.after_cast)
        );
    }
    match window.from {
        CastFrom::UntilNonland => text += ". If you don't cast it this way, put it into your hand",
        CastFrom::Cascade => text += ". Put the exiled cards on the bottom in a random order",
        _ => {}
    }
    text
}

fn counts_collection(limit: &EffectValue, from: &ObjectSelector) -> bool {
    match (from, limit) {
        (_, EffectValue::Objects { of, in_zone: None }) => of.as_ref() == from,
        (
            ObjectSelector::Zone(ZoneType::Hand),
            EffectValue::Player {
                who: PlayerSelector::You,
                quantity: PlayerQuantity::CardsInHand,
                ..
            },
        ) => true,
        (ObjectSelector::LibraryTop(n), _) => n.as_ref() == limit,
        _ => false,
    }
}

fn card_count(triggering: TriggerText, count: &EffectValue) -> String {
    match count {
        EffectValue::Fixed(1) => "a card".into(),
        _ => format!("{} cards", value_description(triggering, count)),
    }
}

fn hand_exile_draw(draw: bool) -> &'static str {
    if draw {
        " and draws a card for each card exiled from their hand this way"
    } else {
        ""
    }
}

fn effect_description(triggering: TriggerText, effect: &Effect) -> Option<String> {
    use Effect::*;
    Some(match effect {
        SelectTargetRequirement { .. } => return None,
        ChooseDamageSource { effects } => format!(
            "Choose a source of damage. {}",
            effects_description_in(triggering, effects)
        ),
        CreateTokenCopy { of, count, exceptions, tapped, tapped_and_attacking } => copy_description(triggering, of, count, exceptions, *tapped, *tapped_and_attacking),
        BecomeCopy { what, of, exceptions, retain_ability, duration } => {
            let model = selector_description(triggering, of);
            let mut text = match what {
                ObjectSelector::This => format!("This permanent becomes a copy of {model}"),
                _ => format!("Make {} a copy of {model}", selector_description(triggering, what)),
            };
            text.push_str(&copy_exceptions_description(triggering, exceptions));
            if *retain_ability {
                text.push_str(if exceptions.is_empty() { ", except it has this ability" } else { " and it has this ability" });
            }
            if let Some(duration) = duration {
                text.push_str(duration_text(*duration));
            }
            text
        }
        PutCounters { on, kind, amount } => format!("Put {} {} counters on {}", value_description(triggering, amount), counter_description(*kind), selector_description(triggering, on)),
        AddSpellEntryCounters { spell, kind, amount } => format!("{} enters with {} additional {} counters on it", selector_subject(triggering, spell), value_description(triggering, amount), counter_description(*kind)),
        Connive { what, count } => {
            let subject = selector_description(triggering, what);
            match count {
                EffectValue::Fixed(1) => format!("{subject} connives"),
                _ => format!("{subject} connives {}", value_description(triggering, count)),
            }
        },
        Explore { what } => format!("{} explores", selector_description(triggering, what)),
        ShareAbilities { among, keywords, protection, landwalk, duration } => {
            let mut shared = keywords.names().iter().map(|name| name.to_string()).collect::<Vec<_>>();
            if *protection {
                shared.push("protection".into());
            }
            if *landwalk {
                shared.push("landwalk".into());
            }
            format!("Each of {} gains {} if any of them has it{}", selector_description(triggering, among), shared.join(", "), duration_text(*duration))
        }
        Train => "Put a +1/+1 counter on this creature (training)".into(),
        PutCountersFrom { from, on, kind } => match kind {
            Some(kind) => format!("Put {} counters of {} on {}", counter_description(*kind), selector_description(triggering, from), selector_description(triggering, on)),
            None => format!("Put the counters of {} on {}", selector_description(triggering, from), selector_description(triggering, on)),
        },
        AddAnotherCounter { what, kind } => format!("Put another {} on {}", kind.map_or_else(|| "counter of a chosen kind".into(), |kind| format!("{} counter", counter_description(kind))), selector_description(triggering, what)),
        MoveCounters { from, to, kind, count } => format!("Move {} {} from {} onto {}", value_description(triggering.targeting_only(), count), kind.map_or_else(|| "counters of a chosen kind".into(), |kind| format!("{} counters", counter_description(kind))), selector_description(triggering, from), selector_description(triggering, to)),
        Sacrifice { who, what, optional, exploit } => match who {
            PlayerSelector::You => format!("{}{}acrifice {}", if *exploit { "Exploit: " } else { "" }, if *optional { "You may s" } else { "S" }, selector_description(triggering, what)),
            _ => format!("{} sacrifices {} they control", player_description(triggering, who), selector_description(triggering, what)),
        },
        Move { what, to, tapped, transformed, attacking, attacking_player, under, with_counters, entry_modifications, linked, optional, library_end, unrevealed, face_down: _, cloaked, shuffled, attach_to, library_depth } => {
            if let Some(depth) = library_depth { format!("Put {} into its owner's library just beneath the top {} cards", selector_description(triggering, what), value_description(triggering, depth)) }
            else if let Some(end) = library_end { library_placement(&selector_description(triggering, what), *end) }
            else if *unrevealed && *to == ZoneType::Hand { format!("Put {} into its owner's hand without revealing it", selector_description(triggering, what)) }
            else {
                let mut text = move_description(triggering, what, *to, *tapped, *transformed, attacking.then_some(attacking_player.as_ref()), under.as_ref(), with_counters, *linked);
                if *optional { text.insert_str(0, "You may "); }
                if *cloaked { text.push_str(" cloaked"); }
                if *shuffled { text.insert_str(0, "In random order: "); }
                match attach_to {
                    Some(AttachHost::Player(player)) => text.push_str(&format!(" attached to {}", player_description(triggering, player))),
                    Some(AttachHost::Permanent(host)) => text.push_str(&format!(" attached to {}", selector_description(triggering, host))),
                    None => {}
                }
                for modification in entry_modifications {
                    text.push_str(". As it enters, ");
                    text.push_str(&continuous_description_in(triggering, &ObjectSelector::Moved, modification, EffectDuration::Indefinite));
                }
                text
            }
        },
        Prepare { what } => format!("Prepare {}", selector_description(triggering, what)),
        LinkExiled { what, to } => format!(
            "Link {} to {}",
            selector_description(triggering, what),
            selector_description(triggering, to)
        ),
        Unprepare { what } => format!("Unprepare {}", selector_description(triggering, what)),
        SetClassLevel(level) => format!("Level {level}"),
        Monstrosity { what, amount } => format!(
            "Monstrosity {} on {}",
            value_description(triggering, amount),
            selector_description(triggering, what)
        ),
        Suspect { what } => format!("Suspect {}", selector_description(triggering, what)),
        Unsuspect { what } => format!(
            "{} is no longer suspected",
            selector_description(triggering, what)
        ),
        RingTemptsYou => "The Ring tempts you".into(),
        Enlist => "Tap an untapped creature you control to enlist".into(),
        ChooseRingBearer { what } => format!("Choose {} as your Ring-bearer", selector_description(triggering, what)),
        Harness { what } => format!("Harness {}", selector_description(triggering, what)),
        Solve { what } => format!("Solve {}", selector_description(triggering, what)),
        UnlockDoor { what, mode } => format!(
            "{} of {}",
            match mode {
                crate::state::permanent::RoomDoorMode::Unlock => "Unlock a locked door",
                crate::state::permanent::RoomDoorMode::Lock => "Lock an unlocked door",
                crate::state::permanent::RoomDoorMode::LockOrUnlock => "Lock or unlock a door",
            },
            selector_description(triggering, what)
        ),
        TurnFaceUp { what } => format!("Turn {} face up", selector_description(triggering, what)),
        PhaseOut { what } => format!("Phase out {}", selector_description(triggering, what)),
        Tap { what } => format!("Tap {}", selector_description(triggering, what)),
        Unattach { what } => format!("Unattach {}", selector_description(triggering, what)),
        Untap { what } => format!("Untap {}", selector_description(triggering, what)),
        RemoveAllCounters { from, kind: None } => format!("Remove all counters from {}", selector_description(triggering, from)),
        RemoveAllCounters { from, kind: Some(kind) } => format!("Remove all {} counters from {}", counter_description(*kind), selector_description(triggering, from)),
        RemoveCounters { count, optional, chosen: None, from } => format!(
            "Remove {}{} counters from {}",
            if *optional { "up to " } else { "" },
            value_description(triggering.targeting_only(), count),
            selector_description(triggering, from)
        ),
        RemoveCounters { chosen: Some(kind), from, .. } => format!("Remove a {} counter from {}", counter_description(*kind), selector_description(triggering, from)),
        ApplyContinuous { affected, modification, duration } => continuous_description_in(triggering, affected, modification, *duration),
        OptionalPayment { cost, repeat, max_times, if_paid, if_declined } => {
            let cost = payment_description(cost);
            let cost = match (*repeat, max_times) { (true, Some(n)) => format!("{cost} up to {n} times"), (true, None) => format!("{cost} any number of times"), _ => cost };
            format!("You may pay {cost}. If paid: {}. Otherwise: {}", effects_description_in(triggering, if_paid), effects_description_in(triggering, if_declined))
        },
        ExchangeLifeTotals { with } => format!("Exchange life totals with {}",player_description(triggering, with)),
        SetLifeTotal { who, amount } => format!("The life total of {} becomes {}",player_description(triggering, who),value_description(triggering, amount)),
        RevealTopCrossLoseLife { players } => format!("{} each reveal the top card of their library, then each loses life equal to the mana value of the card the other revealed", player_description(triggering, players)),
        DrainLife { amount } => format!("Each opponent loses {0} life and you gain {0} life",value_description(triggering, amount)),
        MillCards { count, player } => {
            let cards = card_count(triggering, count);
            if *player == PlayerSelector::You {
                format!("Mill {cards}")
            } else {
                format!("{} mills {cards}", player_description(triggering, player))
            }
        },
        SelectObjects { from: from @ (ObjectSelector::Zone(ZoneType::Hand) | ObjectSelector::ZoneOf { zone: ZoneType::Hand, .. }), predicate, max, random: true, effects, .. } if effects == &[Effect::DiscardCards { what: ObjectSelector::Selected }] && predicate.is_default() => {
            let cards = card_count(triggering, max);
            match from {
                ObjectSelector::ZoneOf { player, .. } if *player != PlayerSelector::You => {
                    format!("{} discards {cards} at random", player_description(triggering, player))
                }
                _ => format!("Discard {cards} at random"),
            }
        },
        SelectObjects { from, predicate, max_mana_value, max_total_mana_value, exact_mana_value, slots, min, max, distinct_names, distinct_powers, random, effects, if_declined, .. } => {
            let mut wanted = if *random {
                match max {
                    EffectValue::Fixed(1) => with_indefinite_article(&predicate_description(predicate, "card")),
                    _ => format!("{} {}", value_description(triggering, max), predicate_description(predicate, "cards")),
                }
            } else if slots.is_empty() {
                predicate_description(predicate, "cards")
            } else {
                slots.iter().map(|slot| predicate_description(slot, "card")).collect::<Vec<_>>().join(" and/or ")
            };
            if *distinct_names {
                wanted.push_str(" with different names");
            }
            if *distinct_powers {
                wanted.push_str(" with different powers");
            }
            for (limit, property, comparison) in [
                (max_mana_value, "mana value", " or less"),
                (exact_mana_value, "mana value equal to", ""),
                (max_total_mana_value, "total mana value", " or less"),
            ] {
                if let Some(limit) = limit {
                    wanted.push_str(&format!(" with {property} {}{comparison}", value_description(triggering, limit)));
                }
            }
            let source = selector_description(triggering, from);
            let count = || value_description(triggering, max);
            let choice = match (*random, *min) {
                (true, _) => format!("{wanted} at random from {source}"),
                (false, 0) if counts_collection(max, from) => format!("any number of {wanted} from {source}"),
                (false, SELECT_EXACTLY_MAX) => format!("as many {wanted} from {source} as {}", count()),
                (false, min) => format!("{min}–{} {wanted} from {source}", count()),
            };
            let mut text = format!("Choose {choice}: {}", effects_description_in(triggering.selecting(max), effects));
            if !if_declined.is_empty() {
                let declined = effects_description_in(triggering, if_declined);
                text.push_str(&format!(". If none chosen: {declined}"));
            }
            text
        }
        TargetClause { requirement, effects } => bounded_return_description(triggering, requirement, effects).unwrap_or_else(|| {
            let TargetRequirement {
                spec,
                min,
                max,
                another: _,
                max_mana_value,
                exact_mana_value: _,
                together,
                max_x,
                max_value,
                up_to_if_kicked: _,
                only_if_paid,
                total_mana_value_at_most: _,
                chooser, condition,
                division,
                relation,
            } = requirement.as_ref();
            let count = if *max_x {
                format!("{min}–X")
            } else if let Some(bound) = max_value {
                format!("{min}–{}", value_description(triggering, bound))
            } else if *max == TargetRequirement::ANY_NUMBER {
                if *min == 0 {
                    "any number of".to_string()
                } else {
                    format!("at least {min}")
                }
            } else {
                format!("{min}–{max}")
            };
            let mut text = format!(
                "{} {count} {}{}{}",
                match chooser {
                    TargetChooser::Controller => "Choose",
                    TargetChooser::Opponent => "An opponent chooses",
                    TargetChooser::TriggeringPlayer => "The triggering player chooses",
                },
                requirement_target_description(requirement),
                together.map_or("", together_description),
                relation_description(*relation),
            );
            if let Some(condition) = condition {
                text.push_str(" where ");
                text.push_str(&condition_text_in(triggering, condition));
            }
            if let Some(kind) = only_if_paid {
                text.push_str(" only if ");
                text.push_str(&condition_text_in(triggering, &Condition::AdditionalCostPaid(*kind)));
            }
            if let Some(bound) = max_mana_value {
                text.push_str(" with mana value at most ");
                text.push_str(&value_description(triggering, bound));
            }
            if let Some(total) = division {
                text.push_str(" dividing ");
                text.push_str(&value_description(triggering, total));
            }
            if !effects.is_empty() {
                let triggering = TriggerText {
                    active_target: Some(spec),
                    ..triggering
                };
                text.push_str(" for this clause: ");
                text.push_str(&effects_description_in(triggering, effects));
            }
            text
        }),
        ChooseValue { secret: true, kind, effects, random } => format!("{} secretly{}. {}", value_choice_description(kind), if *random { " at random" } else { "" }, effects_description_in(triggering, effects)),
        ChooseValue { kind, random: true, effects, .. } => format!("{} at random. {}", value_choice_description(kind), effects_description_in(triggering, effects)),
        ChooseValue { random: false, kind: crate::state::card::ValueChoiceKind::LifeToPay, effects, .. } => format!("You may pay any amount of life. If you do, {}", effects_description_in(triggering, effects)),
        ChooseValue { random: false, kind: crate::state::card::ValueChoiceKind::PlayerCountersToPay(counter), effects, .. } => format!("You may pay any amount of {} counters. If you do, {}", counter.name(), effects_description_in(triggering, effects)),
        ChooseValue { kind, effects, .. } => format!("{}. {}", value_choice_description(kind), effects_description_in(triggering, effects)),
        PayLifeBid { token } => format!("Starting with you, each player may pay any amount of life. Repeat until all players in a row pay 0. Each player creates a {token} token for each 1 life they paid"),
        OpponentChoosesRevealed { from, count, effects } => format!("Reveal {}. An opponent chooses {count} of them: {}", selector_description(triggering, from), effects_description_in(triggering, effects)),
        EachPlayerMay { effects } => format!("Each player may: {}", effects_description_in(triggering, effects)),
        DiscardHand { who: PlayerSelector::You } => "Discard your hand".into(),
        DiscardHand { who } => capitalized(format!("{} discards their hand", player_description(triggering, who))),
        Discard { who: PlayerSelector::You, count } => format!("Discard {}", card_count(triggering.targeting_only(), count)),
        Discard { who, count: EffectValue::Fixed(1) } => format!("{} discards 1 card", capitalized(player_description(triggering, who))),
        Discard { who, count } => format!("{} discards {} cards", capitalized(player_description(triggering, who)), value_description(triggering.targeting_only(), count)),
        DiscardCards { what: ObjectSelector::Selected } if !triggering.selected_plural => "Discard the chosen card".into(),
        DiscardCards { what: ObjectSelector::Selected } => "Discard the chosen cards".into(),
        DiscardCards { what } => format!("Discard {}", selector_description(triggering, what)),
        Destroy { what, cant_regenerate } => format!("Destroy {}{}",selector_description(triggering, what), if *cant_regenerate { ". It can't be regenerated" } else { "" }),
        Airbend { what: what @ ObjectSelector::Each(each) } if each.clause.accepts_zone(ZoneType::Battlefield) => format!("Airbend {}. Their owners may cast them from exile for {{2}}", selector_description(triggering, what)),
        Airbend { what } => format!("Airbend {}. Its owner may cast it from exile for {{2}}",selector_description(triggering, what)),
        BecomePlotted { what } => format!("{} becomes plotted", selector_description(triggering, what)),
        GrantPlay { what, until, terms, to_owner, keyword } => {
            let window = match until {
                PlayDuration::ThisTurn => "this turn",
                PlayDuration::ThroughYourNextTurn if *to_owner => "until the end of their next turn",
                PlayDuration::ThroughYourNextTurn => "until the end of your next turn",
                PlayDuration::UntilYourNextEndStep => "until your next end step",
                PlayDuration::UntilYourNextTurn => "until your next turn",
                PlayDuration::WhileInZone if !plural_objects(triggering, what) => "for as long as it remains exiled",
                PlayDuration::WhileInZone => "for as long as they remain exiled",
                PlayDuration::WhileInExileAfterThisTurn if !plural_objects(triggering, what) => "on a later turn while it remains exiled",
                PlayDuration::WhileInExileAfterThisTurn => "on a later turn while they remain exiled",
                PlayDuration::WhileControllingSource => "for as long as you control this",
                PlayDuration::WhileSourceOnBattlefield => "for as long as this remains on the battlefield",
                PlayDuration::WhileSourceFunctions => "for as long as this ability functions",
                PlayDuration::UntilAnotherExiledWithSource => "until you exile another card with this",
            };
            let condition = terms.condition.as_ref().map(|c| format!(" if {}", condition_text_in(triggering, c))).unwrap_or_default();
            if terms.leave_stack == LeaveStack::Exile {
                let keyword = if *keyword == Some(PlayKeyword::Harmonize) { "harmonize" } else { "flashback" };
                format!("{} gains {keyword} at its mana cost {window}{condition}", selector_description(triggering, what))
            } else {
                let verb = if terms.play_lands { "play" } else { "cast" };
                let spending = match terms.spending {
                    Some(ManaSpending::AnyColor) => ", spending mana as though it were mana of any color",
                    Some(ManaSpending::AnyType) => ", spending mana as though it were mana of any type",
                    None => "",
                };
                let mut spending = match terms.cost {
                    PlayCost::WithoutPayingManaCost => format!(" without paying its mana cost{spending}"),
                    PlayCost::PayLifeManaValue => format!("{spending}. If you cast a spell this way, pay life equal to its mana value rather than pay its mana cost"),
                    _ => spending.into(),
                };
                if let Some(entry) = &terms.enters_with {
                    spending = format!(
                        "{spending}. A permanent cast this way enters with a {} counter on it",
                        counter_description(*entry)
                    );
                }
                if let Some(increase) = &terms.cost_increase {
                    spending = format!("{spending}. A spell cast this way costs {} more", cost_description(increase));
                }
                if terms.lands_enter_tapped {
                    spending = format!("{spending}. A land played this way enters tapped");
                }
                match (!terms.predicate.is_default()).then_some(&terms.predicate) {
                    None if *to_owner => format!("For each of {}, its owner may {verb} it {window}{condition}{spending}", selector_description(triggering, what)),
                    Some(spells) => format!(
                        "You may cast {} from among {} {window}{condition}{spending}",
                        predicate_description(spells, "spells"),
                        selector_description(triggering, what)
                    ),
                    None => format!("You may {verb} {} {window}{condition}{spending}", selector_description(triggering, what)),
                }
            }
        }
        Remember { what } => format!("Choose {}", selector_description(triggering, what)),
        RecordSourceChoice { what } => format!(
            "Record {} as the chosen creature",
            selector_description(triggering, what)
        ),
        MayLookAtWhileExiled { what, viewer, condition, until } => format!(
            "{} {} {}{}",
            match viewer {
                ExileViewer::You => "You may look at",
                ExileViewer::SourceController => "Each player who controls this permanent may look at",
            },
            selector_description(triggering, what),
            match until {
                LookDuration::ThisTurn => "this turn",
                LookDuration::WhileExiled if plural_objects(triggering, what) => "for as long as they remain exiled",
                LookDuration::WhileExiled => "for as long as it remains exiled",
            },
            condition.as_ref().map(|condition| format!(" if {}", condition_text_in(triggering, condition))).unwrap_or_default()
        ),
        ExileLinked { chooser, zone, predicate, up_to, terms, player, .. } => format!("{} {} {} {} from {}; {}", match chooser { LinkedChooser::Controller => "You exile", LinkedChooser::Owner => "That player exiles" }, if *up_to { "up to one" } else { "a" }, predicate_description(predicate, "card"), match zone { ZoneType::Battlefield => "they control", ZoneType::Hand => "they reveal from hand", _ => "" }, player_description(triggering, player), match &terms.cost { PlayCost::WaterbendManaValue => "for as long as you control this, you may cast it during your turn by waterbending {X}, where X is its mana value", _ if terms.flash => "during your turn, you may cast it as though it had flash, spending mana of any type", _ => "while this permanent’s controller meets its condition, they may cast it spending mana of any type" }),
        CumulativeUpkeep { each } => format!("Sacrifice this unless you pay {} for each age counter on it", cost_description(each)),
        MayCast(window) => cast_window_description(triggering, window),
        May { effects } if effects.is_empty() => "Do nothing".into(),
        May { effects } => {
            let text = effects_description_in(triggering, effects);
            let non_imperative = matches!(effects.first(),
                Some(ApplyContinuous { .. } | ForPlayer { .. }))
                || matches!(effects.first(), Some(MillCards { player, .. }) if *player != PlayerSelector::You)
                || matches!(text.split_whitespace().next().map(str::to_ascii_lowercase).as_deref(),
                    Some("target" | "this" | "each" | "that" | "the" | "an" | "a" | "its" |
                        "it" | "if" | "when" | "whenever" | "for" | "until" | "as" | "do") | None);
            if non_imperative {
                format!("You may: {text}")
            } else if let Some(rest) = text.strip_prefix("You ") {
                format!("You may {rest}")
            } else {
                let mut chars = text.chars();
                let first = chars.next().unwrap_or_default().to_lowercase();
                format!("You may {first}{}", chars.as_str())
            }
        },
        ChooseOne { options } if any_color_choice(options) => "Add one mana of any color".into(),
        ChooseOne { options } => format!(
            "Choose one — {}",
            options
                .iter()
                .map(|option| {
                    if options.len() >= 3 && option.is_empty() {
                        "decline".into()
                    } else {
                        effects_description_in(triggering, option)
                    }
                })
                .collect::<Vec<_>>()
                .join("; or ")
        ),
        Incubate { count, .. } => format!("Incubate {}", value_description(triggering, count)),
        Fabricate { count, .. } => format!("Fabricate {}", value_description(triggering, count)),
        Endure { what, count, .. } => format!("{} endures {}", selector_description(triggering, what), value_description(triggering, count)),
        Amass { subtype, count: EffectValue::Fixed(count), .. } => format!("Amass {subtype}s {count}"),
        Amass { subtype, count, .. } => format!("Amass {subtype}s X, where X is {}", value_description(triggering.targeting_only(), count)),
        ExileMeldPair { partner } => format!("Exile this and {partner}"),
        MeldExiled { result, .. } => format!("Meld them into {result}"),
        Transform { what, may } => format!("{}ransform {}", if *may { "You may t" } else { "T" }, selector_description(triggering, what)),
        SetDayNight(DayNight::Day) => "It becomes day".into(),
        SetDayNight(DayNight::Night) => "It becomes night".into(),
        ControlPlayer { player, duration, extra_turn_after } => format!("You control {} during their next {}{}", player_description(triggering, player), match duration {
            crate::state::ability::PlayerControlDuration::NextCombat => "combat phase",
            crate::state::ability::PlayerControlDuration::NextTurn => "turn",
        }, if *extra_turn_after { ". After that turn, that player takes an extra turn" } else { "" }),
        TakeExtraTurn { who, during } => {
            let turn = if who.is_you() {
                "Take an extra turn after this one".to_string()
            } else {
                format!("{} takes an extra turn after this one", player_description(triggering, who))
            };
            if during.is_empty() {
                turn
            } else {
                format!("{turn}. As that turn begins: {}", effects_description_in(triggering, during))
            }
        }
        WinGame => "You win the game".into(),
        LoseGame => "You lose the game".into(),
        EndTheTurn => "End the turn".into(),
        AdditionalCombatPhase { followed_by_main: true, .. } => {
            "After this main phase, there is an additional combat phase followed by an additional main phase".into()
        }
        AdditionalCombatPhase { after_main: true, .. } => {
            "After this main phase, there is an additional combat phase".into()
        }
        AdditionalCombatPhase { attackers, .. } => match attackers {
            None => "After this phase, there is an additional combat phase".into(),
            Some(predicate) => format!(
                "After this phase, there is an additional combat phase. Only {} can attack during that combat phase",
                predicate_description(predicate, "creatures")
            ),
        },
        AdditionalStep { step, count } => {
            use crate::state::ability::AdditionalStep::*;
            let (name, after) = match step {
                Upkeep => ("upkeep step", "step"),
                End => ("end step", "step"),
                UpkeepAfterPhase => ("upkeep step", "phase"),
            };
            if matches!(count, EffectValue::Fixed(1)) {
                format!("There is an additional {name} after this {after}")
            } else {
                format!("You get {} additional {name}s after this {after}", value_description(triggering, count))
            }
        }
        MayExileTriggeringWithSource => "You may exile it".into(),
        ChooseExiledWithSource { predicate } => format!("Choose a {} exiled with this", predicate_description(predicate, "card")),
        HaveAbilitiesOf { .. } => "This has all activated and triggered abilities of the chosen card".into(),
        NameAndExileFromTargetPlayer { player, count, filter, draw_for_hand_exiled } => {
            let choice = card_name_choice(*filter);
            let limit = count.map_or_else(|| "any number of".into(), |n| format!("up to {n}"));
            format!("{choice}. Search the graveyard, hand, and library of {} for {limit} cards with that name and exile them. Then that player shuffles{}", player_description(triggering, player), hand_exile_draw(*draw_for_hand_exiled))
        }
        ExileNamed { name, player, count, draw_for_hand_exiled } => {
            let limit = count.map_or_else(|| "any number of".into(), |n| format!("up to {n}"));
            format!("Exile {limit} cards named {name} from the graveyard, hand, and library of {}, then that player shuffles{}", player_description(triggering, player), hand_exile_draw(*draw_for_hand_exiled))
        }
        SearchAndExileNamed { player, named, any_number, draw_for_hand_exiled } => format!(
            "Search the graveyard, hand, and library of {} for {} cards with the same name as {}, exile them, then that player shuffles{}",
            player_description(triggering, player),
            if *any_number { "any number of" } else { "all" },
            selector_description(triggering, named),
            hand_exile_draw(*draw_for_hand_exiled),
        ),
        OptionalManaPaymentX { min, max: None, if_paid } if *min == 0 => format!("Choose X. You may pay {{X}}. If you do, {}", effects_description_in(triggering, if_paid)),
        OptionalManaPaymentX { min, max: Some(max), if_paid } if *min == 0 => format!("Choose X, at most {max}. You may pay {{X}}. If you do, {}", effects_description_in(triggering, if_paid)),
        OptionalManaPaymentX { min, max, if_paid } => format!(
            "Choose X, at least {min}{}. You may pay {{X}}. If you do, {}",
            max.map(|max| format!(" and at most {max}")).unwrap_or_default(),
            effects_description_in(triggering, if_paid)
        ),
        Vote { candidates, effects } => format!(
            "Starting with you, each player votes for one of {}. For all tied for most votes: {}",
            selector_description(triggering, candidates), effects_description_in(triggering, effects)
        ),
        EachPlayerChooses { from, own, starting_with_you, chooser, per_chooser, by_you, min, max, max_total_power, greatest, card_types, subtypes, effects } => format!(
            "{}{} chooses {}{}{} from among {}{}{}{}. Then: {}",
            if *by_you { "You choose for: " } else { "" },
            match (chooser, *starting_with_you) {
                (PlayerSelector::EachPlayer, true) => "Starting with you, each player".into(),
                (chooser, true) => format!("Starting with you, {}", player_description(triggering, chooser)),
                (chooser, false) => player_description(triggering, chooser),
            },
            match (min, max) {
                (_, None) => "any number".to_string(),
                (min, Some(max)) if min == max => value_description(triggering, min),
                (_, Some(max)) => format!("up to {}", value_description(triggering, max)),
            },
            if let Some(subtypes) = subtypes.as_ref().filter(|subtypes| !subtypes.is_empty()) {
                format!(" for each of {}", subtypes.join(", "))
            } else if card_types.is_empty() {
                String::new()
            } else {
                format!(" for each of {}", card_types.iter().map(|&kind| card_type(kind)).collect::<Vec<_>>().join(", "))
            },
            if *per_chooser { " (\"you\" meaning the chooser)" } else { "" },
            selector_description(triggering, from),
            if *own { " they control" } else { "" },
            max_total_power.map_or_else(String::new, |power| format!(" with total power {power} or less")),
            match greatest { Some(GreatestProperty::Power) => " with the greatest power", Some(GreatestProperty::ManaValue) => " with the greatest mana value", None => "" },
            effects_description_in(triggering, effects)
        ),
        GainControl { player, what, duration } => format!("{} control of {}{}", if *player == PlayerSelector::You { "You gain".into() } else { format!("{} gains", player_description(triggering, player)) }, selector_description(triggering, what), match duration { EffectDuration::EndOfTurn => " until end of turn", _ => "" }),
        ExchangeControl { what } => format!("Exchange control of {}", selector_description(triggering, what)),
        CopyTriggeringObject => "Copy it. You may choose new targets for the copy".into(),
        CopySpell { what, exceptions, targets } => {
            let spell = selector_description(triggering, what);
            let mut text = match targets {
                CopyTargets::MayChooseNew | CopyTargets::Set(_) | CopyTargets::Keep => {
                    format!("Copy {spell}")
                }
                CopyTargets::Each(each) => format!(
                    "Copy {spell} for {} it could target",
                    selector_description(triggering, each),
                ),
            };
            text.push_str(&copy_exceptions_description(triggering, exceptions));
            match targets {
                CopyTargets::MayChooseNew => format!("{text}. You may choose new targets for the copy"),
                CopyTargets::Each(_) => format!("{text}. Each copy targets a different one of them"),
                CopyTargets::Set(set) => format!("{text}. The copy targets {}", selector_description(triggering, set)),
                CopyTargets::Keep => text,
            }
        }
        ChangeTarget { what, may_keep } => {
            let what = selector_description(triggering, what);
            if *may_keep {
                format!("You may choose new targets for {what}")
            } else {
                format!("Change the target of {what}")
            }
        },
        WhenYouDo { per_created_token, intervening_if, program, .. } => {
            let event = per_created_token.as_ref().map_or_else(
                || "When you do".into(),
                |token| format!("For each {} created this way", default_content_pack().token_noun(token)),
            );
            let condition = intervening_if.as_deref().map_or_else(
                String::new,
                |condition| format!(", if {}", condition_text_in(triggering, condition)),
            );
            format!("{event}{condition}: {}", trigger_program_description_in(triggering, program))
        },
        CreateDelayedTrigger { event, frequency, expiry, remember, x, program, intervening_if } => {
            let event = event.as_ref();
            format!(
            "{}{}{}{}{}, {}",
            remember.as_ref().filter(|_| !matches!(event, DelayedEventRef::Dies | DelayedEventRef::DiesUnderControl(_)))
                .map_or_else(String::new, |what| format!("Remember {}. ", selector_description(triggering, what))),
            x.as_ref().map_or_else(String::new, |x| format!("X is {}. ", value_description(triggering, x))),
            delayed_event_description(event, triggering, remember.as_ref()),
            match expiry {
                DelayedExpiry::ThisTurn => " this turn",
                DelayedExpiry::UntilYourNextTurn => " until your next turn",
                DelayedExpiry::UntilEndOfYourNextTurn => " until the end of your next turn",
                DelayedExpiry::Never => "",
            },
            match (frequency, event) {
                (DelayedFrequency::Once, DelayedEventRef::Whenever(condition)) if !matches!(condition.leaf(), TriggerCondition::State(_)) => " (the next time only)",
                (DelayedFrequency::EachMatch, DelayedEventRef::Dies | DelayedEventRef::DiesUnderControl(_)) => " (each time)",
                _ => "",
            },
            match intervening_if {
                Some(condition) => format!("if {}: {}", condition_text_in(triggering, condition), trigger_program_description_in(triggering, program)),
                None => trigger_program_description_in(triggering, program),
            }
            )
        },
        ForPlayer { player, effects } => format!(
            "{} does this: {}",
            player_description(triggering, player),
            effects_description_in(triggering, effects)
        ),
        RestoreController(_) | BindColor { .. } => return None,
        ForEachColor { effects } => format!(
            "For each color, {}",
            effects_description_in(triggering, effects)
        ),
        ShuffleGraveyardIntoLibrary => "Shuffle your graveyard into your library".to_string(),
        Reveal { what } => format!("Reveal {}", selector_description(triggering, what)),
        RevealUntil {
            predicate,
            count,
            effects,
        } => format!(
            "Reveal cards from the top of your library until you reveal {}: {}",
            match count {
                EffectValue::Fixed(1) => with_indefinite_article(&predicate_description(predicate, "card")),
                count => format!("{} {}s", value_description(triggering, count), predicate_description(predicate, "card")),
            },
            effects_description_in(triggering, effects)
        ),
        ExileUntil { player, until, max_mana_value, effects, .. } => format!(
            "{} {}: {}",
            if *player == PlayerSelector::You { "Exile cards from the top of your library until you exile".into() }
            else { format!("{} exiles cards from the top of their library until they exile", player_description(triggering, player)) },
            match &**until {
                ExileStop::Card(predicate) => format!(
                    "{}{}",
                    with_indefinite_article(&predicate_description(predicate, "card")),
                    max_mana_value.as_deref().map_or_else(String::new, |value| format!(
                        " with mana value {} or less",
                        value_description(triggering, value)
                    ))
                ),
                ExileStop::TotalManaValue(total) => format!("cards with total mana value {total} or greater"),
            },
            effects_description_in(triggering, effects)
        ),
        Paradigm => "Paradigm (if this is the first spell with this name you resolved, you may cast a copy of it at the beginning of each of your first main phases)".into(),
        LookAt { what } => format!("Look at {}", selector_description(triggering, what)),
        RevealHandDiscardChosen { player: PlayerSelector::You, predicate, optional } => format!("Reveal your hand. You {} {} from it and discard it", if *optional { "may choose" } else { "choose" }, with_indefinite_article(&predicate_description(predicate, "card"))),
        RevealHandDiscardChosen { player, predicate, optional } => format!("{} reveals their hand. You {} a {} from it; that player discards it", player_description(triggering, player), if *optional { "may choose" } else { "choose" }, predicate_description(predicate, "card")),
        OwnerPutsIntoLibrary { target, top: true, .. } => format!("The owner of {} puts it on their choice of the top or bottom of their library", triggering.chosen(target).unwrap_or_else(|| "that target".into())),
        OwnerPutsIntoLibrary { target, top: false, .. } => format!("The owner of {} puts it into their library second from the top or on the bottom", triggering.chosen(target).unwrap_or_else(|| "that target".into())),
        MayOnceEachTurn { effects } => format!(
            "You may: {}. Do this only once each turn",
            effects_description_in(triggering, effects)
        ),
        If { condition, then, .. } if **condition == Condition::Always => effects_description_in(triggering, then),
        If { condition, then, otherwise } if otherwise.is_empty() => format!("If {}: {}",condition_text_in(triggering, condition),effects_description_in(triggering, then)),
        If { condition, then, otherwise } => format!("If {}: {}. Otherwise: {}",condition_text_in(triggering, condition),effects_description_in(triggering, then),effects_description_in(triggering, otherwise)),
        RepeatWhile { effects, condition, optional } => format!("{}. If {}, {} this process", effects_description_in(triggering, effects), condition_text_in(triggering, condition), if *optional { "you may repeat" } else { "repeat" }),
        DealDamage { amount, what, by, excess_to_controller, cant_be_prevented } => {
            let verb = by.as_ref().map_or_else(
                || "Deal".into(),
                |by| format!("{} {}", selector_subject(triggering, by), if plural_objects(triggering, by) { "deal" } else { "deals" }),
            );
            let recipient = selector_description(triggering, what);
            let excess = if *excess_to_controller { "; excess damage is dealt to that permanent's controller instead" } else { "" };
            let prevention = if *cant_be_prevented { ". This damage can’t be prevented" } else { "" };
            match amount {
                EffectValue::TargetDivision => format!("{verb} divided damage to {recipient}{excess}{prevention}"),
                EffectValue::Fixed(amount) => format!("{verb} {amount} damage to {recipient}{excess}{prevention}"),
                EffectValue::X => format!("{verb} X damage to {recipient}{excess}{prevention}"),
                amount => format!("{verb} X damage to {recipient}, where X is {}{excess}{prevention}", value_description(triggering, amount)),
            }
        }
        Counter { what, exile_if, to } => format!("Counter {}{}{}", selector_description(triggering, what), countered_exile_description(exile_if.as_deref()), match to { None => "", Some(crate::state::ability::CounterDestination::Hand) => ". If it is countered this way, put it into its owner's hand instead", Some(crate::state::ability::CounterDestination::LibraryTop) => ". If it is countered this way, put it on top of its owner's library instead" }),
        DrawCards { who: PlayerSelector::You, count } => format!("Draw {}", card_count(triggering.targeting_only(), count)),
        DrawCards { who, count } => format!("{} draws {}", player_description(triggering, who), card_count(triggering.targeting_only(), count)),
        LoseLife { player: PlayerSelector::You, amount } => format!("You lose {} life", value_description(triggering, amount)),
        LoseLife { player, amount } => format!("{} loses {} life",player_description(triggering, player),value_description(triggering, amount)),
        CreateEmblem { key } => {
            let pack = default_content_pack();
            let emblem = pack.emblem_id(key).and_then(|id| pack.definition(id)).expect("registered emblem");
            format!("Get an emblem with “{}”", emblem.printed.text_box)
        },
        CreateToken { token, attach_to: Some(host), .. } => {
            let host = match host {
                AttachHost::Player(player) => player_description(triggering, player),
                AttachHost::Permanent(host) => selector_description(triggering, host),
            };
            format!("{} attached to {host}", token_creation_description("a", false, token, false, false))
        }
        CreateToken { token, count, tapped, attacking, blocking, base_pt: None, attach_to: None, .. } if *attacking || blocking.is_some() => {
            let quantity = match count {
                EffectValue::Fixed(count) => count.to_string(),
                count => value_description(triggering.targeting_only(), count),
            };
            let created = token_creation_description(&quantity, *count != EffectValue::Fixed(1), token, *tapped, false);
            match blocking {
                Some(attacker) => format!("{created} that's blocking {}", selector_description(triggering, attacker)),
                None => format!("{created} that's attacking"),
            }
        }
        CreateToken { token, count: EffectValue::Fixed(1), tapped_and_attacking, tapped, base_pt: Some(size), attach_to: None, attacking: false, blocking: None, } => {
            let (power, toughness) = &**size;
            let (pt, explanation) = pt_description(triggering, power, toughness, false);
            let created = token_creation_description(&format!("a {pt}"), false, token, *tapped, *tapped_and_attacking);
            format!("{created}{explanation}")
        }
        CreateToken { base_pt: Some(_), .. } => unreachable!("a sized creation makes one token"),
        CreateToken { token, count: EffectValue::Fixed(count), tapped_and_attacking, tapped, base_pt: None, attach_to: None, attacking: false, blocking: None, } => token_creation_description(&count.to_string(), *count != 1, token, *tapped, *tapped_and_attacking),
        CreateToken { token, count, tapped_and_attacking, tapped, base_pt: None, attach_to: None, .. } => format!("{}, where X is {}",token_creation_description("X", true, token, *tapped, *tapped_and_attacking),value_description(triggering.targeting_only(), count)),
        GainLife { who: PlayerSelector::You, amount: EffectValue::Fixed(amount) } => format!("You gain {amount} life"),
        GainLife { who: PlayerSelector::You, amount } => format!("You gain life equal to {}", value_description(triggering, amount)),
        GainLife { who, amount } => format!("{} gains {} life", capitalized(player_description(triggering, who)), value_description(triggering, amount)),
        Attach { to_player: Some(player), .. } => format!("Attach this Aura to {}", player_description(triggering, player)),
        BecomeMonarch { player: PlayerSelector::You } => "Become the monarch".into(),
        BecomeMonarch { player } => format!("{} becomes the monarch", player_description(triggering, player)),
        ChangeSpeed { player, delta, .. } if *delta >= 0 => format!("Increase {} speed by {delta}", possessive(&player_description(triggering, player))),
        ChangeSpeed { player, delta, .. } => format!("Decrease {} speed by {}", possessive(&player_description(triggering, player)), -(*delta as i32)),
        VentureIntoTheDungeon => "Venture into the dungeon".into(),
        EnterRoom { dungeon, room: 0 } => format!("Enter {} ({})", dungeon.name(), default_content_pack().dungeon_room(*dungeon, 0).map_or("a room", |room| room.name)),
        EnterRoom { dungeon, room } => format!("Enter {}", default_content_pack().dungeon_room(*dungeon, *room).map_or("a room", |room| room.name)),
        Fight { first, second } => format!("{} fights {}", selector_description(triggering, first), selector_description(triggering, second)),
        ShuffleIntoLibrary { what, into_owners_libraries: true, .. } => format!("Shuffle {} into their owners' libraries", selector_description(triggering, what)),
        ShuffleIntoLibrary { player: PlayerSelector::You, what, .. } => format!("Shuffle {} into your library", selector_description(triggering, what)),
        ShuffleIntoLibrary { player, what, .. } => format!(
            "{} shuffles {} into their library",
            player_description(triggering, player),
            selector_description(triggering, what)
        ),
        NoteManaTypeSpent => "Note the type of mana spent to pay this ability's cost".into(),
        ShuffleLibrary => "Shuffle your library".into(),
        ShuffleAndPlace { what, end } => {
            let what = selector_description(triggering, what);
            let place = library_placement(&what, *end).replacen("Put", "put", 1);
            format!("Shuffle your library except {what}, then {place}")
        }
        Repeat { count, effect } => format!("Repeat {} times: {}", value_description(triggering.targeting_only(), count), effects_description_in(triggering, std::slice::from_ref(effect))),
        OnNthResolutionThisTurn { n, effect, otherwise } => {
            let then = effects_description_in(triggering, std::slice::from_ref(effect));
            let head = format!("If this is resolution {n} of this ability this turn: {then}");
            if otherwise.is_empty() {
                head
            } else {
                format!("{head}. Otherwise: {}", effects_description_in(triggering, otherwise))
            }
        }
        Scry { count } => format!("Scry {}", value_description(triggering.targeting_only(), count)),
        ManifestDread => "Manifest dread".into(),
        Cloak => "Cloak the top card of your library".into(),
        ExileFaceDownPiles { per_pile, .. } => format!("Exile the top {per_pile} cards of your library in a face-down pile, then another {per_pile} in a second face-down pile, looking at each. Turn one pile face up. An opponent chooses a pile to put into your hand and the other into your graveyard."),
        SeparatePiles { permanents_of: Some(player), .. } => {
            let player = player_description(triggering, player);
            format!("Separate all permanents {player} controls into two piles. That player sacrifices all permanents in the pile of their choice.")
        }
        SeparatePiles { look, public: true, controller_splits: true, .. } => format!("Reveal the top {look} cards of your library and separate them into two piles. An opponent chooses one pile. Put that pile into your hand and the other into your graveyard."),
        SeparatePiles { look, public: true, .. } => format!("Reveal the top {look} cards of your library. An opponent separates them into two piles. Put one pile into your hand and the other into your graveyard."),
        SeparatePiles { look, public: false, .. } => format!("Separate the top {look} cards into face-up and face-down piles. An opponent chooses one for your hand. Put the other in your graveyard."),
        Discover { value } => format!("Discover {}", value_description(triggering.targeting_only(), value)),
        Investigate { .. } => "Investigate".into(),
        GiveGift { to, gift } => format!("Give {} {}", player_description(triggering, to), gift.name()),
        Proliferate => "Proliferate".into(),
        RememberChoice { on } => format!(
            "{} remembers the choice",
            selector_description(triggering, on)
        ),
        AddCounterOfEachKind { what } => format!("For each kind of counter on {}, give it another counter of that kind", selector_description(triggering, what)),
        FlipCoins { count: 1 } => "Flip a coin".into(),
        FlipCoins { count } => format!("Flip {count} coins"),
        RollDie { sides } => format!("Roll a d{sides}"),
        Surveil { count } => format!("Surveil {}", value_description(triggering.targeting_only(), count)),
        RevealLibraryTop => "Reveal the top card of your library".into(),
        PutTopCardsInHand { count } => format!("Put the top {count} cards of your library into your hand"),
        Conjure { cards, zone } => format!(
            "Conjure {} into your {}",
            cards.join(", "),
            zone_word(*zone)
        ),
        OpenSealedPack => "Open a sealed booster pack, reveal the cards, and put one of them into your hand".into(),
        Learn => "Learn: you may reveal a Lesson you own from outside the game and put it into your hand, or discard a card to draw a card, or decline".into(),
        CounterUnlessPays { what, cost, x, exile_if, if_paid } => format!("Counter {} unless its controller pays {}{}{}{}",selector_description(triggering, what),payment_description(cost), x.as_ref().map_or_else(String::new, |x| format!(", where X is {}", value_description(triggering, x))), countered_exile_description(exile_if.as_deref()), if if_paid.is_empty() { String::new() } else { format!(". If they do, {}", effects_description(if_paid)) }),
        Earthbend { count, what } => { let count = value_description(triggering.targeting_only(), count); format!("Earthbend {count} {}: it becomes a 0/0 creature with haste that's still a land; put {count} +1/+1 counters on it. When it dies or is exiled, return it to the battlefield tapped",selector_description(triggering, what)) },
        AddOneColorManaValue { amount, chosen_color, restriction, spend_effect, expiry } => {
            let color = if *chosen_color { "the chosen color" } else { "any one color" };
            let mut description = format!("Add X mana of {color}, where X is {}", value_description(triggering, amount));
            if let Some(restriction) = restriction {
                description.push_str(&format!("; spend only on {}", restriction.describe()));
            }
            if let Some(effect) = spend_effect {
                description.push_str(&format!(". When spent, {}", spend_effect_description(effect)));
            }
            if *expiry == crate::state::mana::ManaExpiry::EndOfTurn {
                description.push_str(". Until end of turn, you don't lose this mana as steps and phases end");
            }
            description
        },
        AddManaCombination { amount, colors, restriction } => format!("Add X mana in any combination of {}, where X is {}{}", colors.iter().map(|color| format!("{{{}}}", color.symbol())).collect::<Vec<_>>().join(" and/or "), value_description(triggering, amount), restriction.as_ref().map_or_else(String::new, |r| format!(". Spend this mana only on {}", r.describe()))),
        AddManaPerColor { of: None, predicate } => format!("Add one mana of each color among {} you control", predicate_description(predicate, "permanents")),
        AddManaOfType { of: ManaTypeSource::ColorsAmong(predicate) } => format!("Add one mana of any color among {} you control", predicate_description(predicate, "permanents")),
        AddManaOfType { of: ManaTypeSource::PaidCouldProduce } => "Add one mana of any type the sacrificed permanent could produce".to_string(),
        AddManaOfType { of: ManaTypeSource::LastNoted } => "Add one mana of the last type noted for this permanent".to_string(),
        AddManaPerColor { of: Some(of), .. } => match of {
            ManaTypeSource::ColorsOfExiledWithSource => "Add one mana of each color among the exiled cards used to craft this".to_string(),
            ManaTypeSource::ColorsAmong(predicate) => format!("Add one mana of each color among {} you control", predicate_description(predicate, "permanents")),
            ManaTypeSource::CouldProduce(predicate) => format!("Add one mana of each type that a {} you control could produce", predicate_description(predicate, "permanent")),
            ManaTypeSource::PaidCouldProduce => "Add one mana of each type the sacrificed permanent could produce".to_string(),
            ManaTypeSource::LastNoted => "Add one mana of each type last noted for this permanent".to_string(),
        },
        AddManaOfType { of: ManaTypeSource::ColorsOfExiledWithSource } => "Add one mana of any of the exiled cards' colors".to_string(),
        AddManaOfType { of: ManaTypeSource::CouldProduce(predicate) } => format!("Add one mana of any type that a {} you control could produce", predicate_description(predicate, "permanent")),
        AddMana { mana, amount: EffectValue::Fixed(1), until_end_of_combat } => format!("Add {}{}",mana_description(mana),if *until_end_of_combat { ". This mana lasts until end of combat" } else { "" }),
        AddMana { mana, amount, until_end_of_combat } => format!("Add {} for each of {}{}", mana_description(mana), value_description(triggering, amount), if *until_end_of_combat { ". This mana lasts until end of combat" } else { "" }),
        Attach { attachment, what, optional, to_player: None } => format!("{} {} to {}", if *optional { "You may attach" } else { "Attach" },if attachment.is_this() { "this".into() } else { selector_description(triggering, attachment) },selector_description(triggering, what)),
        DistributeCountersToTappedOpponentCreatures { kind, count } => format!("Distribute {count} {} counters among any number of tapped creatures your opponents control",counter_description(*kind)),
        ForEachTarget { effects } => format!("For each chosen target: {}",effects_description_in(triggering, effects)),
        Sequence { effects } => effects_description_in(triggering, effects),
        Simultaneously { effects } => format!("At the same time: {}",effects_description_in(triggering, effects)),
    })
}

/// "Create a token that's a copy of this[, except …]" (CR 707.9).
fn copy_description(
    triggering: TriggerText,
    of: &ObjectSelector,
    count: &EffectValue,
    exceptions: &[CopyException<EffectValue>],
    tapped: bool,
    tapped_and_attacking: bool,
) -> String {
    let entry = if tapped_and_attacking {
        "tapped and attacking "
    } else if tapped {
        "tapped "
    } else {
        ""
    };
    let tokens = if *count == EffectValue::Fixed(1) {
        format!("a {entry}token that's a copy")
    } else {
        format!(
            "{} {entry}tokens that are copies",
            value_description(triggering.targeting_only(), count)
        )
    };
    let mut text = match of {
        ObjectSelector::Each(each) if each.clause.accepts_zone(ZoneType::Battlefield) => {
            format!(
                "For {}, create {tokens} of it",
                selector_description(triggering, of)
            )
        }
        _ => format!(
            "Create {tokens} of {}",
            selector_description(triggering, of)
        ),
    };
    text.push_str(&copy_exceptions_description(triggering, exceptions));
    text
}

/// ", except it … and it …" for a copy's exceptions (CR 707.9), or nothing.
fn copy_exceptions_description(
    triggering: TriggerText,
    exceptions: &[CopyException<EffectValue>],
) -> String {
    let mut text = String::new();
    for (index, exception) in exceptions.iter().enumerate() {
        // "It …", lowercased after "except".
        let phrase = continuous_description_in(
            triggering,
            &ObjectSelector::Triggering,
            &exception.modification(),
            EffectDuration::Indefinite,
        );
        text.push_str(if index == 0 { ", except " } else { " and " });
        text.push_str(&phrase[..1].to_lowercase());
        text.push_str(&phrase[1..]);
        if matches!(exception, CopyException::GrantStaticIfAbsent(_)) {
            text.push_str(" if the copied object has no such ability");
        }
    }
    text
}

/// A selector outside any trigger.
pub(crate) fn object_selector_description(selector: &ObjectSelector) -> String {
    selector_description(TriggerText::symbolic("permanent"), selector)
}

/// "Except it … and it …" for retained copy exceptions.
pub(crate) fn copy_exceptions_text(exceptions: &[CopyException]) -> String {
    let exceptions: Vec<CopyException<EffectValue>> = exceptions
        .iter()
        .map(|exception| exception.map(|amount| EffectValue::Fixed(*amount)))
        .collect();
    let text = copy_exceptions_description(TriggerText::symbolic("permanent"), &exceptions);
    capitalized(text.trim_start_matches(", ").to_owned())
}

/// "create 2 token copies of Cadet, except it …": a proposed copy creation
/// whose count and exceptions are already resolved. The copied name is the
/// copiable value a viewer sees on the original (CR 707.2); a nameless one
/// (a face-down permanent's, CR 708.2) reads as such.
pub(crate) fn token_copies_description(
    count: i32,
    copied_name: &str,
    exceptions: &[CopyException],
) -> String {
    let copies = if count == 1 { "copy" } else { "copies" };
    let name = if copied_name.is_empty() {
        "a nameless permanent"
    } else {
        copied_name
    };
    let exceptions: Vec<CopyException<EffectValue>> = exceptions
        .iter()
        .map(|exception| exception.map(|amount| EffectValue::Fixed(*amount)))
        .collect();
    format!(
        "create {count} token {copies} of {name}{}",
        copy_exceptions_description(TriggerText::symbolic("permanent"), &exceptions)
    )
}

/// One sentence for a continuous effect: whom, what, how long.
pub(super) fn continuous_description(
    affected: &ObjectSelector,
    modification: &Modification<EffectValue>,
    duration: EffectDuration,
) -> String {
    continuous_description_in(
        TriggerText::symbolic("permanent"),
        affected,
        modification,
        duration,
    )
}

fn duration_text(duration: EffectDuration) -> &'static str {
    match duration {
        EffectDuration::EndOfTurn => " until end of turn",
        EffectDuration::Indefinite => "",
        EffectDuration::WhileAttached | EffectDuration::WhileRememberedAttached => {
            " while attached"
        }
        EffectDuration::WhileYouControlSource => " for as long as you control this",
        EffectDuration::UntilNextEndStep => " until the next end step",
        EffectDuration::UntilYourNextTurn => " until your next turn",
        EffectDuration::UntilEndOfYourNextTurn => " until the end of your next turn",
        EffectDuration::UntilSourceCastFromExile => " until the source card is cast from exile",
        EffectDuration::ControllersNextUntapStep => " during its controller's next untap step",
        EffectDuration::ControllersNextTurn => " during its controller's next turn",
        EffectDuration::YourNextUntapStep => " during your next untap step",
        EffectDuration::WhileSourceOnBattlefield => {
            " for as long as this remains on the battlefield"
        }
        EffectDuration::WhileSourceTapped => " for as long as this remains tapped",
        EffectDuration::WhileAffectedTapped => " for as long as it remains tapped",
        EffectDuration::WhileAffectedHasCounter(_) => " for as long as it has such a counter",
        EffectDuration::WhileAffectedHasDesignation(
            crate::state::permanent::Designation::Suspected,
        ) => " for as long as it is suspected",
        EffectDuration::WhileAffectedHasDesignation(_) => " for as long as it has that designation",
        EffectDuration::EndOfCombat => " until end of combat",
        EffectDuration::WhileYouControlAffected => " until you lose control of it",
    }
}

fn cast_origin_text(origin: CastOrigin, possessive: &str) -> String {
    match origin {
        CastOrigin::Any => String::new(),
        CastOrigin::OutsideHand => format!(" from anywhere other than {possessive} hand"),
        CastOrigin::Graveyard => format!(" from {possessive} graveyard"),
        CastOrigin::GraveyardOrExile => " from graveyards or exile".into(),
        CastOrigin::Exile => " from exile".into(),
    }
}

fn spell_cost_description(
    subject: &str,
    modifier: &CostModification,
    one_shot: bool,
    until: &str,
) -> String {
    let (caster, possessive) = if subject == "You" {
        ("you", "your")
    } else {
        (subject, "their")
    };
    let noun = if one_shot { "spell" } else { "spells" };
    let (spells, origin) = match &modifier.subject {
        CostSubject::Spells { predicate, origin } => {
            (predicate_description(predicate, noun), *origin)
        }
        _ => (noun.to_owned(), CastOrigin::Any),
    };
    let origin = cast_origin_text(origin, possessive);
    let condition = modifier
        .condition
        .as_ref()
        .map(|condition| format!("if {}, ", condition_text("spell", condition)))
        .unwrap_or_default();
    let article = if one_shot { "the next " } else { "" };
    let spells = format!("{article}{spells} {caster} cast{origin}");
    let costs = if one_shot { "costs" } else { "cost" };
    let change = cost_change_description(&modifier.change, costs, "", "cast");
    format!("{condition}{spells} {change}{until}")
}

/// "costs {1} less[purpose]": the predicate of a cost modifier's sentence.
/// `verb` is how an alternative cost is used ("cast", "activated").
fn cost_change_description(change: &CostChange, costs: &str, purpose: &str, verb: &str) -> String {
    let price = |amount: &ManaAmount, direction: &str, floor: &str| match amount {
        ManaAmount::Generic(EffectValue::Fixed(n)) => {
            format!("{costs} {{{n}}} {direction}{purpose}{floor}")
        }
        ManaAmount::Generic(amount) => format!(
            "{costs} {{X}} {direction}{purpose}{floor}, where X is {}",
            describe_value(amount)
        ),
        ManaAmount::Repeated { mana, count } => format!(
            "{costs} {} {direction}{purpose}{floor} for each {}",
            cost_description(mana),
            describe_value(count)
        ),
        ManaAmount::Mana(cost) => format!(
            "{costs} {} {direction}{purpose}{floor}",
            cost_description(cost)
        ),
    };
    match change {
        CostChange::Reduce {
            amount,
            minimum_mana,
        } => {
            let floor = if *minimum_mana == 0 {
                String::new()
            } else {
                format!(", to a minimum of {{{minimum_mana}}}")
            };
            price(amount, "less", &floor)
        }
        CostChange::Increase(amount) => price(amount, "more", ""),
        CostChange::Alternative(cost) => format!(
            "can be {verb} for {} instead of the mana cost",
            cost_description(cost)
        ),
        CostChange::Loyalty(change) => format!("{costs} {change:+} loyalty{purpose}"),
        CostChange::IncreaseLife(life) => format!(
            "{costs} an additional {} life{purpose}",
            describe_value(life)
        ),
    }
}

/// A cost modifier an activated ability carries for its own activation.
fn ability_cost_modification_description(modifier: &CostModification) -> String {
    let change = cost_change_description(&modifier.change, "costs", " to activate", "activated");
    let condition = modifier
        .condition
        .as_ref()
        .map(|condition| format!(" if {}", condition_text("permanent", condition)))
        .unwrap_or_default();
    let target = match &modifier.target {
        None => String::new(),
        Some(CostTarget::This) => " if it targets this".into(),
        Some(CostTarget::BeyondFirst) => " for each target beyond the first".into(),
        Some(CostTarget::Matching {
            predicate,
            whose,
            per,
        }) => {
            let noun = predicate_description(predicate, "permanent");
            let whose = whose_description(*whose, false);
            match per {
                Some(property) => format!(
                    " for each {} the {noun}{whose} it targets",
                    target_unit_description(*property)
                ),
                None => format!(" if it targets {}{whose}", with_indefinite_article(&noun)),
            }
        }
    };
    format!("This ability {change}{condition}{target}")
}

fn subtype_word(category: crate::state::subtype::SubtypeCategory) -> &'static str {
    use crate::state::subtype::SubtypeCategory::*;
    match category {
        Artifact => "artifact",
        Battle => "battle",
        Creature => "creature",
        Enchantment => "enchantment",
        Land => "land",
        Planeswalker => "planeswalker",
        Spell => "spell",
    }
}

/// The unit a per-target price counts, with its preposition.
fn target_unit_description(property: ObjectProperty) -> String {
    match property {
        ObjectProperty::Counters(kind) => format!("{} counter on", counter_description(kind)),
        ObjectProperty::Colors => "color of".into(),
        ObjectProperty::ColorCombination => "color combination of".into(),
        ObjectProperty::Power => "point of power of".into(),
        ObjectProperty::BasePower => "point of base power of".into(),
        ObjectProperty::Toughness => "point of toughness of".into(),
        ObjectProperty::ManaValue => "point of mana value of".into(),
        ObjectProperty::BasicLandTypes => "basic land type of".into(),
        ObjectProperty::Subtypes(category) => format!("{} type of", subtype_word(category)),
        ObjectProperty::TotalCounters => "counter on".into(),
        ObjectProperty::CounterKinds => "kind of counter on".into(),
        ObjectProperty::ManaSpent => "mana spent to cast".into(),
        ObjectProperty::CardTypes => "card type of".into(),
        ObjectProperty::PermanentTypes => "permanent type of".into(),
        ObjectProperty::Keywords(_) => "keyword ability of".into(),
        ObjectProperty::ColorsSpent => "color of mana spent to cast".into(),
        ObjectProperty::ManaSymbols(color) => {
            format!("{} mana symbol in the mana cost of", color_word(color))
        }
        ObjectProperty::AnnouncedX => "point of X announced for".into(),
        ObjectProperty::UnlockedDoors => "unlocked door of".into(),
        ObjectProperty::DamageDealtThisTurn => "point of damage dealt this turn to".into(),
        ObjectProperty::CrewersThisTurn => "creature that crewed this turn".into(),
    }
}

/// An activated ability as printed: "[cost]: [effects]. [riders]" (CR 602.1).
/// Both structs are destructured in full so a new field fails to compile until
/// it is described.
pub(crate) fn activated_ability_description(ability: &ActivatedAbilityDefinition) -> String {
    let ActivatedAbilityDefinition {
        costs,
        cost_modifications,
        zone,
        cycling,
        scavenge,
        unearth,
        ninjutsu,
        craft,
        equip,
        mana_cost,
        waterbend,
        tap_creatures_for_mana,
        x_min,
        cant_be_copied,
        restrictions,
        effects,
    } = ability;
    let ActivationRestrictions {
        sorcery_timing,
        instant_timing,
        own_turn_only,
        before_attackers,
        condition,
        once_only,
        once_each_turn,
        any_player_may_activate,
        exhaust,
        power_up,
        boast,
    } = restrictions;

    let prefix: String = [
        (*exhaust, "Exhaust — "),
        (*power_up, "Power-up — "),
        (*boast, "Boast — "),
        (*equip, "Equip — "),
        (*cycling, "Cycling — "),
        (*unearth, "Unearth — "),
        (*ninjutsu, "Ninjutsu — "),
        (*craft, "Craft — "),
        (*scavenge, "Scavenge — "),
    ]
    .into_iter()
    .filter_map(|(applies, label)| applies.then_some(label))
    .collect();

    let mana = cost_description(mana_cost);
    let mana = if *waterbend {
        Some(format!("Waterbend {mana}"))
    } else {
        (mana != "{0}").then_some(mana)
    };
    let mut paid: Vec<String> = mana
        .into_iter()
        .chain(costs.iter().map(printed_cost_description))
        .collect();
    if paid.is_empty() {
        paid.push("{0}".into());
    }

    let mut text = format!(
        "{prefix}{}: {}",
        paid.join(", "),
        program_description(effects)
    );

    let mut riders: Vec<String> = cost_modifications
        .iter()
        .map(ability_cost_modification_description)
        .collect();
    if *tap_creatures_for_mana {
        riders.push(
            "For each mana in this ability's activation cost, you may tap an untapped creature you control rather than pay that mana"
                .into(),
        );
    }
    match x_min {
        0 => {}
        1 => riders.push("X can't be 0".into()),
        n => riders.push(format!("X must be at least {n}")),
    }
    if *cant_be_copied {
        riders.push("This ability can't be copied".into());
    }
    match zone {
        ActivationZone::Battlefield => {}
        ActivationZone::Hand => riders.push("Activate only from your hand".into()),
        ActivationZone::Graveyard => riders.push("Activate only from your graveyard".into()),
        ActivationZone::Exile => riders.push("Activate only if this card is exiled".into()),
    }
    if *sorcery_timing {
        riders.push("Activate only as a sorcery".into());
    }
    if *instant_timing {
        riders.push("Activate only as an instant".into());
    }
    if *own_turn_only {
        riders.push("Activate only during your turn".into());
    }
    if *before_attackers {
        riders.push("Activate only before attackers are declared".into());
    }
    if let Some(condition) = condition {
        riders.push(format!(
            "Activate only if {}",
            condition_text("permanent", condition)
        ));
    }
    if *once_only {
        riders.push("Activate only once".into());
    }
    if *once_each_turn {
        riders.push("Activate only once each turn".into());
    }
    if *any_player_may_activate {
        riders.push("Any player may activate this ability".into());
    }
    for rider in riders {
        text.push_str(". ");
        text.push_str(&rider);
    }
    text
}

pub(super) fn granted_trigger_description(
    subject: &str,
    gains: &str,
    ability: &TriggeredAbility,
    until: &str,
) -> String {
    format!(
        "{subject} {gains} ‘{}’{until}",
        triggered_ability_description(ability, "attached creature")
    )
}

fn continuous_description_in(
    triggering: TriggerText,
    affected: &ObjectSelector,
    modification: &Modification<EffectValue>,
    duration: EffectDuration,
) -> String {
    let subject = selector_subject(triggering, affected);
    modification_sentence(triggering, &subject, affected, modification, duration)
}

fn pt_description(
    triggering: TriggerText,
    power: &EffectValue,
    toughness: &EffectValue,
    signed: bool,
) -> (String, String) {
    fn component(value: &EffectValue, signed: bool) -> (&str, &EffectValue) {
        match value {
            EffectValue::Arithmetic {
                op: ArithmeticOp::Sub,
                left,
                right,
            } if **left == EffectValue::Fixed(0) => ("-", right),
            _ if signed => ("+", value),
            _ => ("", value),
        }
    }
    let components = [component(power, signed), component(toughness, signed)];
    // An announced X keeps its name even when the other stat is computed.
    let reserve_x = components
        .iter()
        .any(|(_, value)| **value == EffectValue::X);
    let mut definitions = Vec::new();
    let mut first_variable = None;
    let [power, toughness] = components.map(|(sign, value)| match value {
        EffectValue::Fixed(n) if *n < 0 => n.to_string(),
        EffectValue::Fixed(n) => format!("{sign}{n}"),
        EffectValue::X => format!("{sign}X"),
        _ => {
            let name = if reserve_x || first_variable.is_some_and(|first| first != value) {
                "Y"
            } else {
                "X"
            };
            if first_variable != Some(value) {
                first_variable = Some(value);
                definitions.push(format!(
                    "{name} is {}",
                    value_description(triggering, value)
                ));
            }
            format!("{sign}{name}")
        }
    });
    let explanation = if definitions.is_empty() {
        String::new()
    } else {
        format!(", where {}", definitions.join(" and "))
    };
    (format!("{power}/{toughness}"), explanation)
}

/// [`continuous_description_in`] for a subject already put in words: a static's
/// scope has no selector of its own.
fn modification_sentence(
    triggering: TriggerText,
    subject: &str,
    affected: &ObjectSelector,
    modification: &Modification<EffectValue>,
    duration: EffectDuration,
) -> String {
    let plural = plural_objects(triggering, affected);
    let singular = !plural && subject != "You";
    let verb = |one, many| if singular { one } else { many };
    let gains = verb("gains", "gain");
    let gets = verb("gets", "get");
    let loses = verb("loses", "lose");
    let has = verb("has", "have");
    let becomes = verb("becomes", "become");
    let is = verb("is", "are");
    let isnt = verb("isn't", "aren't");
    let doesnt = verb("doesn't", "don't");
    let its = if plural { "their" } else { "its" };
    let object = || {
        if subject == "They" {
            "them".to_owned()
        } else {
            subject.to_lowercase()
        }
    };
    let whose = || match subject {
        "They" => "Their".to_owned(),
        "It" => "Its".to_owned(),
        "You" => "Your".to_owned(),
        _ => format!("{subject}'s"),
    };
    let until = duration_text(duration);
    let base = |value: &EffectValue| match value {
        EffectValue::Fixed(n) => n.to_string(),
        other => value_description(triggering, other),
    };
    match modification {
        Modification::Copy(values) => format!(
            "{subject} {becomes} a copy of {}{until}",
            values.definition.name
        ),
        Modification::StateBasedActionDoesntApply(action) => {
            let permanents = match affected {
                ObjectSelector::This => "this permanent".to_owned(),
                ObjectSelector::Players(PlayerSelector::You) => "permanents you control".to_owned(),
                _ => format!("permanents {subject} controls"),
            };
            format!(
                "{} doesn't apply to {permanents}{until}",
                state_based_action_description(*action)
            )
        }
        Modification::SetName(name) => format!("{subject} {is} named {name}{until}"),
        Modification::SetCreatureTypes(types) => {
            format!("{subject} {becomes} {}{until}", types.join(" "))
        }
        Modification::RemoveTypes(types) => format!(
            "{subject} {isnt} {}{until}",
            types
                .iter()
                .map(|t| if plural { format!("{}s", card_type(*t)) } else { format!("a {}", card_type(*t)) })
                .collect::<Vec<_>>()
                .join(" or ")
        ),
        Modification::AddTypes(types) => format!(
            "{subject} {is} also {}{until}",
            types
                .iter()
                .map(|t| card_type(*t))
                .collect::<Vec<_>>()
                .join(" ")
        ),
        Modification::SetTypes { types, subtypes } => format!(
            "{subject} {becomes} {} — {}{until}",
            types
                .iter()
                .map(|t| card_type(*t))
                .collect::<Vec<_>>()
                .join(" "),
            subtypes.join(" ")
        ),
        Modification::SetColors(colors) => format!(
            "{subject} {becomes} {}{until}",
            colors
                .iter()
                .map(|c| color_word(*c))
                .collect::<Vec<_>>()
                .join(" and ")
        ),
        Modification::SetChosenColor => format!("{subject} {becomes} the chosen color{until}"),
        Modification::AddChosenColor => {
            format!("{subject} {becomes} the chosen color in addition to {its} other colors{until}")
        }
        Modification::GrantEmbalm => format!("{subject} {gains} embalm{until}"),
        Modification::TriggersAdditionalTime => format!(
            "If a triggered ability of {subject} triggers, that ability triggers an additional time{until}"
        ),
        Modification::AddChosenCreatureType => {
            format!("{subject} {becomes} the chosen creature type{until}")
        }
        Modification::SetBasicLandType(subtype) => {
            format!("{subject} {becomes} {subtype}{until}")
        }
        Modification::SetChosenBasicLandType => {
            format!("{subject} {becomes} the chosen basic land type{until}")
        }
        Modification::NoManaCost => format!("{subject} {has} no mana cost{until}"),
        Modification::AddColors(colors) => format!(
            "{subject} {is} also {}{until}",
            colors
                .iter()
                .map(|c| color_word(*c))
                .collect::<Vec<_>>()
                .join(" and ")
        ),
        Modification::GrantActivated(ability) => {
            format!(
                "{subject} {gains} ‘{}’{until}",
                activated_ability_description(ability)
            )
        }
        Modification::SetEnchant(_) => "enchant the specified creature".into(),
        Modification::GrantTriggered(ability) => granted_trigger_description(subject, gains, ability, until),
        Modification::GrantStatic(ability) if **ability == StaticAbility::CantBeCountered => {
            format!("{subject} can't be countered{until}")
        }
        Modification::GrantStatic(ability)
            if matches!(
                ability.as_ref(),
                StaticAbility::Restriction(StaticRestriction {
                    any_zone: false,
                    kind: Restriction::CantBlock,
                    scope: StaticScope::This,
                    unless: None,
                })
            ) =>
        {
            format!("{subject} can't block{until}")
        }
        Modification::GrantStatic(ability) => match ability.as_ref() {
            StaticAbility::Protection(quality) if subject == "You" => format!(
                "You gain protection from {}{until}",
                static_ability::protection_quality(*quality)
            ),
            StaticAbility::Protection(quality) => format!(
                "{subject}: protection from {}{until}",
                static_ability::protection_quality(*quality)
            ),
            ability if subject == "You" => format!("{}{until}", static_ability_description(ability)),
            ability => format!(
                "{subject} {gains} ‘{}’{until}",
                static_ability_description(ability)
            ),
        },
        Modification::SwitchPt => format!("Switch {} power and toughness{until}", whose().to_lowercase()),
        Modification::AddSubtypes(subtypes) => format!(
            "{subject} {becomes} {} in addition to {its} other types{until}",
            subtypes.join(" ")
        ),
        Modification::LoseLandTypes => format!("{subject} {loses} all land types{until}"),
        Modification::BecomeCreature => {
            format!("{subject} {becomes} {} in addition to {its} other types{until}", verb("a creature", "creatures"))
        }
        Modification::Nonlegendary => format!("{subject} {isnt} legendary{until}"),
        Modification::Legendary => format!("{subject} {is} legendary{until}"),
        Modification::AddKeywords(keywords) => {
            format!("{subject} {gains} {}{until}", keywords_description(keywords))
        }
        Modification::LoseNonManaAbilities => {
            format!("{subject} {loses} all abilities except mana abilities{until}")
        }
        Modification::LoseAllAbilities => format!("{subject} {loses} all abilities{until}"),
        Modification::Firebending(n) => format!("{subject} {gains} firebending {n}{until}"),
        Modification::SetLoyalty(loyalty) => {
            format!("{subject} {has} starting loyalty {}{until}", base(loyalty))
        }
        Modification::SetBasePt { power, toughness } => {
            let stats = match (power, toughness) {
                (Some(EffectValue::Fixed(p)), Some(EffectValue::Fixed(t))) => {
                    format!("base power and toughness {p}/{t}")
                }
                (Some(p), Some(t)) if base(p) == base(t) => {
                    format!("base power and toughness each equal to {}", base(p))
                }
                (Some(p), Some(t)) => format!(
                    "base power equal to {} and base toughness equal to {}",
                    base(p),
                    base(t)
                ),
                (Some(p), None) => format!("base power equal to {}", base(p)),
                (None, Some(t)) => format!("base toughness equal to {}", base(t)),
                (None, None) => "unchanged base power and toughness".to_owned(),
            };
            format!("{subject} {has} {stats}{until}")
        }
        Modification::ModifyPt { power, toughness } => {
            let (pt, explanation) = pt_description(triggering, power, toughness, true);
            format!("{subject} {gets} {pt}{until}{explanation}")
        }
        Modification::Restriction(kind) => match kind {
            Restriction::CantActivateNonmanaAbilities => {
                format!("{} nonmana abilities can't be activated{until}", whose())
            }
            Restriction::CantAttackOrBlock => format!("{subject} can't attack or block{until}"),
            Restriction::DoesntUntap if duration == EffectDuration::YourNextUntapStep => {
                format!("{subject} {doesnt} untap during your next untap step")
            }
            Restriction::DoesntUntap if duration == EffectDuration::ControllersNextUntapStep => {
                format!("{subject} {doesnt} untap during {its} controller's next untap step")
            }
            Restriction::DoesntUntap => {
                format!("{subject} {doesnt} untap during {its} controller's untap step{until}")
            }
            Restriction::CantBecomeUntapped => format!("{subject} can't become untapped{until}"),
            Restriction::CantBeBlocked => format!("{subject} can't be blocked{until}"),
            Restriction::CantBeBlockedByMoreThanOne => {
                format!("{subject} can't be blocked by more than one creature{until}")
            }
            Restriction::MinBlockers(count) => {
                format!("{subject} can't be blocked except by {count} or more creatures{until}")
            }
            Restriction::CantBeAttackedByMoreThanOne => {
                format!("{subject} can't be attacked by more than one creature each combat{until}")
            }
            Restriction::CantBeAttacked => format!("{subject} can't be attacked{until}"),
            Restriction::CantHaveCountersPutOnIt => {
                format!("{subject} can't have counters put on it{until}")
            }
            Restriction::CantBeSacrificed => format!("{subject} can't be sacrificed{until}"),
            Restriction::AttacksEachCombat => {
                format!("{subject} {} each combat if able{until}", verb("attacks", "attack"))
            }
            Restriction::CantBlock => {
                let affects_player = match affected {
                    ObjectSelector::Players(_) => true,
                    ObjectSelector::Target(declared) => declared.as_deref().or(triggering.active_target)
                        .is_some_and(|spec| spec.players.is_some() && spec.objects.is_empty() && spec.abilities.is_none()),
                    _ => false,
                };
                if affects_player {
                    let player = selector_description(triggering, affected);
                    let controls = verb("controls", "control");
                    format!("Creatures {player} {controls} can't block{until}")
                } else {
                    format!("{subject} can't block{until}")
                }
            }
            Restriction::CantBeBeamedUp => format!("{subject} can't be beamed up{until}"),
            Restriction::CantTurnFaceUp => format!("{subject} can't be turned face up{until}"),
            Restriction::CantPhaseIn => format!("Permanents can't phase in{until}"),
            Restriction::BlocksEachCombat => format!("{subject} {} each combat if able{until}", verb("blocks", "block")),
            Restriction::CantBlockAlone => format!("{subject} can't block alone{until}"),
            Restriction::CantAttackAlone => format!("{subject} can't attack alone{until}"),
            Restriction::CantAttack => format!("{subject} can't attack{until}"),
            Restriction::CantAttackYou => format!("{subject} can't attack you{until}"),
            Restriction::CantBecomeSuspected => format!("{subject} can't become suspected{until}"),
            Restriction::CantAttackYouOrPlaneswalkers => {
                format!("{subject} can't attack you or planeswalkers you control{until}")
            }
            Restriction::CantBlockYourCreatures => {
                format!("{subject} can't block creatures you control{until}")
            }
            Restriction::CantActivateAbilities => {
                format!("{} activated abilities can't be activated{until}", whose())
            }
            Restriction::MustBeBlocked => format!("{subject} must be blocked if able{until}"),
            Restriction::MustBeBlockedByAllAble => format!(
                "All creatures able to block {}{until} do so",
                object()
            ),
        },
        Modification::Saddled => format!("{subject} {becomes} saddled{until}"),
        Modification::LoseKeywords(keywords) => {
            format!("{subject} {loses} {}{until}", keywords_description(keywords))
        }
        Modification::Replacement(replacement) => {
            continuous_replacement_description(triggering, affected, replacement, subject, until)
        }
        Modification::KeepUnspentMana(color) => format!(
            "{subject} {doesnt} lose unspent {} mana as steps and phases end{until}",
            color_word(*color)
        ),
        Modification::LoyaltyAtInstantSpeed(predicate) => {
            let permanents = predicate_description(predicate, "permanents");
            match affected {
                ObjectSelector::Players(PlayerSelector::You) => format!("You may activate loyalty abilities of {permanents} you control any time you could cast an instant{until}"),
                ObjectSelector::This => format!("The affected player may activate loyalty abilities of {permanents} they control any time they could cast an instant{until}"),
                _ => format!("{subject} may activate loyalty abilities of {permanents} they control any time they could cast an instant{until}"),
            }
        }
        Modification::UnlimitedLandPlays => format!("{subject} may play any number of lands{until}"),
        Modification::AdditionalLandPlay => format!("{subject} may play an additional land{until}"),
        Modification::SpellCost(modifier) => {
            spell_cost_description(subject, modifier, false, until)
        }
        Modification::NextSpellCost(modifier) => {
            spell_cost_description(subject, modifier, true, until)
        }
        Modification::NextSpellFree(predicate) => {
            let spells = predicate_description(predicate, "spell");
            format!(
                "the next {spells} {subject} cast can be cast without paying its mana cost{until}"
            )
        }
        Modification::NextSpellHasStorm(predicate) => {
            let spells = predicate_description(predicate, "spell");
            format!("the next {spells} {subject} cast has storm{until}")
        }
        Modification::CreatureRule(rule) => {
            format!("{subject} {}{until}", creature_rule_description(*rule, singular))
        }
        Modification::BlockRestriction(restriction) => match restriction.as_ref() {
            BlockRestriction::CantBeBlockedBy(predicate) => {
                let blockers = predicate_description(predicate, "creatures");
                format!("{subject} can't be blocked by {blockers}{until}")
            }
            BlockRestriction::CantBlock(predicate) => {
                let attackers = predicate_description(predicate, "creatures");
                format!("{subject} can't block {attackers}{until}")
            }
        },
        Modification::NextCreatureCastFlash => {
            let this_turn = match duration {
                EffectDuration::EndOfTurn => " this turn",
                _ => until,
            };
            if matches!(affected, ObjectSelector::NextSpellOfType(_)) {
                format!("{subject}{this_turn} can be cast as though it had flash")
            } else {
                format!(
                    "the next creature card {subject} play{this_turn} can be played as though it had flash"
                )
            }
        }
        Modification::CantActivatePowerUp => {
            format!("{subject} can't activate power-up abilities{until}")
        }
        Modification::PayLifeToAddMana => {
            format!("{subject} may pay 1 life to add {{C}} at mana ability timing{until}")
        }
        Modification::ExileLibraryInsteadOfPayLife => format!(
            "{subject}: if it would pay life while its library has at least that many cards, it exiles that many cards from the top of its library instead{until}"
        ),
        Modification::LifeTotalCantChange => {
            format!("{subject}: life total can't change{until}")
        }
        Modification::CantGainLife => format!("{subject} can't gain life{until}"),
        Modification::CantDraw => format!("{subject} can't draw cards{until}"),
        Modification::OpponentEffectsCantCauseDiscard => format!(
            "spells and abilities your opponents control can't cause {subject} to discard cards{until}"
        ),
        Modification::OpponentEffectsCantCauseSacrifice => format!(
            "spells and abilities your opponents control can't cause {subject} to sacrifice permanents{until}"
        ),
        Modification::CantDrawMoreThan(limit) => {
            let cards = if *limit == 1 { "card" } else { "cards" };
            format!("{subject} can't draw more than {limit} {cards} each turn{until}")
        }
        Modification::CastOnlyFromHand => {
            format!("{subject} can cast spells only from their hand{until}")
        }
        Modification::CantPlayFromHand => {
            format!("{subject} can't play cards from their hand{until}")
        }
        Modification::CastOnlyAsSorcery => {
            format!("{subject} can cast spells only any time they could cast a sorcery{until}")
        }
        Modification::CantCastOrActivateNonmana => {
            format!("{subject} can't cast spells or activate nonmana abilities{until}")
        }
        Modification::CantCastOrActivate => {
            format!("{subject} can't cast spells or activate abilities{until}")
        }
        Modification::HandRevealed => {
            format!("{subject} {} with their hand revealed{until}", verb("plays", "play"))
        }
        Modification::FirstCoinFlipWins => {
            format!("The first time {subject} {} a coin each turn, they win the flip{until}", verb("flips", "flip"))
        }
        Modification::ReuseExhaustOnceEachTurn => format!(
            "During their turn, {subject} may reuse an exhaust ability if they have begun none this turn{until}"
        ),
        Modification::ExtraPowerUpActivation => format!(
            "{subject} may activate each power-up ability of their permanents one more time{until}"
        ),
        Modification::ExtraLoyaltyActivations(extra) => {
            let times = if *extra == 1 { "time" } else { "times" };
            format!("{subject} may activate loyalty abilities {extra} more {times} this turn{until}")
        }
        Modification::LoyaltyActivationsPerTurn { planeswalkers, count } => {
            let permanents = predicate_description(planeswalkers, "permanents");
            format!(
                "{subject} may activate loyalty abilities of {permanents} they control up to {count} times each turn rather than only once{until}"
            )
        }
        Modification::ExtraBoastActivation => format!(
            "During their turn, {subject} may activate each boast ability one more time{until}"
        ),
        Modification::LookAtOpponentFaceDownCreatures => format!(
            "{subject} may look at face-down creatures their opponents control{until}"
        ),
        Modification::SeesOpponentsHands => {
            format!("{subject} {} their opponents' hands{until}", verb("sees", "see"))
        }
        Modification::ControlledWhileSearchingLibrary => {
            format!("{subject} {is} controlled by the source's controller while searching their library{until}")
        }
        Modification::SearchedCardsExiled => format!(
            "While {subject} {is} searching their library, they exile each card they find{until}"
        ),
        Modification::PayLifeForMana(color) => format!(
            "{subject} may pay 2 life for each {} mana in a cost they pay{until}",
            color_word(*color)
        ),
        Modification::SpendAnyColorToCast(spells) => format!(
            "{subject} may spend mana as though it were mana of any color to cast {}{until}",
            predicate_description(spells, "spells")
        ),
        Modification::SpendAnyColorToActivate(sources) => format!(
            "{subject} may spend mana as though it were mana of any color to activate abilities of {}{until}",
            predicate_description(sources, "permanents")
        ),
        Modification::SpendAnyManaToCast(spells) => format!(
            "{subject} may spend mana as though it were mana of any type to cast {}{until}",
            predicate_description(spells, "spells")
        ),
        Modification::DamageLifeFloor => format!(
            "damage that would reduce {subject}'s life total to less than 1 reduces it to 1 instead{until}"
        ),
        Modification::CantLoseAndOpponentsCantWin => {
            let possessive = match affected {
                ObjectSelector::Players(PlayerSelector::You) => "your",
                _ => "their",
            };
            format!("{subject} can't lose the game and {possessive} opponents can't win the game{until}")
        }
        Modification::CantCastMoreThan { spells, each_turn } => format!(
            "{subject} can't cast more than {each_turn} of {} each turn{until}",
            predicate_description(spells, "spells")
        ),
        Modification::CantCastMoreThanAdditional { spells, count } => format!(
            "{subject} can cast only {count} more of {} this turn{until}",
            predicate_description(spells, "spells")
        ),
        Modification::CantCast(spells) => format!(
            "{subject} can't cast {}{until}",
            predicate_description(spells, "spells")
        ),
        Modification::CantActivate(permanents) => format!(
            "{subject} can't activate abilities of {}{until}",
            predicate_description(permanents, "permanents")
        ),
        Modification::Hexproof => {
            format!("{subject} {has} hexproof{until}")
        }
        Modification::Control => {
            format!("You control {}{until}", object())
        }
        Modification::HasAbilitiesOfSource => {
            format!("{subject} {has} all activated and triggered abilities of the chosen card")
        }
        Modification::AllCreatureTypes => format!("{subject} {has} all creature types{until}"),
        Modification::MaxHandSize(change) => {
            let whose = match affected {
                ObjectSelector::Players(PlayerSelector::You) => "Your".to_string(),
                ObjectSelector::This => "The affected player's".to_string(),
                _ => format!("{subject}'s"),
            };
            match change {
                MaxHandSize::Set(size) => format!("{whose} maximum hand size is {size}{until}"),
                MaxHandSize::Adjust(delta) => {
                    let verb = if *delta < 0 { "reduced" } else { "increased" };
                    format!(
                        "{whose} maximum hand size is {verb} by {}{until}",
                        delta.unsigned_abs()
                    )
                }
                MaxHandSize::SetTo(value) => format!(
                    "{whose} maximum hand size is {}{until}",
                    describe_value(value)
                ),
                MaxHandSize::Unlimited => match affected {
                    ObjectSelector::Players(PlayerSelector::You) => format!("You have no maximum hand size{until}"),
                    ObjectSelector::This => format!("no maximum hand size{until}"),
                    _ => format!("{subject} {has} no maximum hand size{until}"),
                },
            }
        }
        Modification::DamageCantBePrevented(kind) => {
            let damage = match kind {
                DamageKind::Any => "Damage",
                DamageKind::Combat => "Combat damage",
                DamageKind::Noncombat => "Noncombat damage",
            };
            format!("{damage} can't be prevented{until}")
        }
        Modification::SourcesDamageCantBePrevented { kind, sources } => {
            let damage = match kind {
                DamageKind::Any => "Damage",
                DamageKind::Combat => "Combat damage",
                DamageKind::Noncombat => "Noncombat damage",
            };
            let by = match &**sources {
                DamageSource::Matching { whose, predicate } => {
                    let noun = match predicate {
                        Some(predicate) => predicate_description(predicate, "sources"),
                        None => "sources".to_string(),
                    };
                    if whose.controlled_by.is_you() {
                        format!("{noun} you control")
                    } else if whose.controlled_by.is_opponent() {
                        format!("{noun} your opponents control")
                    } else {
                        noun
                    }
                }
                DamageSource::This => "this source".to_string(),
                _ => "sources".to_string(),
            };
            format!("{damage} that would be dealt by {by} can't be prevented{until}")
        }
        Modification::AttackRequirement(defender) => {
            use crate::state::effect::RequiredDefender;
            let target = match defender.as_ref() {
                RequiredDefender::Player(selector) => player_description(triggering, selector),
                RequiredDefender::Object(selector) => selector_description(triggering, selector),
                RequiredDefender::Exact(_) => "the chosen defender".into(),
            };
            format!("{subject} {} {target} if able{until}", verb("attacks", "attack"))
        }
        Modification::BlockRequirement(attacker) => {
            use crate::state::effect::RequiredAttacker;
            let target = match attacker.as_ref() {
                RequiredAttacker::Object(selector) => selector_description(triggering, selector),
                RequiredAttacker::Exact(_) => "the chosen attacker".into(),
            };
            format!("{subject} {} {target} if able{until}", verb("blocks", "block"))
        }
        Modification::EachCreatureAttacksAndAvoidsController => format!(
            "Each creature attacks each combat if able and attacks a player other than {} if able{until}",
            if affected.is_you() { "you" } else { "the effect's controller" }
        ),
        Modification::CreaturesAttackEachCombat => format!(
            "Creatures {} control attack each combat if able{until}",
            if affected.is_you() { "you" } else { "the affected player" }
        ),
        Modification::AttackTax(cost) => format!(
            "Creatures can't attack {} unless their controller pays {} for each of them{until}",
            if affected.is_you() { "you" } else { "the affected player" },
            cost_description(cost)
        ),
        Modification::NothingCanBeCountered => {
            format!("Spells and abilities can't be countered{until}")
        }
    }
}

fn continuous_replacement_description(
    triggering: TriggerText,
    affected: &ObjectSelector,
    replacement: &ReplacementEffect,
    subject: &str,
    until: &str,
) -> String {
    let (player, control) = if affected.is_you() {
        ("you", "you control")
    } else {
        ("that player", "they control")
    };
    // "Until end of turn, if ..." or, without a duration, "If ...".
    let during = |rule: String| {
        capitalized(match until.trim_start() {
            "" => rule,
            until => format!("{until}, {rule}"),
        })
    };
    match replacement {
        ReplacementEffect::Regenerate => format!("Regenerate {}", subject.to_lowercase()),
        ReplacementEffect::ModifyDamage { transform: DamageTransform::PreventNext { then }, .. } => {
            let mut text = format!(
                "The next time the chosen source would deal damage to {player}{until}, prevent that damage"
            );
            if !then.is_empty() {
                text += &format!(
                    ". When damage is prevented this way, {}",
                    effects_description_in(triggering, then)
                );
            }
            text
        }
        ReplacementEffect::ModifyDamage { transform: DamageTransform::PreventNextAmount(amount), recipient: DamageRecipient::This, .. } => {
            format!("Prevent the next {amount} damage that would be dealt to {}{until}", subject.to_lowercase())
        }
        ReplacementEffect::ModifyDamage { transform: DamageTransform::PreventNextAmount(amount), .. } => {
            format!("Prevent the next {amount} damage that would be dealt to {player}{until}")
        }
        ReplacementEffect::ModifyDamage { transform: DamageTransform::PreventAll, source: DamageSource::This, .. } => format!(
            "Prevent all damage that would be dealt by {}{until}",
            subject.to_lowercase()
        ),
        ReplacementEffect::ModifyDamage {
            transform: DamageTransform::PreventAll,
            source: DamageSource::Target,
            ..
        } => format!("Prevent all damage that target source would deal{until}"),
        ReplacementEffect::ModifyDamage {
            transform: DamageTransform::PreventAll,
            source: DamageSource::Selected | DamageSource::Exact(_),
            ..
        } => format!("Prevent all damage the chosen source would deal{until}"),
        ReplacementEffect::ModifyDamage { transform: DamageTransform::PreventAll, recipient: DamageRecipient::This, kind, .. } => {
            let combat = if *kind == DamageKind::Combat { "combat " } else { "" };
            format!("Prevent all {combat}damage that would be dealt to {}{until}", subject.to_lowercase())
        }
        ReplacementEffect::ModifyDamage {
            transform: DamageTransform::PreventAll,
            recipient: DamageRecipient::Matching { permanents: Some(permanents), .. },
            ..
        } => format!(
            "Prevent all damage that would be dealt to {} {control}{until}",
            predicate_description(permanents, "permanents")
        ),
        ReplacementEffect::ModifyDamage { transform: DamageTransform::ReplaceWithCounters(kind), .. } => format!(
            "Put that many {} counters on the recipient instead of dealing damage{until}",
            counter_description(*kind)
        ),
        ReplacementEffect::ModifyDamage { transform: DamageTransform::RedirectNext { amount, .. }, recipient, source, .. } => {
            let victim = match recipient {
                DamageRecipient::This if subject.eq_ignore_ascii_case("this") => {
                    "this permanent".to_string()
                }
                DamageRecipient::This => subject.to_lowercase(),
                DamageRecipient::Matching { players: Some(_), permanents: Some(_), .. } => {
                    format!("{player} and/or permanents {control}")
                }
                _ => player.to_string(),
            };
            let from = if matches!(source, DamageSource::Selected | DamageSource::Exact(_)) {
                " from the chosen source"
            } else {
                ""
            };
            format!(
                "The next {amount} damage{from} that would be dealt to {victim}{until} is dealt to the chosen target instead"
            )
        }
        ReplacementEffect::ModifyDamage { transform: DamageTransform::Double, .. } => format!(
            "Damage that would be dealt to {player} or a permanent {control} would be doubled{until}"
        ),
        ReplacementEffect::ModifyDamage { transform: DamageTransform::Triple, .. } => format!(
            "Damage that would be dealt to {player} or a permanent {control} would be tripled{until}"
        ),
        ReplacementEffect::ModifyDamage { transform: DamageTransform::AtLeast(floor), .. } => format!(
            "Damage that would be dealt to {player} or a permanent {control} is dealt as at least {} instead{until}",
            value_description(triggering, floor)
        ),
        ReplacementEffect::ModifyDamage { transform: DamageTransform::Add(amount), .. } => format!(
            "Damage that would be dealt to {player} or a permanent {control} is increased by {}{until}",
            value_description(triggering, amount)
        ),
        ReplacementEffect::EntersWithCounters { kind, count, tapped_if, extra_counters, .. } => format!(
            "{subject} enters with additional {} counters: {}{}{}",
            kind.name(),
            value_description(triggering, count),
            extra_counters.iter().map(|(kind, count)| {
                format!(", {} {} counters", value_description(triggering, count), kind.name())
            }).collect::<String>(),
            tapped_if.as_deref().map_or_else(String::new, |condition| {
                format!(" and enters tapped if {}", condition_text_in(triggering, condition))
            })
        ),
        ReplacementEffect::TurnedFaceUpWithCounters { kind, count } => format!(
            "As {subject} is turned face up, put {} {} counters on it",
            value_description(triggering, count),
            kind.name()
        ),
        ReplacementEffect::Riot { .. } => format!(
            "{subject} enters with your choice of a +1/+1 counter or haste"
        ),
        ReplacementEffect::ExileOnResolve { counter, yours, returns, plotted } => {
            let with = counter
                .map(|counter| format!(" with a {} counter on it", counter.name()))
                .unwrap_or_default();
            let whose = if *yours { "your" } else { "its owner's" };
            let follow_up = if *plotted {
                ". If you do, it becomes plotted"
            } else if *returns {
                ". If you do, return it to your hand at the beginning of the next end step"
            } else {
                ""
            };
            format!(
                "As {} resolves, exile it{with} instead of putting it into {whose} graveyard{follow_up}",
                subject.to_lowercase(),
            )
        }
        ReplacementEffect::ExileIfWouldDie { whose, predicate, .. } => {
            let mover = with_indefinite_article(&predicate_description(predicate, "permanent"));
            let controlled = whose_description(*whose, false);
            format!("If {mover}{controlled} would die{until}, exile it instead")
        }
        ReplacementEffect::ExileInstead => format!(
            "If {} would leave the battlefield{until}, exile it instead",
            subject.to_lowercase()
        ),
        ReplacementEffect::GraveyardInstead {
            what: GraveyardMover::Matching { whose, predicate, include_tokens },
            to: ReplacementZone::Exile, ..
        } => {
            let noun = if *include_tokens { "card or token" } else { "card" };
            let mover = with_indefinite_article(&predicate_description(predicate, noun));
            let controlled = whose_description(Whose::controlled_by(whose.controlled_by), false);
            let graveyard = match whose.owned_by {
                Actor::You => "your graveyard",
                Actor::Opponent => "an opponent's graveyard",
                Actor::AnyPlayer => "a graveyard",
            };
            format!("If {mover}{controlled} would be put into {graveyard} from anywhere{until}, exile it instead")
        }
        ReplacementEffect::GraveyardInstead { to: ReplacementZone::Exile, .. } => format!(
            "If {} would die{until}, exile it instead",
            subject.to_lowercase()
        ),
        ReplacementEffect::Skip {
            what: Skipped::CombatPhases,
            ..
        } => format!("{subject}: skip all combat phases of the next turn"),
        ReplacementEffect::Skip {
            what,
            optional,
            then,
            ..
        } if *optional || !then.is_empty() => {
            let may = if *optional { "may " } else { "" };
            let turn = match what {
                Skipped::ExtraTurn => "this extra turn",
                _ => "this turn",
            };
            let mut text = format!("{subject}: {may}skip {turn}");
            if !then.is_empty() {
                text.push_str(&format!(", then {}", effects_description(then)));
            }
            text
        }
        ReplacementEffect::Skip {
            what: Skipped::Turn,
            ..
        } => format!("{subject}: skip the next turn"),
        ReplacementEffect::ModifyCounters {
            controlled_by: Actor::You,
            effects_only: false,
            kind: None,
            predicate,
            multiplier: 1,
            additional,
            divisor: 1,
            who: Actor::AnyPlayer,
            players,
        } => during(format!(
            "if one or more counters would be put on {} {control}, each gets that many plus {additional} of each of those kinds of counters instead",
            predicate_description(predicate, if *players { "permanents or players" } else { "permanents" })
        )),
        ReplacementEffect::ModifyCounters {
            effects_only: false,
            kind: None,
            predicate,
            multiplier,
            additional: 0,
            divisor: 1,
            who: Actor::You,
            players,
            ..
        } if *multiplier > 1 => {
            let times = match multiplier {
                2 => "twice".to_string(),
                n => format!("{n} times"),
            };
            during(format!(
                "if you would put one or more counters on {}, put {times} that many of each of those kinds of counters on it instead",
                predicate_description(predicate, if *players { "permanents or players" } else { "permanents" })
            ))
        }
        ReplacementEffect::ModifyCounters {
            effects_only: false,
            kind: None,
            predicate,
            multiplier: 1,
            additional: 0,
            divisor: 2,
            who: Actor::Opponent,
            players,
            ..
        } => during(format!(
            "if an opponent would put one or more counters on {}, they put half that many of each of those kinds of counters on it instead, rounded down",
            predicate_description(predicate, if *players { "permanents or players" } else { "permanents" })
        )),
        ReplacementEffect::MultiplyTokens {
            multiplier,
            controlled_by,
            predicate,
        } => {
            let times = match multiplier {
                2 => "twice".to_string(),
                n => format!("{n} times"),
            };
            let whose = match affected {
                _ if !controlled_by.is_you() => "any player's".to_string(),
                ObjectSelector::Players(PlayerSelector::You) => "your".to_string(),
                _ => format!("{subject}'s"),
            };
            let tokens = predicate_description(predicate, "tokens");
            during(format!("if one or more {tokens} would be created under {whose} control, {times} that many of those tokens are created instead"))
        }
        _ => format!("{subject} has {}{until}", replacement.name()),
    }
}

/// A triggered ability as printed, naming `attached` where its subject is an
/// attachment's host.
pub(crate) fn triggered_ability_description(ability: &TriggeredAbility, attached: &str) -> String {
    let TriggeredAbility {
        condition,
        intervening_if,
        program,
    } = ability;
    // The ability names its own triggering object.
    let triggering = TriggerText::symbolic(triggering_noun(condition));
    let intervening = intervening_if
        .as_ref()
        .map(|c| format!(", if {}", condition_text_in(triggering, c)))
        .unwrap_or_default();
    format!(
        "{}{intervening}, {}",
        condition_description(condition, attached),
        trigger_program_description_in(triggering, program)
    )
}

pub(crate) fn state_based_action_description(action: StateBasedAction) -> &'static str {
    match action {
        StateBasedAction::LegendRule => "The legend rule",
        StateBasedAction::ZeroLoyalty => "The zero-loyalty rule",
        StateBasedAction::ZeroLife => "The zero-life rule",
    }
}

fn card_name_choice(filter: NameFilter) -> String {
    match filter.qualifier() {
        Some((article, kind)) => format!("Choose {article} {kind} card name"),
        None => "Choose a card name".into(),
    }
}

/// "Choose a creature type": the entry or resolution choice a program asks for.
pub(crate) fn value_choice_description(kind: &ValueChoiceKind) -> String {
    match kind {
        ValueChoiceKind::Color => "Choose a color".into(),
        ValueChoiceKind::CreatureType => "Choose a creature type".into(),
        ValueChoiceKind::LorwynCreatureType => "Choose a Lorwyn creature type".into(),
        ValueChoiceKind::CreatureTypes(names) => format!("Choose one of {}", names.join(", ")),
        ValueChoiceKind::CardName { filter } => card_name_choice(*filter),
        ValueChoiceKind::CardType => "Choose a card type".into(),
        ValueChoiceKind::NoncreatureCardType => "Choose a noncreature card type".into(),
        ValueChoiceKind::BasicLandType => "Choose a basic land type".into(),
        ValueChoiceKind::Opponent => "Choose an opponent".into(),
        ValueChoiceKind::Player => "Choose a player".into(),
        ValueChoiceKind::Number { min, max } => format!("Choose a number from {min} to {max}"),
        ValueChoiceKind::LifeToPay => "Choose an amount of life to pay".into(),
        ValueChoiceKind::PlayerCountersToPay(kind) => {
            format!("Choose an amount of {} counters to pay", kind.name())
        }
        ValueChoiceKind::ColorOrColorless => "Choose colorless or a color".into(),
        ValueChoiceKind::Parity => "Choose odd or even".into(),
        ValueChoiceKind::Riot => "Choose a +1/+1 counter or haste".into(),
        ValueChoiceKind::AnchorWord(words) => match words.as_slice() {
            [] => "Choose an anchor word".into(),
            [only] => format!("Choose {only}"),
            [first, second] => format!("Choose {first} or {second}"),
            many => format!(
                "Choose {}, or {}",
                many[..many.len() - 1].join(", "),
                many[many.len() - 1]
            ),
        },
    }
}

pub(crate) fn toward_words(toward: Toward) -> &'static str {
    match toward {
        Toward::Printed => "printed",
        Toward::Waterbend => "waterbend",
        Toward::Crew => "crew",
        Toward::Saddle => "saddle",
        Toward::Alternative => "alternative",
        Toward::Convoke => "convoke",
        Toward::Improvise => "improvise",
        Toward::Delve => "delve",
        Toward::Bargain => "bargain",
        Toward::Forage => "forage",
        Toward::Station => "station",
        Toward::GraveyardExile => "graveyard exile",
        Toward::Teamwork => "teamwork",
        Toward::Craft => "craft",
        Toward::LinkedExile => "linked exile",
        Toward::LinkedGraveyardExile => "linked graveyard exile",
        Toward::TapCreatureForMana => "tap creatures for mana",
        Toward::Casualty => "casualty",
        Toward::Conspire => "conspire",
        Toward::Harmonize => "harmonize",
        Toward::BeamMeUp => "beam me up",
        Toward::Ninjutsu => "ninjutsu",
        Toward::HandExile => "hand exile",
        Toward::Emerge => "emerge",
    }
}

pub(crate) fn play_keyword_words(keyword: PlayKeyword) -> &'static str {
    match keyword {
        PlayKeyword::Flashback => "flashback",
        PlayKeyword::Disturb => "disturb",
        PlayKeyword::Foretold => "foretold",
        PlayKeyword::Adventure => "adventure",
        PlayKeyword::Prepared => "prepared",
        PlayKeyword::Mayhem => "mayhem",
        PlayKeyword::Sneak => "sneak",
        PlayKeyword::Escape => "escape",
        PlayKeyword::Warp => "warp",
        PlayKeyword::Evoke => "evoke",
        PlayKeyword::Dash => "dash",
        PlayKeyword::Blitz => "blitz",
        PlayKeyword::Bestow => "bestow",
        PlayKeyword::Impending => "impending",
        PlayKeyword::Emerge => "emerge",
        PlayKeyword::Suspend => "suspend",
        PlayKeyword::Surge => "surge",
        PlayKeyword::Retrace => "retrace",
        PlayKeyword::Madness => "madness",
        PlayKeyword::AlternativeCost => "alternative",
        PlayKeyword::Aftermath => "aftermath",
        PlayKeyword::Plot => "plot",
        PlayKeyword::Harmonize => "harmonize",
        PlayKeyword::BeamMeUp => "beam me up",
    }
}

/// A chapter number as printed (CR 715.2a).
fn roman(chapter: u8) -> &'static str {
    match chapter {
        1 => "I",
        2 => "II",
        3 => "III",
        4 => "IV",
        5 => "V",
        6 => "VI",
        _ => "?",
    }
}

#[cfg(test)]
pub(crate) mod value_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cast_origin_agrees_with_the_caster() {
        let cast = |who| Condition::CastThisTurn {
            who,
            spell: CardPredicate::default(),
            from_hand: true,
        };
        assert_eq!(
            condition_text("this", &Condition::not(cast(Actor::You))),
            "you haven't cast a spell from your hand this turn"
        );
        assert_eq!(
            condition_text("this", &cast(Actor::Opponent)),
            "an opponent has cast a spell from their hand this turn"
        );
    }

    #[test]
    fn mana_symbols_combine_restricted_and_ordinary_pips_in_color_order() {
        use crate::state::mana::ManaRestriction;
        let mut mana =
            Mana::restricted_to(ManaRestriction::ExceptNonartifactSpells, [1, 0, 1, 0, 0, 2]);
        mana.mana = [1, 1, 0, 1, 1, 0];
        assert_eq!(mana_symbols(&mana), "{W}{W}{U}{B}{R}{G}{C}{C}");
        assert_eq!(mana_symbols(&Mana::default()), "");
    }

    #[test]
    fn dungeon_room_text_names_the_dungeon_and_room() {
        use crate::state::dungeon::DungeonId::LostMineOfPhandelver as lost_mine;
        let entrance = "Cave Entrance";
        assert_eq!(
            effect_description(
                TriggerText::symbolic("permanent"),
                &Effect::EnterRoom {
                    dungeon: lost_mine,
                    room: 0
                }
            )
            .unwrap(),
            format!("Enter Lost Mine of Phandelver ({entrance})")
        );
        let program = Program::Effects(vec![Effect::VentureIntoTheDungeon]);
        let rule = TriggerRule {
            event: TriggerCarrier::DungeonRoom(lost_mine, 0),
            intervening_if: None,
            program: &program,
        };
        let text = trigger_description(None, "Player", rule, None, 0, 0);
        assert!(
            text.starts_with(&format!("Lost Mine of Phandelver — {entrance}: ")),
            "{text}"
        );
        assert!(!text.starts_with("Player"), "{text}");
    }

    #[test]
    fn player_grants_have_one_subject_and_duration() {
        let grant = |ability| {
            continuous_description(
                &ObjectSelector::you(),
                &Modification::GrantStatic(Box::new(ability)),
                EffectDuration::EndOfTurn,
            )
        };
        assert_eq!(
            grant(StaticAbility::Protection(SourceQuality::Everything)),
            "You gain protection from everything until end of turn"
        );
        assert_eq!(
            grant(StaticAbility::LookAtLibraryTop),
            "You may look at the top card of your library any time until end of turn"
        );
    }

    #[test]
    fn player_scoped_cant_block_reads_as_the_creatures_that_player_controls() {
        let restrict = |affected: ObjectSelector| {
            continuous_description(
                &affected,
                &Modification::Restriction(Restriction::CantBlock),
                EffectDuration::EndOfTurn,
            )
        };
        assert_eq!(
            restrict(ObjectSelector::Target(Some(Box::new(TargetSpec::player())))),
            "Creatures target player controls can't block until end of turn"
        );
        assert_eq!(
            restrict(ObjectSelector::Players(PlayerSelector::EachOpponent)),
            "Creatures each opponent controls can't block until end of turn"
        );
        assert_eq!(
            restrict(ObjectSelector::you()),
            "Creatures you control can't block until end of turn"
        );
    }

    #[test]
    fn granted_activated_abilities_read_as_printed() {
        let grant = |ability| {
            continuous_description(
                &ObjectSelector::This,
                &Modification::GrantActivated(Box::new(ability)),
                EffectDuration::EndOfTurn,
            )
        };
        let embalm = grant(ActivatedAbilityDefinition::embalm(ManaCost::parse(
            "{2}{R}",
        )));
        assert!(
            embalm.starts_with("This gains ‘{2}{R}, Exile this: "),
            "{embalm}"
        );
        assert!(
            embalm.ends_with(
                ". Activate only from your graveyard. Activate only as a sorcery’ until end of turn"
            ),
            "{embalm}"
        );
        assert_eq!(
            grant(ActivatedAbilityDefinition::default()),
            "This gains ‘{0}: Do nothing’ until end of turn"
        );
    }

    #[test]
    fn activated_ability_costs_and_riders_are_all_stated() {
        let ability = ActivatedAbilityDefinition {
            costs: vec![
                PaymentCost::source(How::Tapped),
                PaymentCost::Loyalty(crate::state::card::LoyaltyCost::Fixed(-2)),
                PaymentCost::Life(2),
                PaymentCost::Sacrifice(crate::state::card::SacrificeCost {
                    count: 1,
                    predicate: CardPredicate::default(),
                    another: true,
                    attached_to_source: false,
                    distinct_names: false,
                }),
            ],
            cost_modifications: vec![CostModification::reduce(
                CostSubject::This,
                EffectValue::Fixed(1),
            )]
            .into_boxed_slice(),
            mana_cost: ManaCost::parse("{3}"),
            waterbend: true,
            x_min: 1,
            cant_be_copied: true,
            restrictions: ActivationRestrictions {
                exhaust: true,
                once_each_turn: true,
                ..Default::default()
            },
            effects: vec![Effect::draw_cards(1.into())].into(),
            ..Default::default()
        };
        assert_eq!(
            activated_ability_description(&ability),
            "Exhaust — Waterbend {3}, {T}, [−2], Pay 2 life, Sacrifice another permanent: \
             Draw a card. This ability costs {1} less to activate. X can't be 0. \
             This ability can't be copied. Activate only once each turn"
        );
    }

    #[test]
    fn shared_activation_reads_as_any_player_may_activate() {
        let ability = ActivatedAbilityDefinition {
            mana_cost: ManaCost::parse("{2}"),
            restrictions: ActivationRestrictions {
                any_player_may_activate: true,
                ..Default::default()
            },
            effects: vec![Effect::draw_cards(1.into())].into(),
            ..Default::default()
        };
        assert!(activated_ability_description(&ability)
            .ends_with("Any player may activate this ability"));
    }

    #[test]
    fn a_cost_paid_from_among_many_never_reads_as_each() {
        let printed = |name: &str| {
            use crate::state::walk::{Visitor, Walk};
            struct Costs(Vec<String>);
            impl Visitor for Costs {
                fn node(&mut self, node: &dyn std::any::Any) {
                    if let Some(
                        cost @ (PaymentCost::Exile { .. } | PaymentCost::RemoveCounters { .. }),
                    ) = node.downcast_ref()
                    {
                        self.0.push(printed_cost_description(cost));
                    }
                }
            }
            let mut costs = Costs(Vec::new());
            default_content_pack()
                .definitions()
                .find(|definition| definition.printed.name == name)
                .unwrap()
                .printed
                .walk(&mut costs);
            costs.0.join("; ")
        };
        assert_eq!(
            printed("Dollhouse of Horrors"),
            "Exile a creature card in your graveyard"
        );
        assert_eq!(
            printed("Hopeful Initiate"),
            "Remove 2 +1/+1 counters from among creatures you control"
        );
    }

    #[test]
    fn a_five_color_mana_choice_reads_as_any_color() {
        let describe = |effect| {
            activated_ability_description(&ActivatedAbilityDefinition {
                costs: vec![PaymentCost::source(How::Tapped)],
                effects: vec![effect].into(),
                ..Default::default()
            })
        };
        assert_eq!(
            describe(Effect::any_color_mana()),
            "{T}: Add one mana of any color"
        );
        assert_eq!(
            describe(Effect::mana_choice(["W", "U"].map(Mana::parse))),
            "{T}: Choose one — Add {W}; or Add {U}"
        );
    }

    #[test]
    fn every_authored_activated_grant_is_readable() {
        use crate::state::walk::{Visitor, Walk};
        struct Grants(Vec<String>);
        impl Visitor for Grants {
            fn node(&mut self, node: &dyn std::any::Any) {
                if let Some(Modification::<EffectValue>::GrantActivated(ability)) =
                    node.downcast_ref()
                {
                    self.0.push(activated_ability_description(ability));
                }
                if let Some(CopyException::<EffectValue>::GrantActivated(ability)) =
                    node.downcast_ref()
                {
                    self.0.push(activated_ability_description(ability));
                }
            }
        }
        let mut grants = Grants(Vec::new());
        for definition in default_content_pack().definitions() {
            definition.printed.walk(&mut grants);
        }
        assert!(!grants.0.is_empty());
        for text in grants.0 {
            assert!(
                text.contains(':') && !text.contains(" { ") && !text.contains("Definition"),
                "{text}"
            );
        }
    }

    #[test]
    fn printed_programs_keep_subjects_and_counts_across_clauses() {
        let catalog = default_content_pack();
        let face = |name: &str| {
            &catalog
                .definition(catalog.definition_id(name).unwrap())
                .unwrap()
                .printed
        };
        for (name, expected) in [
            ("Common Goal", "The targets of clause 1 deal X damage"),
            (
                "Seize Opportunity",
                "You may play them until the end of your next turn",
            ),
            (
                "Vulcan Mind-Meld",
                "You may look at them for as long as they remain exiled. You may play them",
            ),
            ("Eerie Ultimatum", "any number of"),
        ] {
            let text = effects_description(&face(name).spell_effects.selected(&[0]));
            assert!(text.contains(expected), "{name}: {text}");
            assert!(!text.contains("If none chosen: Do nothing"), "{text}");
        }
        let meek = activated_ability_description(&face("Meek Attack").activated_abilities[0]);
        assert!(meek.contains("It gains haste"), "{meek}");
        let tersa = face("Tersa Lightshatter");
        let text = trigger_description(
            Some(tersa),
            "",
            tersa.abilities[1].trigger_rule(),
            None,
            0,
            0,
        );
        assert!(
            text.contains("Choose a card at random from your graveyard"),
            "{text}"
        );
        assert!(!text.contains("If none"), "{text}");

        let raffi = face("Commander Raffi Musiker");
        let text = trigger_description(
            Some(raffi),
            "",
            raffi.abilities[0].trigger_rule(),
            Some(&[1]),
            0,
            0,
        );
        assert!(text.contains("You lose 2 life"), "{text}");
        let armor = activated_ability_description(&face("Iron Man Armor").activated_abilities[1]);
        assert!(armor.contains("this isn't a creature"), "{armor}");
    }

    #[test]
    fn play_permission_follows_the_most_recent_move() {
        let mut effects = Effect::exile_top_to_play(2, PlayDuration::ThisTurn);
        effects.extend(Effect::exile_top_to_play(1, PlayDuration::ThisTurn));
        let text = effects_description(&effects);
        assert!(text.contains("You may play them this turn"), "{text}");
        assert!(text.ends_with("You may play it this turn"), "{text}");
    }

    #[test]
    fn plural_moves_keep_agreement_across_continuous_effects() {
        let text = effects_description(&[
            Effect::exile(ObjectSelector::LibraryTop(Box::new(EffectValue::Fixed(2)))),
            Effect::ApplyContinuous {
                affected: ObjectSelector::Moved,
                modification: Modification::AddKeywords(Keywords::of(&[Keyword::Haste])),
                duration: EffectDuration::Indefinite,
            },
            Effect::ApplyContinuous {
                affected: ObjectSelector::Moved,
                modification: Modification::ModifyPt {
                    power: EffectValue::Fixed(1),
                    toughness: EffectValue::Fixed(1),
                },
                duration: EffectDuration::EndOfTurn,
            },
        ]);
        assert!(
            text.contains("They gain haste. They get +1/+1 until end of turn"),
            "{text}"
        );
    }

    #[test]
    fn dynamic_pumps_share_a_variable_across_opposite_signs() {
        let value = EffectValue::ChosenNumber;
        let text = modification_sentence(
            TriggerText::symbolic("creature"),
            "This",
            &ObjectSelector::This,
            &Modification::ModifyPt {
                power: value.clone(),
                toughness: value.negated(),
            },
            EffectDuration::EndOfTurn,
        );
        assert_eq!(
            text,
            "This gets +X/-X until end of turn, where X is the chosen number"
        );
    }

    #[test]
    fn searching_up_to_the_whole_library_reads_as_any_number() {
        let face = &default_content_pack()
            .definitions()
            .find(|row| row.registry_name() == "Andromedan Automatons")
            .unwrap()
            .printed;
        let rule = face.abilities[0].trigger_rule();
        let text = trigger_description(Some(face), &face.name, rule, None, 0, 0);
        assert!(
            text.contains("any number of cards named Andromedan Automatons from your library"),
            "{text}"
        );
    }

    #[test]
    fn taking_a_card_from_any_graveyard_reads_as_taking_control() {
        let reanimate = |name: &str| {
            let face = &default_content_pack()
                .definitions()
                .find(|row| row.registry_name() == name)
                .unwrap()
                .printed;
            let rule = face.abilities[0].trigger_rule();
            trigger_description(Some(face), name, rule, None, 0, 0)
        };
        assert!(reanimate("Coalstoke Gearhulk")
            .contains("onto the battlefield under your control with a finality counter"));
    }

    #[test]
    fn amounts_inside_a_target_clause_name_its_target() {
        let power = ObjectSelector::Target(None).property(ObjectProperty::Power, Aggregate::Sum);
        let clause = Effect::TargetClause {
            requirement: Box::new(TargetRequirement::one(TargetSpec::creature())),
            effects: vec![Effect::DrawCards {
                who: PlayerSelector::You,
                count: power,
            }],
        };
        let description = effects_description(&[clause]);
        assert!(
            description.ends_with("Draw target creature's power cards"),
            "{description}"
        );
    }

    #[test]
    fn counter_unless_pays_names_what_it_counters() {
        let counter = |what| {
            effects_description(&[Effect::CounterUnlessPays {
                what,
                cost: Box::new(PaymentCost::Mana(ManaCost::parse("{1}"))),
                x: None,
                exile_if: None,
                if_paid: Vec::new(),
            }])
        };
        let targeted = counter(ObjectSelector::target(TargetSpec::spell()));
        assert!(
            targeted.starts_with("Counter target spell unless its controller pays"),
            "{targeted}"
        );
        let triggering = counter(ObjectSelector::Triggering);
        assert!(triggering.starts_with("Counter that"), "{triggering}");
    }

    #[test]
    fn ward_text_names_the_triggering_spell_or_ability() {
        let becomes_targeted = |spell, abilities_only| TriggerCondition::BecomesTargeted {
            subject: TriggerSubject::This,
            by: Actor::Opponent,
            spell,
            players: None,
            abilities_only,
            spells: false,
            first_this_turn: false,
        };
        let ward = [Effect::CounterUnlessPays {
            what: ObjectSelector::Triggering,
            cost: Box::new(PaymentCost::Mana(ManaCost::parse("{2}"))),
            x: None,
            exile_if: None,
            if_paid: Vec::new(),
        }];
        let text = |condition: TriggerCondition| {
            effects_description_in(TriggerText::symbolic(triggering_noun(&condition)), &ward)
        };
        assert!(text(becomes_targeted(None, false))
            .starts_with("Counter that spell or ability unless its controller pays"),);
        assert!(text(becomes_targeted(None, true)).starts_with("Counter that ability unless"));
        assert!(
            text(becomes_targeted(Some(CardPredicate::default()), false))
                .starts_with("Counter that spell unless its controller pays")
        );
        let TriggeredAbility {
            condition, program, ..
        } = TriggeredAbility::ward(PaymentCost::Mana(ManaCost::parse("{2}")));
        assert_eq!(program, ward.to_vec().into());
        assert!(text(condition).starts_with("Counter that spell or ability unless"));
    }

    #[test]
    fn exile_named_description_names_its_player() {
        let text = effects_description(&[Effect::ExileNamed {
            name: "Bolt".into(),
            player: PlayerSelector::EachOpponent,
            count: None,
            draw_for_hand_exiled: false,
        }]);
        assert!(text.contains("of each opponent"), "{text}");
    }

    #[test]
    fn loss_protection_description_addresses_the_affected_player() {
        let describe = |affected| {
            continuous_description(
                &affected,
                &Modification::CantLoseAndOpponentsCantWin,
                EffectDuration::EndOfTurn,
            )
        };
        let you = describe(ObjectSelector::you());
        assert_eq!(
            you,
            "You can't lose the game and your opponents can't win the game until end of turn"
        );
        assert_eq!(
            describe(ObjectSelector::Players(PlayerSelector::EachOpponent)),
            "Each opponent can't lose the game and their opponents can't win the game until end of turn"
        );
    }

    /// A bare land subtype reads "Islandwalk" so policy facts keep the subtype
    /// (CR 702.14a); other qualities keep their land noun.
    #[test]
    fn landwalk_names_a_bare_subtype_as_one_word() {
        assert_eq!(
            landwalk_description(&CardPredicate::subtype("Island")),
            "Islandwalk"
        );
        assert!(landwalk_description(
            &CardPredicate::subtype("Island").and_not(CardPredicate::token())
        )
        .ends_with("landwalk"));
    }

    #[test]
    fn predicate_description_keeps_idiomatic_and_compound_exclusions() {
        let valkyries_call = CardPredicate::creature()
            .and_not(CardPredicate::token())
            .and_not(CardPredicate::subtype("Angel"));
        assert_eq!(
            predicate_description(&valkyries_call, "permanent"),
            "nontoken non-Angel creature"
        );
        let nonbasic_land = CardPredicate::nonbasic_land();
        assert_eq!(
            predicate_description(&nonbasic_land, "permanent"),
            "nonbasic land"
        );
        let ground_creature =
            CardPredicate::creature().and_not(CardPredicate::keyword(Keyword::Flying));
        assert_eq!(
            predicate_description(&ground_creature, "permanent"),
            "creature without flying"
        );
        let unrelated = CardPredicate::excluding(
            CardPredicate::creature().with(|fields| fields.keyword = Some(Keyword::Flying)),
        );
        assert_eq!(
            predicate_description(&unrelated, "permanent"),
            "not (flying creature) permanent"
        );
    }

    #[test]
    fn behold_description_leads_with_the_article() {
        for (subtype, wanted) in [("Dragon", "a Dragon"), ("Elf", "an Elf")] {
            assert_eq!(
                behold_description(&CardPredicate::subtype(subtype), 1, false),
                format!("Behold {wanted}")
            );
        }
    }

    #[test]
    fn predicate_description_names_exact_costs() {
        let predicate: CardPredicate = serde_json::from_value(serde_json::json!({
            "card_type": "Artifact",
            "any_of": [{"mana_cost": ManaCost::parse("{0}")}, {"mana_cost": ManaCost::parse("{1}")}],
        })).unwrap();
        assert_eq!(
            predicate_description(&predicate.any_of()[0], "card"),
            "card with mana cost {0}"
        );
        let description = predicate_description(&predicate, "card");
        assert!(
            description.contains("with mana cost {0}")
                && description.contains("with mana cost {1}"),
            "{description}"
        );
    }

    #[test]
    fn predicate_description_names_the_mana_symbol() {
        let predicate =
            CardPredicate::noncreature().with(|fields| fields.has_mana_symbol = Some(Color::Blue));
        assert_eq!(
            predicate_description(&predicate, "spell"),
            "noncreature spell with one or more blue mana symbols in its mana cost"
        );
    }

    #[test]
    fn teamwork_taps_read_as_printed() {
        let tapped = TriggerCondition::BecomesTapped {
            subject: TriggerSubject::This,
            toward: Some(Toward::Teamwork),
            per: managym_state::ability::Per::Object,
            first_this_turn: false,
            by: managym_state::ability::Actor::AnyPlayer,
        };
        assert!(condition_description(&tapped, "it").ends_with("to pay a teamwork cost"));
        let by_you = TriggerCondition::BecomesTapped {
            subject: TriggerSubject::This,
            toward: None,
            per: managym_state::ability::Per::Object,
            first_this_turn: false,
            by: managym_state::ability::Actor::You,
        };
        assert_eq!(condition_description(&by_you, "it"), "When you tap this");
        let by_opponent_batch = TriggerCondition::BecomesTapped {
            subject: TriggerSubject::This,
            toward: None,
            per: managym_state::ability::Per::Batch,
            first_this_turn: false,
            by: managym_state::ability::Actor::Opponent,
        };
        assert!(condition_description(&by_opponent_batch, "it")
            .starts_with("Whenever an opponent taps "));
    }

    #[test]
    fn conditional_spell_modes_name_the_actual_additional_cost() {
        let catalog = default_content_pack();
        let face = |name: &str| {
            &catalog
                .definition(catalog.definition_id(name).unwrap())
                .unwrap()
                .printed
        };
        for (name, rider) in [
            ("Tear Asunder", "If it was kicked, instead"),
            ("Into the Flood Maw", "If its gift was promised, instead"),
            ("Galadriel's Dismissal", "If it was kicked, instead"),
            ("Highly Illogical", "If it was kicked, instead"),
            ("Mirror Universe Intrusion", "If it was kicked, instead"),
            ("Cruel Alliance", "If it was cast using teamwork, instead"),
            (
                "Atlantis Attacks",
                "If it was cast using teamwork, choose all of them instead",
            ),
            (
                "Pyrrhic Strike",
                "If it was cast with its optional cost paid, choose all of them instead",
            ),
        ] {
            let spell = face(name);
            let text = conditional_spell_modes(spell, spell.kicked_cost().unwrap()).unwrap();
            assert!(text.contains(rider), "{name}: {text}");
            assert_eq!(text.contains("teamwork"), rider.contains("teamwork"));
        }

        let tear = face("Tear Asunder");
        let mut spell = PrintedCharacteristics::clone(tear);
        let surcharge = AdditionalCost::FlashSurcharge(PaymentCost::Mana(ManaCost::default()));
        spell.additional_costs.insert(0, surcharge.clone());
        assert!(conditional_spell_modes(&spell, &surcharge).is_none());
        assert!(
            conditional_spell_modes(&spell, spell.kicked_cost().unwrap())
                .unwrap()
                .contains("If it was kicked")
        );
        for (cost, clause) in [
            (AdditionalCost::Bargain, "If it was bargained"),
            (
                AdditionalCost::Entwine(PaymentCost::Mana(ManaCost::default())),
                "If it was entwined",
            ),
        ] {
            assert!(conditional_spell_modes(&spell, &cost)
                .unwrap()
                .contains(clause));
        }

        if let Program::Modes(rule) = &mut spell.spell_effects {
            rule.when_kicked = None;
        }
        assert!(conditional_spell_modes(&spell, spell.kicked_cost().unwrap()).is_none());
    }

    #[test]
    fn anonymous_conditional_spell_modes_do_not_assume_teamwork() {
        let program = Program::Modes(Box::new(Modes {
            modes: vec![Vec::new(), Vec::new()],
            when_kicked: Some(WhenKicked::ChooseAll),
            ..Default::default()
        }));
        assert!(program_description(&program)
            .ends_with("If an optional additional cost was paid, choose all of them instead"));
    }

    /// Consign to Memory and Mind Twist read as printed, with X in the
    /// announced-value wording every X spell uses.
    #[test]
    fn stack_kind_targets_and_random_discard_read_as_printed() {
        let consign = Effect::Counter {
            what: ObjectSelector::target(TargetSpec {
                objects: crate::state::ability::ObjectClause::spell_matching(
                    CardPredicate::colorless(),
                ),
                ..TargetSpec::ability_matching(StackAbilityKind::Triggered)
            }),
            exile_if: None,
            to: None,
        };
        let mind_twist = Effect::discard_at_random(
            ObjectSelector::ZoneOf {
                player: PlayerSelector::target(TargetSpec::player()),
                zone: ZoneType::Hand,
            },
            EffectValue::X,
        );
        let demon = Effect::discard_at_random(ObjectSelector::Zone(ZoneType::Hand), 1);
        for (effect, text) in [
            (
                consign,
                "Counter target triggered ability or colorless spell",
            ),
            (
                mind_twist,
                "target player discards the announced value of X cards at random",
            ),
            (demon, "Discard a card at random"),
        ] {
            assert_eq!(effects_description(&[effect]), text);
        }
    }

    #[test]
    fn zone_of_and_library_top_of_read_possessively() {
        let zone = |player| ObjectSelector::ZoneOf {
            player,
            zone: ZoneType::Graveyard,
        };
        let top = ObjectSelector::LibraryTopOf {
            player: PlayerSelector::You,
            count: Box::new(EffectValue::Fixed(2)),
        };
        let text = |what| effects_description(&[Effect::exile(what)]);
        assert_eq!(
            text(zone(PlayerSelector::TargetClause(0))),
            "Exile target player's graveyard"
        );
        assert_eq!(
            text(zone(PlayerSelector::EachOpponent)),
            "Exile each opponent's graveyard"
        );
        assert_eq!(
            text(ObjectSelector::LibraryTopOf {
                player: PlayerSelector::TargetClause(0),
                count: Box::new(EffectValue::Fixed(1)),
            }),
            "Exile the top card of target player's library"
        );
        assert!(text(top).contains("cards of your library"));
    }

    #[test]
    fn restricted_mana_says_only_for_a_positive_class_and_not_an_exclusion() {
        use crate::state::mana::{ManaRestriction, ManaRestriction::ExceptSpellsFromHand};
        let colorless = [0, 0, 0, 0, 0, 1];
        assert_eq!(
            mana_description(&Mana::restricted_to(ExceptSpellsFromHand, colorless)),
            "{C} (anything but spells from hand)"
        );
        assert!(mana_description(&Mana::restricted_to(
            ManaRestriction::spell(["Lesson"]),
            colorless
        ))
        .ends_with(" only)"));
    }

    /// Revenge of the Rats and Dread Summons create tapped tokens for a
    /// counted X; the entry condition survives every count form.
    #[test]
    fn token_creation_keeps_its_entry_condition_in_every_count_form() {
        let create = |count: EffectValue, tapped: bool, tapped_and_attacking: bool| {
            effects_description(&[Effect::CreateToken {
                token: "token.black_rat".into(),
                count,
                tapped_and_attacking,
                tapped,
                base_pt: None,
                attach_to: None,
                attacking: false,
                blocking: None,
            }])
        };
        let counted = || ObjectSelector::graveyard(Actor::You, CardPredicate::creature()).count();
        assert_eq!(
            create(counted(), true, false),
            "Create X tapped Rat tokens, where X is the number of creature cards in your graveyard"
        );
        assert_eq!(
            create(counted(), false, true),
            "Create X Rat tokens tapped and attacking, where X is the number of creature cards in your graveyard"
        );
        assert_eq!(
            create(EffectValue::Fixed(1), true, false),
            "Create 1 tapped Rat token"
        );
        assert_eq!(
            create(EffectValue::Fixed(2), false, true),
            "Create 2 Rat tokens tapped and attacking"
        );
    }

    #[test]
    fn distinct_name_threshold_describes_the_required_permanents() {
        let condition = Condition::ControlsDistinctNamesAtLeast {
            count: 10,
            predicate: CardPredicate::subtype("Gate"),
            split_names: false,
        };
        assert_eq!(
            condition_text("permanent", &condition),
            "you control 10 or more Gate permanents with different names"
        );
    }

    #[test]
    fn split_name_threshold_describes_unlocked_doors() {
        let condition = Condition::ControlsDistinctNamesAtLeast {
            count: 8,
            predicate: CardPredicate::subtype("Room"),
            split_names: true,
        };
        assert_eq!(
            condition_text("permanent", &condition),
            "8 or more different names among the unlocked doors of Room permanents you control"
        );
    }

    #[test]
    fn comparisons_read_as_prose() {
        let lands =
            ObjectSelector::each_you_control(CardPredicate::card_type(CardType::Land)).count();
        let life = EffectValue::player(PlayerSelector::You, PlayerQuantity::LifeTotal);
        let drawn = EffectValue::this_turn_count(PlayerSelector::You, TurnCount::CardsDrawn);
        let cases = [
            (Condition::at_least(lands, 4), "you control 4 or more lands"),
            (
                Condition::at_least(life, 40),
                "your life total is at least 40",
            ),
            (
                Condition::at_least(
                    ObjectSelector::This.property(
                        crate::state::ability::ObjectProperty::Counters(CounterKind::Quest),
                        crate::state::ability::Aggregate::Sum,
                    ),
                    4,
                ),
                "this has 4 or more quest counters",
            ),
            (
                Condition::compare(drawn, CompareOp::Gt, 1),
                "you drew 2 or more cards this turn",
            ),
        ];
        for (condition, text) in cases {
            assert_eq!(condition_text("permanent", &condition), text);
        }
    }

    #[test]
    fn turn_entry_thresholds_keep_indefinite_articles_and_raid_wording() {
        for (condition, expected) in [
            (Condition::attacked_this_turn(), "you attacked this turn"),
            (
                Condition::attacked_with_this_turn(CardPredicate::creature()),
                "you attacked with a creature this turn",
            ),
            (
                Condition::permanent_entered_this_turn(CardPredicate::land()),
                "a land entered the battlefield under your control this turn",
            ),
            (
                Condition::at_least(
                    EffectValue::PermanentsEnteredThisTurn {
                        predicate: Box::new(CardPredicate::creature()),
                        another: true,
                        except_triggering: false,
                    },
                    1,
                ),
                "another creature entered the battlefield under your control this turn",
            ),
        ] {
            assert_eq!(condition_text("permanent", &condition), expected);
        }
    }

    #[test]
    fn this_turn_thresholds_keep_their_printed_wording() {
        let cases = [
            (
                PlayerSelector::You,
                TurnCount::LifeGained,
                3,
                "you gained 3 or more life this turn",
            ),
            (
                PlayerSelector::EachOpponent,
                TurnCount::LifeLost,
                2,
                "an opponent lost 2 or more life this turn",
            ),
            // Boarded Window.
            (
                PlayerSelector::You,
                TurnCount::DamageTaken,
                4,
                "you were dealt 4 or more damage this turn",
            ),
            (
                PlayerSelector::You,
                TurnCount::LoyaltyActivations,
                1,
                "you activated a loyalty ability this turn",
            ),
            (
                PlayerSelector::You,
                TurnCount::CardsDiscarded,
                1,
                "you discarded a card this turn",
            ),
            (
                PlayerSelector::You,
                TurnCount::CardsFromLibraryToGraveyard,
                2,
                "2 or more cards were put into your graveyard from your library this turn",
            ),
            (
                PlayerSelector::EachOpponent,
                TurnCount::CreaturesExiled,
                2,
                "2 or more creatures were exiled from the battlefield under an opponent's control this turn",
            ),
            (
                PlayerSelector::EachPlayer,
                TurnCount::CreaturesDied,
                1,
                "a creature died this turn",
            ),
            (
                PlayerSelector::You,
                TurnCount::CardsDrawn,
                2,
                "you drew 2 or more cards this turn",
            ),
            (
                PlayerSelector::You,
                TurnCount::PermanentsSacrificed,
                3,
                "you sacrificed 3 or more permanents this turn",
            ),
            // Sigardian Paladin.
            (
                PlayerSelector::You,
                TurnCount::PlusOneCountersPutOnCreatures,
                1,
                "you put one or more +1/+1 counters on a creature this turn",
            ),
            // Darklight Phoenix.
            (
                PlayerSelector::EachPlayer,
                TurnCount::CreaturesDied,
                2,
                "2 or more creatures died this turn",
            ),
            (
                PlayerSelector::TargetClause(0),
                TurnCount::CardsDrawn,
                2,
                "the number of cards drawn this turn by target player is at least 2",
            ),
        ];
        for (who, count, at_least, text) in cases {
            let condition = Condition::this_turn_at_least(who, count, at_least);
            assert_eq!(condition_text("permanent", &condition), text);
        }
        let gained_any = Condition::Compare {
            left: Box::new(EffectValue::this_turn_count(
                PlayerSelector::You,
                TurnCount::LifeGained,
            )),
            op: CompareOp::Gt,
            right: Box::new(EffectValue::Fixed(0)),
        };
        assert_eq!(
            condition_text("permanent", &gained_any),
            "you gained life this turn"
        );
        assert_eq!(
            value_description(
                TriggerText::symbolic("permanent"),
                &EffectValue::this_turn_count(PlayerSelector::You, TurnCount::PermanentsSacrificed),
            ),
            "the number of permanents you have sacrificed this turn"
        );
    }

    #[test]
    fn whole_hand_discards_read_as_sentences() {
        let text = |who| effects_description(&[Effect::DiscardHand { who }]);
        assert_eq!(text(PlayerSelector::You), "Discard your hand");
        assert_eq!(
            text(PlayerSelector::EachPlayer),
            "Each player discards their hand"
        );
    }

    #[test]
    fn trigger_descriptions_fill_one_template_per_event() {
        let mut exile_card = TriggerCondition::casts(Actor::You, CardPredicate::default())
            .from_zone(ZoneType::Exile);
        if let TriggerCondition::Casts { card_only, .. } = &mut exile_card {
            *card_only = true;
        }
        let cases = [
            (exile_card, "Whenever you cast a card from exile"),
            (
                TriggerCondition::PlaysLand {
                    who: Actor::You,
                    min_nth: Some(2),
                    predicate: CardPredicate::default(),
                    another: false,
                    played_from: None,
                    outside_hand: false,
                },
                "Whenever you play a land, if it wasn't the first land you played this turn",
            ),
            (
                TriggerCondition::Blocks {
                    subject: TriggerSubject::This,
                    attacker: None,
                },
                "Whenever this blocks",
            ),
            (
                TriggerCondition::Blocks {
                    subject: TriggerSubject::This,
                    attacker: Some(CardPredicate::default()),
                },
                "Whenever this blocks a creature",
            ),
            (
                TriggerCondition::BecomesBlocked {
                    subject: TriggerSubject::This,
                    by: None,
                },
                "Whenever this becomes blocked",
            ),
            (
                TriggerCondition::BecomesBlocked {
                    subject: TriggerSubject::This,
                    by: Some(CardPredicate::default().with(|fields| fields.colors_any = vec![Color::White])),
                },
                "Whenever this becomes blocked by a white creature",
            ),
            (
                TriggerCondition::Casts {
                    owner: Default::default(),
                    targets: SpellTargetFilter::Any,
                    who: Actor::Opponent,
                    predicate: CardPredicate::creature(),
                    nth: Some(2),
                    min_nth: None,
                    cast_from: None,
                    cast_outside_hand: false,
                    card_only: false,
                    not_owned_by_caster: false,
                    modal: false,
                },
                "Whenever an opponent casts their second creature spell each turn",
            ),
            (
                TriggerCondition::casts(Actor::You, CardPredicate::default()),
                "Whenever you cast a spell",
            ),
            (
                TriggerCondition::casts(Actor::You, CardPredicate::default())
                    .from_zone(ZoneType::Exile),
                "Whenever you cast a spell from exile",
            ),
            (
                TriggerCondition::Draws {
                    except_first_in_draw_step: false,
                    who: Actor::You,
                    nth: Some(2),
                    player_condition: None,
                },
                "Whenever you draw your second card each turn",
            ),
            (
                TriggerCondition::Draws { who: Actor::Opponent, nth: None, player_condition: None, except_first_in_draw_step: true },
                "Whenever an opponent draws a card except the first one they draw in each of their draw steps",
            ),
            (
                TriggerCondition::beginning_of(TurnStep::Draw, Actor::AnyPlayer),
                "At the beginning of each player's draw step",
            ),
            (
                TriggerCondition::Performs {
                    who: Actor::Opponent,
                    any_of: vec![KeywordAction::Search],
                },
                "Whenever an opponent searches their library",
            ),
            (
                TriggerCondition::Performs {
                    who: Actor::You,
                    any_of: KeywordAction::BENDING.to_vec(),
                },
                "Whenever you waterbend, earthbend, firebend, or airbend",
            ),
            (
                TriggerCondition::PutIntoGraveyard {
                    whose: Actor::Opponent,
                    predicate: CardPredicate::default(),
                    except_from: None,
                    per: managym_state::ability::Per::Object,
                },
                "Whenever a card is put into an opponent's graveyard from anywhere",
            ),
            (
                TriggerCondition::DealsCombatDamage {
                    subject: TriggerSubject::you_control(CardPredicate::subtype("Ally")),
                    to: Some(Actor::AnyPlayer),
                    per: Per::Batch,
                },
                "Whenever one or more Ally creatures you control deal combat damage to a player",
            ),
            (
                TriggerCondition::DealsCombatDamage {
                    subject: TriggerSubject::you_control(CardPredicate::creature()),
                    to: Some(Actor::AnyPlayer),
                    per: Per::Batch,
                },
                "Whenever one or more creatures you control deal combat damage to a player",
            ),
            (
                TriggerCondition::DealsCombatDamage {
                    subject: TriggerSubject::any(CardPredicate::creature()),
                    to: Some(Actor::You),
                    per: Per::Object,
                },
                "Whenever a creature deals combat damage to you",
            ),
            (
                TriggerCondition::attacks(
                    TriggerSubject::you_control(CardPredicate::creature()),
                    Per::Batch,
                ),
                "Whenever one or more creatures you control attack",
            ),
            (
                TriggerCondition::Attacks {
                    subject: TriggerSubject::you_control(CardPredicate::creature()),
                    per: Per::Object,
                    attackers: AttackSize::Alone,
                    attacked: Actor::AnyPlayer,
                    attacked_kind: Default::default(),
                    nth: None,
                },
                "Whenever a creature you control attacks alone",
            ),
            (
                TriggerCondition::AttacksUnblocked { subject: TriggerSubject::This, per: Per::Object, attacked: Actor::AnyPlayer, attacked_kind: Default::default() },
                "Whenever this attacks and isn't blocked",
            ),
            (
                TriggerCondition::Sacrificed {
                    subject: TriggerSubject::another_you_control(CardPredicate::default()),
                    per: Per::Object,
                },
                "Whenever another permanent you control is sacrificed",
            ),
            (
                TriggerCondition::dies(TriggerSubject::matching(
                    Actor::Opponent,
                    CardPredicate::creature(),
                    false,
                )),
                "When a creature an opponent controls dies",
            ),
            (
                TriggerCondition::PutsCountersOn {
                    players: false,
                    first_this_turn: false,
                    who: Actor::Opponent,
                    kind: Some(CounterKind::PlusOnePlusOne),
                    subject: TriggerSubject::any(CardPredicate::creature()),
                    per: managym_state::ability::Per::Object,
                },
                "Whenever an opponent puts one or more +1/+1 counters on a creature",
            ),
            (
                TriggerCondition::PutsCountersOn {
                    players: false,
                    first_this_turn: false,
                    who: Actor::You,
                    kind: None,
                    subject: TriggerSubject::you_control(CardPredicate::default().with(|fields| fields.subtypes_any = Box::new(["Goblin".into(), "Orc".into()]))),
                    per: managym_state::ability::Per::Object,
                },
                "Whenever you put one or more counters on a (Goblin or Orc) permanent you control",
            ),
            (
                TriggerCondition::Dies {
                    subject: TriggerSubject::another(CardPredicate::creature()),
                    per: Per::Batch,
                },
                "Whenever one or more other creatures die",
            ),
            (
                TriggerCondition::ActivatesAbility {
                    who: Actor::You,
                    source: CardPredicate::creature(),
                    exhaust_only: false,
                    nonmana_only: false,
                    targets: SpellTargetFilter::Any,
                    any_zone: false,
                },
                "Whenever you activate an ability of a creature",
            ),
        ];
        for (condition, expected) in cases {
            assert_eq!(
                condition_description(&condition, "enchanted creature"),
                expected
            );
        }
    }

    #[test]
    fn damage_description_joins_mixed_recipients_and_names_an_alternate_source() {
        let what = ObjectSelector::Union(vec![
            ObjectSelector::Players(PlayerSelector::EachOpponent),
            ObjectSelector::each(ObjectClause::creature()),
        ]);
        assert_eq!(
            effects_description(&[Effect::DealDamage {
                amount: 2.into(),
                what,
                by: Some(ObjectSelector::Triggering),
                excess_to_controller: false,
                cant_be_prevented: false,
            }]),
            "It deals 2 damage to each opponent and each creature"
        );
    }

    #[test]
    fn optional_mill_description_uses_singular_and_plural() {
        for (count, expected) in [(1, "You may mill a card"), (2, "You may mill 2 cards")] {
            assert_eq!(
                effects_description(&[Effect::May {
                    effects: vec![Effect::mill(count)]
                }]),
                expected
            );
        }
        assert_eq!(
            effects_description(&[Effect::MillCards {
                count: 1.into(),
                player: PlayerSelector::EachOpponent,
            }]),
            "each opponent mills a card"
        );
    }

    #[test]
    fn counter_and_mill_descriptions_name_the_bound_recipients() {
        assert_eq!(
            effects_description(&[Effect::put_counters(
                ObjectSelector::Players(PlayerSelector::TriggeringPlayer),
                CounterKind::Poison,
                2,
            )]),
            "Put 2 poison counters on that player"
        );
        assert_eq!(effects_description(&[Effect::mill(2)]), "Mill 2 cards");
        let text = effects_description_in(
            TriggerText::symbolic("creature"),
            &[Effect::MillCards {
                player: PlayerSelector::EachOpponent,
                count: ObjectSelector::Triggering.property(ObjectProperty::Power, Aggregate::Sum),
            }],
        );
        assert!(text.contains("each opponent mills"), "{text}");
        assert!(text.contains("that creature"), "{text}");
    }

    #[test]
    fn descriptions_keep_target_clauses_and_conditional_branches() {
        let description = effects_description(&[
            Effect::TargetClause {
                requirement: Box::new(TargetRequirement::up_to(
                    2,
                    TargetSpec::creature_you_control(),
                )),
                effects: vec![Effect::ForEachTarget {
                    effects: vec![Effect::untap(ObjectSelector::target(
                        TargetSpec::creature_you_control(),
                    ))],
                }],
            },
            Effect::OptionalPayment {
                cost: Box::new(PaymentCost::Mana(ManaCost::parse("1W"))),
                repeat: false,
                max_times: None,
                if_paid: vec![Effect::draw_cards(EffectValue::Fixed(2))],
                if_declined: vec![Effect::deal_damage(1, ObjectSelector::you())],
            },
        ]);
        assert_eq!(description, "Choose 0–2 target creature you control for this clause: For each chosen target: Untap target creature you control. You may pay {1}{W}. If paid: Draw 2 cards. Otherwise: Deal 1 damage to you");
    }

    /// A counted or gained amount is not "damage dealt or life lost", and a
    /// zero-counter state trigger reads as the card does.
    #[test]
    fn folded_triggers_and_amounts_read_as_their_events() {
        let catalog = default_content_pack();
        for (name, expected) in [
            ("Heroic Feast", "Choose 0–that many target creature"),
            ("Earth Kingdom General", "You gain life equal to that many."),
            ("Dark Depths", "When this has no ice counters on it:"),
        ] {
            let face = &catalog
                .definition(catalog.definition_id(name).unwrap())
                .unwrap()
                .printed;
            let description = face
                .abilities
                .iter()
                .map(|ability| {
                    trigger_description(Some(face), "", ability.trigger_rule(), None, 0, 0)
                })
                .collect::<Vec<_>>()
                .join("\n");
            assert!(description.contains(expected), "{name}: {description}");
        }
    }

    #[test]
    fn reanimation_descriptions_name_the_power_bound_on_the_target() {
        let catalog = default_content_pack();
        for (name, target) in [
            ("Fiendish Panda", "another target non-Bear creature card"),
            ("Alesha, Who Laughs at Fate", "target creature card"),
            ("Sandbender Scavengers", "target creature card"),
        ] {
            let face = &catalog
                .definition(catalog.definition_id(name).unwrap())
                .unwrap()
                .printed;
            let description = face
                .abilities
                .iter()
                .map(|ability| {
                    trigger_description(Some(face), "", ability.trigger_rule(), None, 0, 0)
                })
                .collect::<Vec<_>>()
                .join("\n");
            let expected = format!(
                "Put {target} in your graveyard with mana value at most this permanent's power onto the battlefield"
            );
            assert!(description.contains(&expected), "{name}: {description}");
            assert!(!description.contains("Choose 1–1 target"), "{description}");
        }
    }

    #[test]
    fn player_clauses_with_several_targets_read_each_target_player() {
        let catalog = default_content_pack();
        let activated = |name: &str| {
            let face = &catalog
                .definition(catalog.definition_id(name).unwrap())
                .unwrap()
                .printed;
            program_description(&face.activated_abilities[0].effects)
        };
        assert_eq!(
            activated("Gleaming Splendor"),
            "Choose 2–2 target player for this clause: each target player draws a card"
        );
        let face = &catalog
            .definition(catalog.definition_id("Cruel Calculations").unwrap())
            .unwrap()
            .printed;
        let one_player = effects_description(&face.spell_effects.selected(&[]));
        assert_eq!(
            one_player,
            "Choose 1–1 target player for this clause: Draw the number of cards put into the graveyard from the library of target player this turn cards"
        );
    }

    #[test]
    fn object_counts_describe_the_filter_and_resolution_result() {
        let creatures = ObjectSelector::each_you_control(CardPredicate::creature()).count();
        assert_eq!(
            describe_value(&creatures),
            "the number of creatures you control"
        );
        let count = ObjectSelector::Moved
            .matching(CardPredicate::creature())
            .count();
        assert_eq!(
            value_description(TriggerText::symbolic("permanent"), &count),
            "the number of creature cards moved this way"
        );
        assert_eq!(
            value_description(
                TriggerText::symbolic("permanent"),
                &ObjectSelector::Moved.count()
            ),
            "the number of objects moved this way"
        );
    }

    #[test]
    fn alternative_cost_wording_avoids_doubled_phrases() {
        assert_eq!(
            condition_text(
                "spell",
                &Condition::CastWithKeyword(PlayKeyword::AlternativeCost)
            ),
            "its alternative cost was paid"
        );
        let predicate = CardPredicate::default()
            .with(|fields| fields.cast_with = Some(PlayKeyword::AlternativeCost));
        assert_eq!(
            predicate_description(&predicate, "spell"),
            "spell that was cast for its alternative cost"
        );
    }

    #[test]
    fn flicker_descriptions_keep_the_moved_object_pronoun() {
        assert_eq!(
            effects_description(&[
                Effect::exile(ObjectSelector::target(TargetSpec::creature_you_control())),
                Effect::Move {
                    unrevealed: false,
                    face_down: false,
                    cloaked: false,
                    shuffled: false,
                    what: ObjectSelector::Moved,
                    to: ZoneType::Battlefield,
                    tapped: false,
                    transformed: false,
                    attacking: false,
                    under: Some(EntersUnder::Owner),
                    with_counters: Vec::new(),
                    entry_modifications: Vec::new(),
                    linked: None,
                    optional: false,
                    library_end: None,
                    attacking_player: None,
                    attach_to: None,
                    library_depth: None,
                },
            ]),
            "Exile target creature you control. Put it onto the battlefield under its owner's control"
        );
    }

    /// A cast trigger names its own triggering object "that spell"; a
    /// permanent trigger it grants keeps "that permanent".
    #[test]
    fn each_trigger_names_its_own_triggering_object() {
        let grant = TriggeredAbility {
            condition: TriggerCondition::dies(TriggerSubject::This),
            intervening_if: None,
            program: vec![Effect::return_to_hand(ObjectSelector::Triggering)].into(),
        };
        let object = PrintedCharacteristics {
            name: "Probe".into(),
            abilities: vec![TriggeredAbility {
                condition: TriggerCondition::Casts {
                    owner: Default::default(),
                    who: Actor::You,
                    predicate: CardPredicate::default(),
                    nth: None,
                    min_nth: None,
                    targets: SpellTargetFilter::Any,
                    cast_from: None,
                    cast_outside_hand: false,
                    card_only: false,
                    not_owned_by_caster: false,
                    modal: false,
                },
                intervening_if: None,
                program: vec![
                    Effect::exile(ObjectSelector::Triggering),
                    Effect::ApplyContinuous {
                        affected: ObjectSelector::target(TargetSpec::creature_you_control()),
                        modification: Modification::GrantTriggered(Box::new(grant)),
                        duration: EffectDuration::EndOfTurn,
                    },
                ]
                .into(),
            }],
            ..Default::default()
        };
        let text = trigger_description(
            Some(&object),
            "",
            object.abilities[0].trigger_rule(),
            None,
            0,
            0,
        );
        assert!(text.contains("Exile that spell"), "{text}");
        assert!(
            text.contains("Return that permanent to its owner's hand"),
            "{text}"
        );
        assert!(!text.contains("that spell to its owner's hand"), "{text}");
    }

    #[test]
    fn another_qualifies_the_choice_but_not_its_back_reference() {
        let describe = |requirement| {
            effects_description(&[Effect::TargetClause {
                requirement: Box::new(requirement),
                effects: vec![Effect::untap(ObjectSelector::Target(None))],
            }])
        };
        assert_eq!(
            describe(TargetRequirement::one(TargetSpec::creature())),
            "Choose 1–1 target creature for this clause: Untap target creature"
        );
        assert_eq!(
            describe(TargetRequirement::another(TargetSpec::creature())),
            "Choose 1–1 another target creature for this clause: Untap target creature"
        );
    }

    #[test]
    fn catalog_target_clauses_keep_source_exclusion_and_modifiers() {
        let catalog = default_content_pack();
        let face = |name: &str| {
            &catalog
                .definition(catalog.definition_id(name).unwrap())
                .unwrap()
                .printed
        };
        let tap = activated_ability_description(&face("North Pole Patrol").activated_abilities[0]);
        assert!(tap.contains("Tap target creature"), "{tap}");

        for (name, expected) in [
            ("Deserter's Disciple", "Choose 1–1 another target creature with power at most 2 you control"),
            ("Goblin Smuggler", "Choose 1–1 another target creature"),
            ("Earth Kingdom Protectors", "Choose 1–1 another target Ally"),
            ("North Pole Patrol", "Choose 1–1 another target permanent you control"),
            ("Appa, Steadfast Guardian", "Choose any number of another target"),
            ("Kitsune, Dragon's Daughter", "Choose 1–1 another target creature controlled by a different player than the target of clause 1"),
            ("Cloudspire Skycycle", "Choose 1–2 another target (creature or Vehicle) permanent you control dividing 2"),
        ] {
            let card = face(name);
            let text = card
                .activated_abilities
                .iter()
                .map(activated_ability_description)
                .chain(card.abilities.iter().map(|ability| triggered_ability_description(ability, "")))
                .collect::<Vec<_>>()
                .join("\n");
            assert!(text.contains(expected), "{name}: {text}");
        }
    }

    #[test]
    fn dynamic_target_bound_reads_as_the_value() {
        let text = effects_description(&[Effect::TargetClause {
            requirement: Box::new(TargetRequirement {
                min: 0,
                max: 5,
                max_value: Some(Box::new(EffectValue::Fixed(2))),
                ..TargetRequirement::one(TargetSpec::creature())
            }),
            effects: vec![Effect::untap(ObjectSelector::Targets)],
        }]);
        assert!(
            text.starts_with("Choose 0–2 target creature for this clause:"),
            "{text}"
        );
    }

    #[test]
    fn unbounded_target_clauses_say_any_number_of_targets() {
        let catalog = default_content_pack();
        let face = &catalog
            .definition(catalog.definition_id("Chandra, Flameshaper").unwrap())
            .unwrap()
            .printed;
        let chandra = program_description(&face.activated_abilities[2].effects);
        assert!(
            chandra.starts_with(
                "Choose any number of target (creature or planeswalker) permanent dividing 8 for this clause:"
            ),
            "{chandra}"
        );
        assert!(!chandra.contains("2147483647"), "{chandra}");

        let at_least_one = effects_description(&[Effect::TargetClause {
            requirement: Box::new(TargetRequirement {
                min: 1,
                max: TargetRequirement::ANY_NUMBER,
                ..TargetRequirement::one(TargetSpec::creature())
            }),
            effects: vec![Effect::untap(ObjectSelector::Targets)],
        }]);
        assert!(
            at_least_one.starts_with("Choose at least 1 target creature for this clause:"),
            "{at_least_one}"
        );
    }
}

fn creature_rule_description(rule: crate::state::card::CreatureRule, singular: bool) -> String {
    use crate::state::card::CreatureRule;
    let verb = |one, many| if singular { one } else { many };
    match rule {
        CreatureRule::AttacksDespiteDefender => format!(
            "can attack as though {} didn't have defender",
            verb("it", "they")
        ),
        CreatureRule::AssignDamageWithToughnessWhenGreater => format!(
            "{} combat damage equal to toughness rather than power when toughness is greater",
            verb("assigns", "assign")
        ),
        CreatureRule::AssignDamageAsUnblocked => format!(
            "may {} combat damage as though {} weren't blocked",
            verb("assign its", "assign their"),
            verb("it", "they")
        ),
        CreatureRule::AssignDamageWithToughness => format!(
            "{} combat damage equal to toughness rather than power",
            verb("assigns", "assign")
        ),
        CreatureRule::AssignDamageWithAbsolutePower => format!(
            "{} combat damage equal to the absolute value of negative power",
            verb("assigns", "assign")
        ),
        CreatureRule::StationWithToughnessWhenGreater => format!(
            "{} with toughness when it is greater",
            verb("stations", "station")
        ),
        CreatureRule::CrewSaddleWithToughness => format!(
            "{} Mounts and {} Vehicles using toughness rather than power",
            verb("saddles", "saddle"),
            verb("crews", "crew")
        ),
        CreatureRule::CrewSaddlePowerBonus(bonus) => format!(
            "{} Mounts and {} Vehicles as though power were {bonus} greater",
            verb("saddles", "saddle"),
            verb("crews", "crew")
        ),
        CreatureRule::CrewPowerBonus(bonus) => format!(
            "{} Vehicles as though power were {bonus} greater",
            verb("crews", "crew")
        ),
    }
}

/// "Behold a Kithkin and exile it", "Behold 3 Elementals".
pub(crate) fn behold_description(predicate: &CardPredicate, count: u8, exile: bool) -> String {
    let what = if count == 1 {
        // The article leads the whole phrase: "a Dragon", never "Dragon a card".
        let named = predicate_description(predicate, "");
        match named.trim() {
            "" => "a card".into(),
            named => with_indefinite_article(named),
        }
    } else {
        format!("{count} {}", predicate_description(predicate, "cards"))
    };
    let exile = if exile { " and exile it" } else { "" };
    format!("Behold {what}{exile}")
}
