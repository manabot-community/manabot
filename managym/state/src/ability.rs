use crate::bound_program::ClauseId;
use crate::permission::{LeaveStack, PlayCost, PlayDuration, PlayTerms};
use crate::stack_object::{AdditionalCostKind, AnnouncedCosts};
use crate::symbol::SubtypeId;
use std::{borrow::Cow, sync::LazyLock};

use super::card::{CardType, Keyword, Keywords};
use super::effect::{CopyException, EffectDuration, Modification};
use super::game_object::{ObjectId, PermanentId, PlayerId, Timestamp};
use super::mana::{Color, Colors, Mana, ManaCost, ManaRestriction, ManaSpending};
use super::payment::{How, Toward};
use super::permanent::{CounterKind, RoomDoorMode};
use super::predicate::CardPredicate;
use super::zone::{ZoneSet, ZoneType};
use crate::card::GiftKind;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TriggeredAbility {
    pub condition: TriggerCondition,
    /// Intervening "if" clause (CR 603.4). Check both at the trigger event
    /// and again as the ability resolves.
    pub intervening_if: Option<Condition>,
    pub program: Program,
}

// compatibility: remove in 0.5.0 (engine-refactor)
// The variant name and field order also identify the program's learning tokens.
impl serde::Serialize for TriggeredAbility {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStructVariant;
        let len = 2 + usize::from(self.intervening_if.is_some());
        let mut ability = serializer.serialize_struct_variant("Ability", 0, "Triggered", len)?;
        ability.serialize_field("condition", &self.condition)?;
        if self.intervening_if.is_some() {
            ability.serialize_field("intervening_if", &self.intervening_if)?;
        }
        ability.serialize_field("effects", &self.program)?;
        ability.end()
    }
}

impl crate::walk::Walk for TriggeredAbility {
    fn walk(&self, v: &mut dyn crate::walk::Visitor) {
        v.node(self);
        v.variant("Ability", "Triggered");
        v.field("Ability::Triggered", "condition", &self.condition);
        self.condition.walk(v);
        v.field("Ability::Triggered", "intervening_if", &self.intervening_if);
        self.intervening_if.walk(v);
        v.field("Ability::Triggered", "effects", &self.program);
        self.program.walk(v);
    }
}

// compatibility: remove in 0.5.0 (engine-refactor)
impl crate::catalog_bin::CatalogBin for TriggeredAbility {
    fn encode(&self, out: &mut Vec<u8>) {
        out.push(0);
        self.condition.encode(out);
        self.intervening_if.encode(out);
        self.program.encode(out);
    }

    fn decode(input: &mut crate::catalog_bin::Reader) -> Self {
        if input.byte() != 0 {
            input.unknown("Ability");
        }
        Self {
            condition: TriggerCondition::decode(input),
            intervening_if: Option::decode(input),
            program: Program::decode(input),
        }
    }
}

impl TriggeredAbility {
    pub fn enters(effects: impl Into<Program>) -> Self {
        Self::when_enters(TriggerSubject::This, effects)
    }

    pub fn when_enters(subject: TriggerSubject, effects: impl Into<Program>) -> Self {
        Self {
            condition: TriggerCondition::EntersTheBattlefield {
                subject,
                per: Per::Object,
            },
            intervening_if: None,
            program: effects.into(),
        }
    }

    /// "Whenever you draw your second card each turn, [effects]."
    pub fn on_second_draw(effects: Vec<Effect>) -> Self {
        Self {
            condition: TriggerCondition::Draws {
                except_first_in_draw_step: false,
                who: Actor::You,
                nth: Some(2),
                player_condition: None,
            },
            intervening_if: None,
            program: effects.into(),
        }
    }

    /// A Saga's chapter ability (CR 715.2).
    pub fn chapter(chapter: u8, effects: Vec<Effect>) -> Self {
        Self {
            intervening_if: None,
            condition: TriggerCondition::Chapter { chapter },
            program: effects.into(),
        }
    }

    pub fn when_you_gain_life(effect: Effect) -> Self {
        Self {
            condition: TriggerCondition::GainsLife {
                who: Actor::You,
                nth: None,
                player_condition: None,
            },
            intervening_if: None,
            program: vec![effect].into(),
        }
    }

    /// The triggered rule represented by printed or granted ward (CR 702.21).
    pub fn ward(cost: PaymentCost) -> Self {
        Self {
            intervening_if: None,
            condition: TriggerCondition::BecomesTargeted {
                subject: TriggerSubject::This,
                by: Actor::Opponent,
                spell: None,
                players: None,
                abilities_only: false,
                spells: false,
                first_this_turn: false,
            },
            program: vec![Effect::CounterUnlessPays {
                what: ObjectSelector::Triggering,
                x: None,
                cost: Box::new(cost),
                exile_if: None,
                if_paid: Vec::new(),
            }]
            .into(),
        }
    }

    /// Whether this is ward's triggered ability (CR 702.21a), printed or granted.
    pub fn is_ward(&self) -> bool {
        let Self {
            condition:
                TriggerCondition::BecomesTargeted {
                    subject: TriggerSubject::This,
                    by: Actor::Opponent,
                    ..
                },
            program,
            ..
        } = self
        else {
            return false;
        };
        matches!(
            program,
            Program::Effects(effects)
                if matches!(
                    effects.as_slice(),
                    [Effect::CounterUnlessPays {
                        what: ObjectSelector::Triggering,
                        ..
                    }]
                )
        )
    }

    /// Evoke's triggered ability (CR 702.74a): "When this permanent enters,
    /// if its evoke cost was paid, its controller sacrifices it."
    pub fn evoke() -> Self {
        Self {
            condition: TriggerCondition::EntersTheBattlefield {
                subject: TriggerSubject::This,
                per: Per::Object,
            },
            intervening_if: Some(Condition::CastWithKeyword(
                crate::permission::PlayKeyword::Evoke,
            )),
            program: vec![Effect::sacrifice_this()].into(),
        }
    }

    /// The triggered ability a blitzed creature gains (CR 702.152a): "When
    /// this creature dies, draw a card."
    pub fn blitz_dies() -> Self {
        Self {
            condition: TriggerCondition::dies(TriggerSubject::This),
            intervening_if: None,
            program: vec![Effect::draw_cards(1.into())].into(),
        }
    }

    /// CR 702.174b: a permanent spell's gift is delivered by a triggered
    /// ability: "When this permanent enters, if the gift was promised, [the
    /// promised opponent gets the gift]."
    pub fn gift_enters(gift: GiftKind, player: PlayerSelector) -> Self {
        Self {
            condition: TriggerCondition::EntersTheBattlefield {
                subject: TriggerSubject::This,
                per: Per::Object,
            },
            intervening_if: Some(Condition::GiftPromised),
            program: vec![Effect::GiveGift { to: player, gift }].into(),
        }
    }

    /// CR 702.32a checks whether removal succeeded, even if it took the last counter.
    pub fn fading() -> Self {
        Self {
            intervening_if: None,
            condition: TriggerCondition::beginning_of(TurnStep::Upkeep, Actor::You),
            program: vec![
                Effect::remove_counter(ObjectSelector::This, CounterKind::Fade),
                Effect::If {
                    condition: Box::new(Condition::compare(
                        EffectValue::CountersRemovedThisWay,
                        CompareOp::Eq,
                        0,
                    )),
                    then: vec![Effect::sacrifice_this()],
                    otherwise: Vec::new(),
                },
            ]
            .into(),
        }
    }

    /// Vanishing's two triggered abilities (CR 702.63a): "At the beginning of
    /// your upkeep, if this permanent has a time counter on it, remove a time
    /// counter from it" and "When the last time counter is removed from this
    /// permanent, sacrifice it." Its entry counters are an entry replacement.
    pub fn vanishing() -> [Self; 2] {
        [
            Self {
                intervening_if: Some(Condition::at_least(
                    ObjectSelector::This
                        .property(ObjectProperty::Counters(CounterKind::Time), Aggregate::Sum),
                    1,
                )),
                condition: TriggerCondition::beginning_of(TurnStep::Upkeep, Actor::You),
                program: vec![Effect::remove_counter(
                    ObjectSelector::This,
                    CounterKind::Time,
                )]
                .into(),
            },
            Self {
                intervening_if: None,
                condition: TriggerCondition::LastCounterRemoved {
                    subject: TriggerSubject::This,
                    kind: CounterKind::Time,
                },
                program: vec![Effect::sacrifice_this()].into(),
            },
        ]
    }

    /// Prowess (CR 702.108) is the same triggered ability on a card, token or grant.
    pub fn prowess() -> Self {
        Self {
            intervening_if: None,
            condition: TriggerCondition::casts(Actor::You, CardPredicate::noncreature()),
            program: vec![Effect::until_end_of_turn(
                ObjectSelector::This,
                Modification::pump(1, 1),
            )]
            .into(),
        }
    }

    /// Persist (CR 702.79a): "When this permanent is put into a graveyard from
    /// the battlefield, if it had no -1/-1 counters on it, return it to the
    /// battlefield under its owner's control with a -1/-1 counter on it."
    pub fn persist() -> Self {
        Self {
            intervening_if: Some(Condition::compare(
                ObjectSelector::This.property(
                    ObjectProperty::Counters(CounterKind::MinusOneMinusOne),
                    Aggregate::Sum,
                ),
                CompareOp::Eq,
                0,
            )),
            condition: TriggerCondition::dies(TriggerSubject::This),
            program: vec![Effect::return_to_owner(
                ObjectSelector::This,
                false,
                Some(CounterKind::MinusOneMinusOne.into()),
            )]
            .into(),
        }
    }

    /// Exploit (CR 702.110a): "When this creature enters, you may sacrifice
    /// a creature." Each instance triggers separately.
    pub fn exploit() -> Self {
        Self::enters(vec![Effect::Sacrifice {
            who: PlayerSelector::You,
            what: ObjectSelector::chosen(CardPredicate::creature()),
            optional: true,
            exploit: true,
        }])
    }

    /// "When this creature exploits a creature, [effects]" (CR 702.110b).
    pub fn when_exploits(effects: Vec<Effect>) -> Self {
        Self {
            intervening_if: None,
            condition: TriggerCondition::Exploits {
                subject: TriggerSubject::This,
                sacrificed: CardPredicate::creature(),
            },
            program: effects.into(),
        }
    }

    /// Training (CR 702.149a): "Whenever this creature attacks with another
    /// creature with greater power, put a +1/+1 counter on this creature."
    /// Each instance triggers separately (CR 702.149b).
    pub fn training() -> Self {
        Self {
            intervening_if: None,
            condition: TriggerCondition::Attacks {
                subject: TriggerSubject::This,
                per: Per::Object,
                attackers: AttackSize::WithGreaterPower,
                attacked: Actor::AnyPlayer,
                attacked_kind: AttackedKind::Any,
                nth: None,
            },
            program: vec![Effect::Train].into(),
        }
    }

    /// "Whenever this creature trains, [effects]" (CR 702.149c).
    pub fn when_trains(effects: Vec<Effect>) -> Self {
        Self {
            intervening_if: None,
            condition: TriggerCondition::Trains {
                subject: TriggerSubject::This,
            },
            program: effects.into(),
        }
    }

    /// The triggered rule represented by firebending N (CR 702.189a):
    /// "Whenever this creature attacks, add N {R}. This mana lasts until end
    /// of combat." Each instance triggers separately (CR 702.189b).
    pub fn firebending(amount: u8) -> Self {
        let mut mana = Mana::default();
        mana.mana[super::mana::Color::Red as usize] = amount;
        Self {
            intervening_if: None,
            condition: TriggerCondition::attacks(TriggerSubject::This, Per::Object),
            program: vec![Effect::AddMana {
                mana,
                amount: EffectValue::Fixed(1),
                until_end_of_combat: true,
            }]
            .into(),
        }
    }

    pub fn trigger_rule(&self) -> TriggerRule<'_> {
        TriggerRule {
            event: TriggerCarrier::Condition(&self.condition),
            program: &self.program,
            intervening_if: self.intervening_if.as_ref(),
        }
    }
}

/// What a spell or triggered ability does. CR 700.2 modes are chosen as it is
/// put on the stack (CR 601.2b, 603.3c), never as it resolves.
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Debug,
    PartialEq,
    Eq,
    crate::walk::Walk,
)]
#[author(default)]
pub enum Program {
    #[author(bare)]
    Effects(Vec<Effect>),
    Modes(Box<Modes>),
}

impl From<Modes> for Program {
    fn from(modes: Modes) -> Self {
        Self::Modes(Box::new(modes))
    }
}

impl Default for Program {
    fn default() -> Self {
        Self::Effects(Vec::new())
    }
}

impl From<Vec<Effect>> for Program {
    fn from(effects: Vec<Effect>) -> Self {
        Self::Effects(effects)
    }
}

impl serde::Serialize for Program {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Effects(effects) => effects.serialize(serializer),
            Self::Modes(modes) => {
                serializer.serialize_newtype_variant("Program", 1, "Modes", modes)
            }
        }
    }
}

impl Program {
    pub fn modes(&self) -> Option<&Modes> {
        match self {
            Self::Effects(_) => None,
            Self::Modes(modes) => Some(modes),
        }
    }

    /// The target clauses of the unconditional instructions, or of the chosen
    /// bullets in selection order.
    pub fn target_clauses_in_modes(&self, chosen: &[usize]) -> TargetClauses<'_> {
        match self {
            Self::Effects(effects) => effect_target_clauses(effects),
            Self::Modes(modes) => segment_clauses(modes.selected_modes(chosen)),
        }
    }

    pub fn target_requirements_in_modes(&self, chosen: &[usize]) -> Cow<'_, [TargetRequirement]> {
        clause_requirements(self.target_clauses_in_modes(chosen))
    }

    pub fn selected(&self, chosen: &[usize]) -> Cow<'_, [Effect]> {
        match self {
            Self::Effects(effects) => Cow::Borrowed(effects),
            Self::Modes(modes) => Cow::Owned(modes.selected(chosen).cloned().collect()),
        }
    }

    /// Whether it does nothing: no instructions and no modes.
    pub fn is_empty(&self) -> bool {
        matches!(self, Self::Effects(effects) if effects.is_empty())
    }

    /// The instruction list of a program without modes, for editing.
    pub fn effects_mut(&mut self) -> Option<&mut Vec<Effect>> {
        match self {
            Self::Effects(effects) => Some(effects),
            Self::Modes(_) => None,
        }
    }

    /// The unconditional instructions, or the chosen bullets in order.
    pub fn in_modes<'a, 'm>(
        &'a self,
        chosen: &'m [usize],
    ) -> impl Iterator<Item = &'a Effect> + Clone + use<'a, 'm> {
        let (effects, modes) = match self {
            Self::Effects(effects) => (effects.as_slice(), None),
            Self::Modes(modes) => (&[][..], Some(modes)),
        };
        effects
            .iter()
            .chain(modes.into_iter().flat_map(|modes| modes.selected(chosen)))
    }

    pub fn all_effects(&self) -> impl Iterator<Item = &Effect> + Clone {
        let lists = match self {
            Self::Effects(effects) => std::slice::from_ref(effects),
            Self::Modes(modes) => modes.modes.as_slice(),
        };
        lists.iter().flatten()
    }

    pub fn context_reads(&self) -> ContextMask {
        self.modes().map_or(ContextMask::NONE, Modes::header_reads)
            | ContextMask::effects(self.all_effects())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, crate::walk::Walk)]
pub struct TriggerRuleBody {
    pub intervening_if: Option<Condition>,
    pub program: Program,
}

impl TriggerRuleBody {
    pub fn new(program: impl Into<Program>) -> Self {
        Self {
            intervening_if: None,
            program: program.into(),
        }
    }
}

impl serde::Serialize for TriggerRuleBody {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        if let (None, Program::Effects(effects)) = (&self.intervening_if, &self.program) {
            return effects.serialize(serializer);
        }
        let mut body = serializer.serialize_struct(
            "TriggerRuleBody",
            1 + usize::from(self.intervening_if.is_some()),
        )?;
        if let Some(condition) = &self.intervening_if {
            body.serialize_field("intervening_if", condition)?;
        }
        body.serialize_field("effects", &self.program)?;
        body.end()
    }
}

/// Rules-owned triggers keep their identity even when a granted ability
/// has exactly the same condition and program (CR 704.5v).
#[derive(Clone, Copy, Debug, PartialEq, Eq, crate::walk::Walk)]
pub enum IntrinsicRule {
    SiegeDefeat,
    Decayed,
    SpeedIncrease,
    MonarchDraw,
    MonarchCombatDamage,
}

impl IntrinsicRule {
    pub fn condition(self) -> &'static TriggerCondition {
        static DEFEAT: TriggerCondition = TriggerCondition::LastCounterRemoved {
            subject: TriggerSubject::This,
            kind: CounterKind::Defense,
        };
        static DECAYED: TriggerCondition =
            TriggerCondition::attacks(TriggerSubject::This, Per::Object);
        static SPEED: TriggerCondition = TriggerCondition::LosesLife {
            who: Actor::Opponent,
        };
        static DRAW: TriggerCondition = TriggerCondition::beginning_of(TurnStep::End, Actor::You);
        static TRANSFER: LazyLock<TriggerCondition> =
            LazyLock::new(|| TriggerCondition::DealsCombatDamage {
                subject: TriggerSubject::any(CardPredicate::creature()),
                to: Some(Actor::You),
                per: Per::Object,
            });
        match self {
            Self::SiegeDefeat => &DEFEAT,
            Self::Decayed => &DECAYED,
            Self::SpeedIncrease => &SPEED,
            Self::MonarchDraw => &DRAW,
            Self::MonarchCombatDamage => &TRANSFER,
        }
    }

    pub fn trigger(self) -> InlineTrigger {
        let effects = match self {
            Self::SiegeDefeat => vec![
                Effect::move_to(ObjectSelector::This, ZoneType::Exile),
                Effect::MayCast(Box::new(CastWindow {
                    transformed: true,
                    ..CastWindow::new(CastFrom::Objects(ObjectSelector::Moved)).free()
                })),
            ],
            Self::Decayed => vec![Effect::CreateDelayedTrigger {
                intervening_if: None,
                event: DelayedEvent::Whenever(Box::new(TriggerCondition::beginning_of(
                    TurnStep::EndOfCombat,
                    Actor::AnyPlayer,
                ))),
                frequency: DelayedFrequency::Once,
                expiry: DelayedExpiry::Never,
                remember: Some(ObjectSelector::This),
                x: None,
                program: vec![Effect::Sacrifice {
                    who: PlayerSelector::You,
                    what: ObjectSelector::Remembered,
                    optional: false,
                    exploit: false,
                }]
                .into(),
            }],
            Self::SpeedIncrease => vec![Effect::ChangeSpeed {
                player: PlayerSelector::You,
                delta: 1,
                floor: 0,
            }],
            Self::MonarchDraw => vec![Effect::DrawCards {
                who: PlayerSelector::TriggeringPlayer,
                count: EffectValue::Fixed(1),
            }],
            Self::MonarchCombatDamage => vec![Effect::BecomeMonarch {
                player: PlayerSelector::TriggeringController,
            }],
        };
        let mut trigger = InlineTrigger::new(TriggerCarrier::Intrinsic(self), effects);
        if self == Self::SpeedIncrease {
            trigger.body.intervening_if = Some(Condition::not(Condition::HasMaxSpeed));
        }
        trigger
    }
}

// compatibility: remove in 0.5.0 (engine-refactor)
// v61 writes the event as a Condition, including for rules-owned triggers.
impl serde::Serialize for IntrinsicRule {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.condition().serialize(serializer)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, crate::walk::Walk)]
#[serde(rename = "TriggerEvent")]
pub enum TriggerCarrier<C = TriggerCondition> {
    Condition(C),
    Delayed,
    Reflexive,
    /// CR 309.4: a dungeon room's ability. It belongs to the venture marker,
    /// not to any object, so the trigger has no source. It names its room so
    /// CR 704.5t can tell the bottommost room's ability from an earlier one.
    DungeonRoom(crate::dungeon::DungeonId, u8),
    Madness,
    #[serde(rename = "Condition")]
    Intrinsic(IntrinsicRule),
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, crate::walk::Walk)]
pub struct InlineTrigger {
    pub event: TriggerCarrier,
    pub body: TriggerRuleBody,
}

impl InlineTrigger {
    pub fn new(event: TriggerCarrier, program: impl Into<Program>) -> Self {
        Self {
            event,
            body: TriggerRuleBody::new(program),
        }
    }

    pub fn rule(&self) -> TriggerRule<'_> {
        TriggerRule {
            event: match &self.event {
                TriggerCarrier::Condition(condition) => TriggerCarrier::Condition(condition),
                TriggerCarrier::Intrinsic(rule) => TriggerCarrier::Condition(rule.condition()),
                TriggerCarrier::Delayed => TriggerCarrier::Delayed,
                TriggerCarrier::Madness => TriggerCarrier::Madness,
                TriggerCarrier::Reflexive => TriggerCarrier::Reflexive,
                TriggerCarrier::DungeonRoom(dungeon, room) => {
                    TriggerCarrier::DungeonRoom(*dungeon, *room)
                }
            },
            program: &self.body.program,
            intervening_if: self.body.intervening_if.as_ref(),
        }
    }
}

/// The rules a trigger occurrence follows, whichever way it is carried.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct TriggerRule<'a> {
    pub event: TriggerCarrier<&'a TriggerCondition>,
    pub program: &'a Program,
    pub intervening_if: Option<&'a Condition>,
}

impl<'a> TriggerRule<'a> {
    pub fn modes(self) -> Option<&'a Modes> {
        self.program.modes()
    }

    /// Target clauses belong to the program selected at placement.
    pub fn target_requirements(self, chosen: Option<&[usize]>) -> Cow<'a, [TargetRequirement]> {
        clause_requirements(self.target_clauses(chosen))
    }

    /// `target_requirements`, borrowed.
    pub fn target_clauses(self, chosen: Option<&[usize]>) -> TargetClauses<'a> {
        self.program
            .target_clauses_in_modes(chosen.unwrap_or_default())
    }

    pub fn bound_reads(self, bound: &crate::bound_program::BoundProgram) -> ContextMask {
        self.intervening_if
            .map_or(ContextMask::NONE, Condition::context_reads)
            | bound.context_reads()
    }

    /// Show the full rule until placement fixes the selected instructions.
    pub fn shown(self, bound: Option<&crate::bound_program::BoundProgram>) -> TriggerRuleBody {
        TriggerRuleBody {
            intervening_if: self.intervening_if.cloned(),
            program: match bound {
                Some(bound) => Program::Effects(bound.effects().cloned().collect()),
                None => self.program.clone(),
            },
        }
    }

    pub fn context_reads(self) -> ContextMask {
        self.context_for_modes(None)
    }

    pub fn context_for_modes(self, chosen: Option<&[usize]>) -> ContextMask {
        self.intervening_if
            .map_or(ContextMask::NONE, Condition::context_reads)
            | match chosen {
                Some(modes) => ContextMask::effects(self.program.in_modes(modes)),
                None => self.program.context_reads(),
            }
    }
}

/// The event that causes a triggered ability to trigger (CR 603.1).
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    crate::walk::Walk,
)]
#[author(tag = "when")]
pub enum TriggerCondition {
    /// "Whenever [who] discards [card]" (CR 701.9): once for each matching
    /// card (`Object`), or once for one or more matching cards discarded
    /// together (`Batch`). `card: This` is "when you discard this card": the
    /// discarded card is its own source, functioning from the hand it left
    /// (CR 113.6m, 603.10a), and only if everyone saw it (CR 603.2f).
    Discards {
        who: Actor,
        per: Per,
        card: TriggerSubject,
    },
    /// Alternative events for one ability. Overlapping matches to one event
    /// use the first matching alternative's bindings and trigger once.
    AnyOf(Vec<TriggerCondition>),
    /// The entering source must have been cast, rather than created or returned.
    WasCast { condition: Box<TriggerCondition> },
    /// "[Subject] enters, if it entered or was cast from [zone]": it moved
    /// to the battlefield from that zone, or the spell it was (CR 400.7d)
    /// was cast from there.
    EnteredOrCastFrom {
        zone: ZoneType,
        condition: Box<TriggerCondition>,
    },
    /// "Whenever you create [a token]": the entering object came into being
    /// as a token (CR 111.1), rather than a card or a resolving spell copy
    /// that becomes a token as it enters (CR 111.12, 608.3f).
    WasCreated { condition: Box<TriggerCondition> },
    /// "Whenever [subject] is sacrificed" (CR 701.21): once per sacrificed
    /// permanent (`Object`), or once for one or more permanents sacrificed
    /// together (`Batch`, CR 603.2c), matched as they last existed on the
    /// battlefield.
    Sacrificed {
        subject: TriggerSubject,
        #[author(default = Per::Object)]
        #[serde(default, skip_serializing_if = "Per::is_object")]
        per: Per,
    },
    /// "Whenever [subject] exploits a [sacrificed]" (CR 702.110b): its
    /// exploit ability's controller sacrificed a `sacrificed` creature as
    /// that ability resolved, with `subject` still on the battlefield.
    Exploits {
        subject: TriggerSubject,
        sacrificed: CardPredicate,
    },
    /// "When an [exiled] is championed with [subject]" (CR 702.72c): the
    /// subject's champion ability exiled a matching permanent, matched as it
    /// last existed on the battlefield. Functions only while the subject is
    /// on the battlefield (CR 113.6).
    Championed {
        subject: TriggerSubject,
        exiled: CardPredicate,
    },
    /// "Whenever [subject] trains" (CR 702.149c): a resolving training
    /// ability put one or more +1/+1 counters on it.
    Trains { subject: TriggerSubject },
    /// Trigger at most once per exact source incarnation (or grant clock) each
    /// turn, regardless of wrapper order or trigger doublers.
    OnceEachTurn {
        condition: Box<TriggerCondition>,
        /// CR 603.2: "triggers only twice each turn" caps at `max`.
        #[author(default = 1)]
        #[serde(skip_serializing_if = "is_one_trigger")]
        max: u8,
    },
    /// "When [condition]": a state trigger (CR 603.8) of a battlefield
    /// source, asked of its source rather than an event ("When there are
    /// four or more page counters on Mazemind Tome"). It triggers whenever
    /// the condition holds and not again while its last occurrence waits or
    /// is on the stack.
    State(Condition),
    /// "When you cast this spell" (CR 603.2): functions while the source is
    /// a spell on the stack, and its caster controls the trigger.
    YouCastThis,
    /// "When the chosen player loses the game". In a two-seat game their
    /// loss ends the game before this could be put on the stack (CR 104.2a,
    /// 800.4a), so no event matches it.
    ChosenPlayerLoses,
    /// "When you cycle this card" (CR 702.29c).
    YouCycleThis,
    /// "When this card becomes plotted" (CR 702.170e): functions from exile,
    /// and its owner controls the trigger.
    BecomesPlotted,
    /// Spend the threshold mana on spells during one turn.
    Expend(u32),
    /// "Whenever a player casts a [predicate] spell that targets only this
    /// [permanent]": every target of the spell is this permanent. The spell
    /// is the context and its caster "that player".
    SpellTargetsOnlyThis { predicate: CardPredicate },
    /// "When [subject] enters the battlefield": once for each matching
    /// permanent (`Object`), or once for one or more matching permanents that
    /// enter simultaneously (`Batch`, CR 603.2c).
    EntersTheBattlefield {
        subject: TriggerSubject,
        #[author(default = Per::Object)]
        #[serde(skip_serializing_if = "Per::is_object")]
        per: Per,
    },
    /// The subject turns to its other face (CR 701.27), optionally matching
    /// its resulting characteristics. Some abilities also trigger on entry.
    Transforms {
        subject: TriggerSubject,
        #[serde(skip_serializing_if = "Option::is_none")]
        into: Option<CardPredicate>,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        or_enters: bool,
    },
    /// A permanent's control passes from one player to another (CR 108.4).
    /// `from` and `to` are relative to the ability's controller; the subject
    /// is matched as the permanent now is, so "a permanent you control" is
    /// written `from: You` over an unrestricted subject.
    ControlChanged {
        subject: TriggerSubject,
        from: Actor,
        to: Actor,
    },
    /// "When [subject] dies." — battlefield to graveyard (CR 700.4): once
    /// for each matching permanent (`Object`), or once for one or more
    /// matching permanents that die simultaneously (`Batch`), each matched
    /// as it last existed on the battlefield (CR 603.10a).
    Dies {
        subject: TriggerSubject,
        #[author(default = Per::Object)]
        #[serde(skip_serializing_if = "Per::is_object")]
        per: Per,
    },
    /// "When [subject] leaves the battlefield": to any other zone, looking
    /// back in time (CR 603.10a). `per` is `Batch` for "one or more ...
    /// leave" (CR 603.2c): once for the simultaneous departures.
    LeavesTheBattlefield {
        subject: TriggerSubject,
        /// Destination zone ("is put into a hand from the battlefield").
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to: Option<ZoneType>,
        /// A destination that does not count ("without dying": any zone but
        /// the graveyard, CR 700.4).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        except_to: Option<ZoneType>,
        #[author(default = Per::Object)]
        #[serde(default, skip_serializing_if = "Per::is_object")]
        per: Per,
        /// Includes exiles by mana abilities during craft payment (CR 702.167a, 605.3a).
        #[author(default = false)]
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        while_activating_craft: bool,
    },
    /// "Whenever [subject] attacks" (CR 508.1, after the declare-attackers
    /// turn-based action). `per` says whether it triggers once for each
    /// matching attacker or once per combat ("whenever you attack", "one or
    /// more ... attack"); `attackers` limits how many creatures were
    /// declared in all ("attacks alone", "and at least one other creature
    /// attack"). Per-object occurrences each carry their matching attacker as context.
    Attacks {
        subject: TriggerSubject,
        per: Per,
        attackers: AttackSize,
        #[serde(skip_serializing_if = "Actor::is_any")]
        attacked: Actor,
        #[serde(skip_serializing_if = "AttackedKind::is_any")]
        attacked_kind: AttackedKind,
        #[serde(skip_serializing_if = "Option::is_none")]
        nth: Option<u32>,
    },
    /// A creature was tapped to pay a Vehicle's crew cost or a Mount's saddle
    /// cost (CR 702.122b, 702.171c). Each flag selects one of the two.
    CrewsOrSaddles {
        subject: TriggerSubject,
        crew: bool,
        saddle: bool,
    },
    /// "Whenever [subject] blocks" binds the blocker once. With an `attacker`
    /// predicate, "blocks a creature" binds each matching attacker (CR 509.3a–b).
    Blocks {
        subject: TriggerSubject,
        #[serde(skip_serializing_if = "Option::is_none")]
        attacker: Option<CardPredicate>,
    },
    /// "Whenever [subject] becomes blocked" binds the attacker once. With a
    /// `by` predicate, "becomes blocked by a creature" binds each matching blocker (CR 509.3c–d).
    BecomesBlocked {
        subject: TriggerSubject,
        #[serde(skip_serializing_if = "Option::is_none")]
        by: Option<CardPredicate>,
    },
    /// The inner cast or entry trigger only for an object that came from
    /// `zone` ("whenever you cast a spell from exile", "whenever a permanent
    /// you control enters from exile"). `owner` limits the origin to that
    /// player's zone ("enters from your graveyard", CR 404.1, 108.3).
    FromZone {
        zone: ZoneType,
        #[serde(default, skip_serializing_if = "Actor::is_any")]
        owner: Actor,
        condition: Box<TriggerCondition>,
    },
    /// The inner cast trigger only for a prepared spell: one cast from a
    /// prepared copy ("whenever you cast a prepared spell"). Stack copies
    /// retain prepare-spell identity but do not fire cast triggers.
    Prepared { condition: Box<TriggerCondition> },
    /// "Whenever [subject] becomes monstrous" (CR 701.37); the trigger's X is
    /// the monstrosity amount (CR 701.37c).
    BecomesMonstrous { subject: TriggerSubject },
    /// "Whenever [subject] becomes saddled" (CR 702.171b): a Mount that was
    /// not saddled becomes so. One already saddled does not become saddled
    /// again, so "for the first time each turn" is this same event.
    BecomesSaddled { subject: TriggerSubject },
    /// "Whenever [subject] enlists a creature" (CR 702.154c): the attacker
    /// tapped a nonattacking creature to pay its enlist cost.
    Enlists { subject: TriggerSubject },
    /// "Whenever [subject] becomes tapped."
    BecomesTapped {
        subject: TriggerSubject,
        /// Only a tap paid toward this cost ("becomes tapped to pay a
        /// teamwork cost"); `None` matches any tap.
        #[serde(skip_serializing_if = "Option::is_none")]
        toward: Option<Toward>,
        #[author(default = Per::Object)]
        #[serde(skip_serializing_if = "Per::is_object")]
        per: Per,
        /// "...for the first time each turn": only a permanent's first tap
        /// of the turn (entering tapped is no tap).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        first_this_turn: bool,
        /// "Whenever you tap an untapped creature an opponent controls":
        /// only a tap this player performed (CR 701.26a). A regeneration
        /// tap (CR 701.19a) has no performer, so it matches only `AnyPlayer`.
        #[author(default = Actor::AnyPlayer)]
        #[serde(default, skip_serializing_if = "Actor::is_any")]
        by: Actor,
    },
    /// "Whenever [subject] becomes untapped": a tapped permanent untaps,
    /// in its untap step or otherwise; a stun counter removed instead
    /// (CR 122.1d) is no untapping. With `Per::Batch`, "whenever you untap
    /// one or more permanents": one trigger per simultaneous untap (CR 502.3,
    /// 603.2c) remembering the permanents that untapped.
    BecomesUntapped {
        subject: TriggerSubject,
        #[author(default = Per::Object)]
        #[serde(default, skip_serializing_if = "Per::is_object")]
        per: Per,
    },
    /// "Whenever [subject] is tapped for mana."
    TappedForMana { subject: TriggerSubject },
    /// "Whenever [subject] becomes the target of a [spell] [or ability]
    /// [`by`] control[s]." Ward (CR 702.21) is the opponent's spell or
    /// ability form. `spell` restricts the targeting object to a spell
    /// matching it ("an Aura spell", "a spell you control"); an ability on
    /// the stack is never a spell (CR 113.8). The triggering spell or ability
    /// is threaded to the ability's effects as the trigger context target.
    BecomesTargeted {
        subject: TriggerSubject,
        #[serde(skip_serializing_if = "Actor::is_opponent")]
        by: Actor,
        #[serde(skip_serializing_if = "Option::is_none")]
        spell: Option<CardPredicate>,
        /// "Whenever a player or permanent becomes the target": players
        /// matching this actor ("you", "an opponent", any player) are
        /// targets too (CR 115.1).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        players: Option<Actor>,
        /// Only an ability on the stack matches, never a spell.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        abilities_only: bool,
        /// "[subject] or a [subject] spell": spells on the stack matching
        /// `subject` are targets too (CR 115.1).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        spells: bool,
        /// Valiant (CR 603.2): only the first time this turn the permanent
        /// becomes the target of a spell or ability controlled by a seat
        /// matching `by`.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        first_this_turn: bool,
    },
    /// "Whenever a creature you control attacking causes a triggered ability
    /// of that creature to trigger": that ability, once on the stack, is the
    /// trigger's context.
    YourAttackingCreatureTriggers,
    /// A Saga's chapter ability (CR 715.2b): triggers as lore counters put
    /// on this Saga bring their number from below `chapter` to at least it.
    /// Abilities printed "I, II" are one ability per chapter.
    Chapter { chapter: u8 },
    /// "When this Class becomes level N" (CR 717.2a): the source's level
    /// reaches `level`.
    BecomesClassLevel(u8),
    /// Triggers once when a placement crosses this count on the source.
    NthCounter { kind: CounterKind, nth: u8 },
    /// "When the last [kind] counter is removed from [subject]": a removal
    /// that leaves none of a kind that had some (CR 702.63a).
    LastCounterRemoved {
        subject: TriggerSubject,
        kind: CounterKind,
    },
    /// "Whenever [who] puts one or more [kind] counters on [subject]": once
    /// per permanent per placement, whichever objects the subject watches
    /// (`This` for "on this creature"). No `kind` is counters of any kind.
    /// Entry counters (CR 122.6) count. The trigger's X is how many were put.
    PutsCountersOn {
        who: Actor,
        #[serde(skip_serializing_if = "Option::is_none")]
        kind: Option<CounterKind>,
        subject: TriggerSubject,
        #[author(default = Per::Object)]
        #[serde(skip_serializing_if = "Per::is_object")]
        per: Per,
        /// Also watches counters put on players ("on a permanent or
        /// player"); the subject then matches only permanents.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        players: bool,
        /// "...if it's the first time counters have been put on that
        /// creature this turn" (CR 122.6).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        first_this_turn: bool,
    },
    /// "Whenever [who] casts a [predicate] spell" (CR 601.2i); with `nth`,
    /// only the Nth matching spell its caster cast this turn ("whenever
    /// you cast your second spell each turn"). The caster is "that player".
    Casts {
        who: Actor,
        predicate: CardPredicate,
        nth: Option<u32>,
        /// "your second or later spell each turn": at least this many matching
        /// spells cast by the caster this turn, the new one included.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        min_nth: Option<u32>,
        /// What the spell must target as it is cast ("a spell that targets
        /// this creature").
        #[author(default = SpellTargetFilter::Any)]
        #[serde(skip_serializing_if = "SpellTargetFilter::is_any")]
        targets: SpellTargetFilter,
        /// Whose card the spell is, relative to the trigger's controller
        /// ("a spell you don't own").
        #[serde(skip_serializing_if = "Actor::is_any")]
        owner: Actor,
        /// The zone the spell was cast from ("from your hand"), read as it
        /// is cast so a later counter or exile can't change the answer.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cast_from: Option<ZoneType>,
        /// "from anywhere other than [your] hand": the spell was not cast
        /// from a hand. With `nth`, only earlier casts from outside a hand
        /// count toward the Nth ("the first time each turn you've cast a
        /// spell from anywhere other than your hand").
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        cast_outside_hand: bool,
        /// Require a Magic card for this cast and earlier casts counted by
        /// `nth`. A cast copy is a spell but never a card (CR 108.2, 707.12).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        card_only: bool,
        /// "a spell they don't own": relative to the caster, where `owner`
        /// is relative to the trigger's controller.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        not_owned_by_caster: bool,
        /// "a modal spell" (CR 700.2a): the spell has two or more modes to
        /// choose among, as `WhenKicked::Instead` pairs do not.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        modal: bool,
    },
    /// "Whenever [who] copies a [predicate] spell" (CR 707.10): once for
    /// each copy put onto the stack. Casting a copy is `Casts`.
    CopiesSpell {
        who: Actor,
        predicate: CardPredicate,
    },
    /// "Whenever [who] draws a card"; with `nth`, only that player's Nth
    /// draw this turn (see `PlayerTurnHistory::cards_drawn`). The drawer is
    /// "that player".
    Draws {
        who: Actor,
        /// Exclude the first card drawn in each of that player's draw steps.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        except_first_in_draw_step: bool,
        nth: Option<u32>,
        /// Event-time restriction on the player who performed the action (CR 603.2).
        /// "You" within this condition refers to that player.
        #[serde(skip_serializing_if = "Option::is_none", default)]
        player_condition: Option<Box<Condition>>,
    },
    GainsLife {
        who: Actor,
        nth: Option<u32>,
        /// Event-time restriction on the player who performed the action (CR 603.2).
        /// "You" within this condition refers to that player.
        #[serde(skip_serializing_if = "Option::is_none", default)]
        player_condition: Option<Box<Condition>>,
    },
    /// "Whenever [who] activates a loyalty ability" (CR 606); with
    /// `min_counters_removed`, only an activation whose cost removed at
    /// least that many loyalty counters ("if you removed two or more loyalty
    /// counters to activate it"). The activating player is "that player".
    ActivatesLoyaltyAbility {
        who: Actor,
        #[serde(skip_serializing_if = "crate::is_zero")]
        min_counters_removed: u32,
    },
    /// "Whenever [who] commit(s) a crime" (CR 700.13): [who] cast a spell,
    /// activated an ability, or put a triggered ability on the stack that
    /// targets an opponent, an opponent's permanent, spell, or ability, or a
    /// card in an opponent's graveyard.
    CommitsCrime { who: Actor },
    /// "Whenever [who] activates an ability of a [source]" (CR 602.2b),
    /// mana abilities included (CR 605.3b). The source is a permanent as it
    /// is or last existed on the battlefield (CR 109.2). The activating
    /// player is "that player".
    ActivatesAbility {
        who: Actor,
        #[author(default)]
        #[serde(default, skip_serializing_if = "CardPredicate::is_default")]
        source: CardPredicate,
        /// "an exhaust ability" (CR 702.177a): only exhaust activations.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        exhaust_only: bool,
        /// "that isn't a mana ability" (CR 605.3b): only activations that
        /// use the stack.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        nonmana_only: bool,
        /// "an ability that targets a creature or player" (CR 115.1): what
        /// the activation's chosen targets must include. A mana ability has
        /// no targets (CR 605.1a), so a filter never matches one.
        #[author(default = SpellTargetFilter::Any)]
        #[serde(skip_serializing_if = "SpellTargetFilter::is_any")]
        targets: SpellTargetFilter,
        /// "an ability" of a source in any zone, a card in a hand, graveyard
        /// or exile included (CR 602.2b); lifts only the battlefield
        /// requirement, `source` still filters.
        #[author(default = false)]
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        any_zone: bool,
    },
    /// "Whenever [who] loses life" (CR 119.3): once per committed decrease
    /// of a life total, damage included; prevented or replaced loss that
    /// leaves the total unchanged is no event. The life actually lost is the
    /// trigger's amount (`EffectValue::TriggeringAmount`, "that much") and
    /// the loser is "that player".
    LosesLife { who: Actor },
    /// "At the beginning of [whose] [step]": `whose` is asked of the active
    /// player, who is "that player".
    ///
    /// With `attached_controller`, the step of the player this source's
    /// attachment answers for (CR 303.4): the enchanted player's, or the
    /// enchanted permanent's controller's. That player must be the active one,
    /// and `whose` is ignored.
    BeginningOf {
        step: TurnStep,
        whose: Actor,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        attached_controller: bool,
        /// The step of the opponent this source's entry choice named (CR
        /// 607.2d, 503.1): that player must be the active one, and `whose` is
        /// ignored.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        chosen_player: bool,
    },
    /// "Whenever [who] [does one of these keyword actions]": once per
    /// search (even one that finds nothing, CR 701.23), scry with a count
    /// above zero (CR 701.22), completed surveil (CR 701.25), bending
    /// instruction or waterbend payment. The performer is "that player".
    Performs {
        who: Actor,
        any_of: Vec<KeywordAction>,
    },
    /// "Whenever a [predicate] card is put into [whose] graveyard from
    /// anywhere" (Bloodchief Ascension) or except from a specific zone
    /// (Disa the Restless): once per card, never a token
    /// (tokens are not cards); the graveyard's owner is "that player".
    PutIntoGraveyard {
        whose: Actor,
        predicate: CardPredicate,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        except_from: Option<ZoneType>,
        #[author(default = Per::Object)]
        #[serde(skip_serializing_if = "Per::is_object")]
        per: Per,
    },
    /// "Whenever a [predicate] card leaves [whose] graveyard" (`Per::Object`)
    /// or "whenever one or more [predicate] cards leave [whose] graveyard"
    /// (`Per::Batch`), looking back to the cards as they were there (CR
    /// 603.10a). Tokens are not cards.
    LeavesGraveyard {
        whose: Actor,
        #[serde(default, skip_serializing_if = "CardPredicate::is_default")]
        predicate: CardPredicate,
        per: Per,
    },
    /// "Whenever one or more cards are put into exile from [from]": once for
    /// each simultaneous move, looking back to the sources before it (CR
    /// 603.10a). Tokens are not cards.
    PutIntoExile {
        from: ZoneSet,
        /// Whose cards: owned by this actor relative to the watcher's
        /// controller ("one or more cards you own are put into exile").
        #[author(default = Actor::AnyPlayer)]
        #[serde(skip_serializing_if = "Actor::is_any")]
        whose: Actor,
        /// What each one was where it left (CR 603.10a): "creature cards in
        /// your graveyard", "creatures you control".
        #[author(default)]
        #[serde(default, skip_serializing_if = "CardPredicate::is_default")]
        predicate: CardPredicate,
        /// Tokens count too (CR 111.7): "creatures you control" that cease
        /// in exile still trigger.
        #[author(default = false)]
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        include_tokens: bool,
        /// `whose` names the battlefield controller, not the owner, for
        /// objects leaving the battlefield (CR 108.4, 603.10a).
        #[author(default = false)]
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        controlled_on_battlefield: bool,
    },
    /// "Whenever one or more cards are put into a library from anywhere
    /// but a library": once for each simultaneous move, looking back to the
    /// sources before it (CR 603.10a). Tokens are not cards (CR 111.7).
    PutIntoLibrary,
    /// "Whenever [subject] deals combat damage to [to]" (CR 510.2), with
    /// prevented damage excluded. `to` is a player matching that actor, or
    /// `None` for any recipient ("deals combat damage"); then each creature
    /// that does triggers once with its total that step as the triggering amount ("that many")
    /// and itself as "it". `per` says whether it triggers once for each
    /// creature that does or once per combat damage step ("one or more").
    DealsCombatDamage {
        subject: TriggerSubject,
        to: Option<Actor>,
        per: Per,
    },
    /// "Whenever [source] deals [kind] damage to [to]" (CR 120.2): once per
    /// committed damage event, prevented damage excluded, or with
    /// `Per::Batch` once for each simultaneous damage event, whose summed
    /// damage is the amount (CR 603.2c). The source is any
    /// object that dealt it, a spell included, matched as it is or last was
    /// with its controller (CR 120.2b); an empty predicate is "a source".
    /// The damage dealt is the trigger's amount (`EffectValue::TriggeringAmount`,
    /// "that many"), a damaged player is "that player", and the source is
    /// the triggering object. `DealsCombatDamage` keeps its once-per-batch
    /// combat-hit form for pinned pilots.
    DealsDamage {
        kind: DamageKind,
        source: TriggerSubject,
        to: DamageRecipientFilter,
        #[author(default = Per::Object)]
        #[serde(skip_serializing_if = "Per::is_object")]
        per: Per,
        /// "deals 4 or more damage": the trigger's amount must reach this.
        #[serde(skip_serializing_if = "Option::is_none")]
        min_amount: Option<u32>,
        /// "deals exactly 1 damage" (with `min_amount`): the amount may not
        /// exceed this.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_amount: Option<u32>,
        /// "deals damage to a creature equal to that creature's toughness"
        /// (CR 120.3): the damage amount must equal the recipient's
        /// toughness as the damage was dealt.
        #[author(default = false)]
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        equal_to_recipient_toughness: bool,
    },
    /// "Whenever [subject] is dealt [kind] damage" (CR 120.3): once for each
    /// matching permanent dealt damage in one simultaneous damage event,
    /// however many sources dealt it (CR 510.2), with prevented damage
    /// excluded. The total is the triggering amount ("that much damage")
    /// and the damaged permanent is the triggering object.
    IsDealtDamage {
        subject: TriggerSubject,
        kind: DamageKind,
        /// "is dealt 3 or more damage": the one simultaneous damage event's
        /// total must reach this (CR 510.2).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        min_amount: Option<u32>,
        /// "is dealt excess damage" (CR 120.4a): only damage beyond lethal
        /// counts.
        #[author(default = false)]
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        excess_only: bool,
        /// `Per::Batch` ("one or more ... are dealt"): once for each
        /// simultaneous damage batch (CR 603.2c).
        #[author(default = Per::Object)]
        #[serde(skip_serializing_if = "Per::is_object")]
        per: Per,
    },
    /// "When [who] play[s] a card exiled with this" (CR 607.2a): a land
    /// played or a spell cast (on its cast, CR 601.2i) from exile while it
    /// is linked to this exact object's ability. A later incarnation of the
    /// source has no link (CR 400.7).
    PlaysExiledWithThis { who: Actor },
    /// "Whenever [who] play[s] a [predicate] land" (CR 305.1): the land play
    /// special action, not a land put onto the battlefield by an effect. The
    /// land is the triggering object as it entered; the player who played it
    /// is "that player".
    PlaysLand {
        who: Actor,
        /// Minimum one-based play number this turn, fixed when the land is played (CR 603.4).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        min_nth: Option<u32>,
        predicate: CardPredicate,
        /// The zone the land was played from ("a land from exile").
        #[serde(default, skip_serializing_if = "Option::is_none")]
        played_from: Option<ZoneType>,
        /// "a land from anywhere other than your hand".
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        outside_hand: bool,
        /// "Whenever you play another land": not the source itself.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        another: bool,
    },
    /// The inner condition, for an ability that functions only while its
    /// card is in its owner's graveyard (CR 113.6k): "you" is the owner, and
    /// the ability's source is that graveyard object.
    InGraveyard { condition: Box<TriggerCondition> },
    /// The inner condition only while `holds` is true for the ability's
    /// controller as the event happens ("attacks while saddled", "during
    /// your turn"). A possession gate ("as long as ..., has [ability]") is a
    /// static grant instead (CR 113.3d); intervening-if clauses are
    /// `TriggeredAbility::intervening_if`.
    While {
        holds: Condition,
        condition: Box<TriggerCondition>,
    },
    /// Match the face now showing (CR 708.8, 603.2). `by` limits it to the
    /// player who turned the permanent face up ("whenever you turn a
    /// permanent face up"), which need not be its controller.
    TurnedFaceUp {
        subject: TriggerSubject,
        #[author(default = Actor::AnyPlayer)]
        #[serde(default, skip_serializing_if = "Actor::is_any")]
        by: Actor,
    },
    /// CR 709.5, 116.2k: "When you unlock this door" — the source's own door.
    UnlocksDoor { door: crate::permanent::RoomDoor },
    /// CR 709.5e: "Whenever you fully unlock a Room" — a door unlock that
    /// leaves both doors of a Room `who` controls unlocked.
    FullyUnlocksRoom { who: Actor },
    /// CR 701.3a, 603.2: the subject Aura, Equipment or Fortification became
    /// attached to a permanent; `Triggering` is the host it attached to and
    /// the attachment is remembered. The host must be `host_whose` and match
    /// `host`, and with `host_mana_value_at_most_attachment` its mana value
    /// is at most the attachment's (CR 202.3e: `{X}` is 0 on the battlefield).
    BecomesAttached {
        subject: TriggerSubject,
        #[author(default)]
        #[serde(default, skip_serializing_if = "Whose::is_any")]
        host_whose: Whose,
        #[author(default)]
        #[serde(default, skip_serializing_if = "CardPredicate::is_default")]
        host: CardPredicate,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        host_mana_value_at_most_attachment: bool,
    },
    /// CR 508.3f, 509.3g: unblocked when blocker declaration finishes.
    AttacksUnblocked {
        subject: TriggerSubject,
        #[author(default = Per::Object)]
        #[serde(skip_serializing_if = "Per::is_object")]
        per: Per,
        #[serde(skip_serializing_if = "Actor::is_any")]
        attacked: Actor,
        #[serde(skip_serializing_if = "AttackedKind::is_any")]
        attacked_kind: AttackedKind,
    },
    /// "This ability triggers only once" (CR 603.2h): the source incarnation
    /// puts it on the stack at most once (CR 400.7). A trigger that an
    /// intervening "if" (CR 603.4) keeps off the stack does not spend it.
    Once { condition: Box<TriggerCondition> },
    /// "Whenever [subject] explores" (CR 701.44a), after the explore finishes,
    /// even if the explorer left the battlefield (CR 701.44c). `revealed`
    /// restricts the card revealed by that explore (CR 701.44d); an explore
    /// that revealed nothing matches no `revealed` restriction.
    Explores {
        subject: TriggerSubject,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        revealed: Option<CardPredicate>,
    },
    /// "Whenever you scry and put one or more cards on the bottom" (CR 701.22a):
    /// a scry that bottomed at least one card; the amount is how many.
    ScryToBottom { who: Actor },
}

/// The one vocabulary for "if ..." and "as long as ...": a question asked
/// of a specific controller ("you"). Each evaluation site supplies the roles
/// listed by [`Condition::needs`]. `Effect::If` and `Effect::RepeatWhile` can
/// also read the resolving spell or ability.
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    crate::walk::Walk,
)]
#[author(tag = "if")]
pub enum Condition {
    Compare {
        left: Box<EffectValue>,
        op: CompareOp,
        right: Box<EffectValue>,
    },
    /// "if the number of [value] is a prime number" (CR 107.1): a whole
    /// number of at least 2 with no positive divisors but 1 and itself.
    IsPrime(Box<EffectValue>),
    /// "If it's day" / "if it's night" (CR 732.1): false while it is
    /// neither.
    DayNight(DayNight),
    OwnsMeldPair {
        partner: String,
    },
    YourTurn,
    DuringCombat,
    /// "Before the combat damage step" (CR 506.1, 510): no combat damage
    /// step of the turn's first combat phase has begun, and no later combat
    /// phase or postcombat main phase has been reached.
    BeforeCombatDamage,
    /// "During your main phase" pairs this with `YourTurn` (CR 505.1).
    DuringMainPhase,
    /// "During [an] end step" (CR 513.1); pair with `YourTurn` for "your".
    DuringEndStep,
    /// "During your untap step" (CR 502): the untap step is under way; pair
    /// with `YourTurn` for "your".
    DuringUntapStep,
    /// "If it's the first combat phase / end step of the turn": the
    /// occurrence is under way and none like it began earlier this turn.
    /// Skipped phases and steps never began (CR 500.11).
    FirstOfTurn(TurnOccurrence),
    Always,
    /// "if a graveyard has `count` or more cards in it": any player's
    /// graveyard (Visions of Beyond).
    AnyGraveyardAtLeast {
        count: usize,
    },
    /// "if you control `count` or more [predicate] permanents with different names".
    ControlsDistinctNamesAtLeast {
        count: usize,
        predicate: CardPredicate,
        /// Count each name of a multi-name permanent: a Room with both doors
        /// unlocked has two names, one with none has none (CR 201.2b, 709.5c).
        #[author(default = false)]
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        split_names: bool,
    },
    /// "as long as you have `count` or more unspent mana" (both pools).
    UnspentManaAtLeast {
        count: u32,
    },
    /// "As long as you have an enduring story" (CR 702.195a): the
    /// controller has the designation, which lasts for the rest of the game.
    HasEnduringStory,
    /// "As long as you've completed a dungeon" (CR 309.7).
    CompletedDungeon,
    /// "if you have the city's blessing" (CR 702.131c): the controller has
    /// the designation, which lasts for the rest of the game.
    HasCitysBlessing,
    /// "As long as your speed is 4" (CR 702.178a, 702.179e): the controller
    /// has maximum speed. Graveyard abilities read the card owner's speed.
    HasMaxSpeed,
    /// "if [N or more] [quality] attacked this combat": counts objects
    /// declared as attackers in this combat (CR 508.1a), including ones
    /// since removed from it; creatures put onto the battlefield attacking
    /// never count (CR 508.4). Reads last known information once they leave.
    /// `count` defaults to 1 ("a [quality] attacked").
    AttackedThisCombat {
        #[author(default = 1)]
        #[serde(skip_serializing_if = "is_one_attacker")]
        count: usize,
        predicate: CardPredicate,
    },
    /// "if a [quality] is attacking you": a matching creature's combat
    /// defender is the controller. Attacking your planeswalker or battle is
    /// not attacking you (CR 506.3, 508.1b).
    AttackingYou(CardPredicate),
    /// "if a [nonland] permanent [who] controlled left the battlefield this
    /// turn" (disappear, void): read from each matching player's turn
    /// history, counted under the controller it last had.
    PermanentLeftThisTurn {
        who: Actor,
        nonland: bool,
    },
    /// "if [who] cast a spell for its warp cost this turn" (void's second
    /// half, CR 702.185).
    WarpedThisTurn {
        who: Actor,
    },
    /// "if you've cast a [predicate] spell this turn", read from the
    /// turn's recorded casts as each spell was cast. `from_hand` narrows it
    /// to casts from the caster's hand (CR 601.2a): "if you haven't cast a
    /// spell from your hand this turn".
    #[serde(serialize_with = "serialize_cast_this_turn")]
    CastThisTurn {
        #[author(default = Actor::You)]
        who: Actor,
        #[author(flatten)]
        spell: CardPredicate,
        #[author(default)]
        from_hand: bool,
    },
    /// "If this spell is the first spell you've cast this game" (CR 601.2i):
    /// this spell's own cast was its controller's first, asked of the spell
    /// itself so a later response cast changes nothing. A copy was never
    /// cast (CR 707.10), so it is not. Asked while the cast is announced
    /// (CR 601.2b, "if you haven't cast a spell this game" as an alternative
    /// cost's gate), no cast is recorded yet and the cast about to be
    /// recorded would be the first.
    FirstSpellOfGame,
    /// "if you've cast another [predicate] spell this turn": a recorded cast
    /// other than the resolving spell. A copy of a spell was never cast (CR
    /// 707.10), so for a copy the original counts.
    CastAnotherThisTurn(CardPredicate),
    /// "if you've cast another spell named X this game" (CR 601.2i, 201.5b):
    /// a spell with that name other than the resolving one, cast by the
    /// controller in any turn. A copy was never cast (CR 707.10).
    CastAnotherNamedThisGame {
        named: Box<str>,
    },
    /// "if you've done all four this turn": waterbent, earthbent, firebent
    /// and airbent.
    BentAllFourThisTurn,
    /// At least one alternative holds ("as long as you control a land
    /// creature or a land entered the battlefield under your control this
    /// turn").
    AnyOf(Vec<Condition>),
    AllOf(Vec<Condition>),
    /// The condition does not hold ("during an opponent's turn" is not
    /// `YourTurn`).
    Not(Box<Condition>),
    /// Whether a matching player performed any of these keyword actions this turn.
    PerformedThisTurn {
        who: Actor,
        any_of: Vec<KeywordAction>,
    },
    /// Whether this exact battlefield incarnation has dealt combat damage.
    SourceDealtCombatDamage,
    /// Whether this exact battlefield incarnation has dealt damage of any
    /// kind (CR 120.2, 400.7).
    SourceDealtDamage,
    /// "if this dealt damage to another creature this turn" (CR 120.2,
    /// 400.7): a creature, at the time or now, other than the source.
    SourceDamagedCreatureThisTurn,
    /// "if an opponent was dealt combat damage by a legendary creature this
    /// turn": a matching player was dealt combat damage this turn by a source
    /// that matched [source] as it dealt that damage (CR 510.2), whatever it
    /// has become or wherever it has gone since.
    DealtCombatDamageBy {
        who: Actor,
        source: CardPredicate,
    },
    /// "As you cast this spell, if [condition]": the inner condition judged
    /// for the caster as the spell finished being cast (CR 601.2i), kept
    /// through resolution (CR 608.2h). A copy was not cast (CR 707.10), so
    /// it is false. A face holds at most one distinct inner condition.
    AsCast(Box<Condition>),
    /// The spell or the spell that became this permanent was kicked (CR 702.33).
    Kicked,
    /// The spell that became this permanent was cast with its offspring cost
    /// paid (CR 702.175a); never `Kicked`.
    // compatibility: remove in 0.5.0 (additional-cost conditions)
    OffspringPaid,
    /// The gift was promised as the spell or the spell that became this
    /// permanent was cast (CR 702.174a).
    // compatibility: remove in 0.5.0 (additional-cost conditions)
    GiftPromised,
    /// The source spell paid the specified printed additional cost at least once.
    AdditionalCostPaid(AdditionalCostKind),
    /// The spell or the spell that became this permanent was cast and paid
    /// part of its cost toward `Toward` (web-slinging, CR 702.188a). A copy
    /// was never cast, so it paid nothing (CR 707.10).
    PaidToward(Toward),
    /// The spell or the spell that became this permanent was cast paying the
    /// cost of a play permission's keyword (mayhem). A copy of such a spell
    /// keeps the paid cost (CR 707.10).
    CastWithKeyword(crate::permission::PlayKeyword),
    /// The entering, resolving or settled spell was cast (not a copy),
    /// optionally from a particular zone and/or a zone owned by `owner`
    /// (CR 400.7d keeps the zone on the permanent it became).
    CastFrom {
        zone: Option<ZoneType>,
        owner: Option<Actor>,
    },
    /// Resolution only: the frame's primary permanent target matches the
    /// restrictions, using last known information after it leaves. "Another"
    /// excludes the source's exact object (CR 400.7).
    TargetMatches {
        #[serde(default, skip_serializing_if = "Whose::is_any")]
        whose: Whose,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        another: bool,
        #[serde(default, skip_serializing_if = "CardPredicate::is_default")]
        predicate: CardPredicate,
    },
    /// Resolution only: a permanent the latest instruction moved off the
    /// battlefield matched, as it last existed ("if a creature you
    /// controlled was destroyed this way").
    MovedMatching {
        #[serde(default, skip_serializing_if = "Whose::is_any")]
        whose: Whose,
        /// "Another" excludes the source's exact object (CR 400.7).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        another: bool,
        #[serde(default, skip_serializing_if = "CardPredicate::is_default")]
        predicate: CardPredicate,
    },
    /// Resolution only: every chosen target passed its legality check (CR 608.2b).
    AllTargetsLegal,
    /// Source question: the ability's source permanent is tapped ("if Katara
    /// is tapped").
    SourceTapped,
    /// Source question: the ability's source is still the same permanent on
    /// the battlefield (CR 400.7), not a new object after it left.
    SourceOnBattlefield,
    /// Source question: the source creature is attacking and no other
    /// creature is (CR 506.5), read from live combat so a partner removed
    /// from combat leaves it attacking alone.
    SourceAttackingAlone,
    /// The source permanent is an attacking creature.
    SourceAttacking,
    /// The source was declared as an attacker this combat (CR 508.1a), even
    /// after it left combat; a creature put onto the battlefield attacking
    /// was never declared (CR 508.4).
    SourceAttackedThisCombat,
    SourceUnprepared,
    /// "∞ —": the source is harnessed (CR 702.186a).
    SourceHarnessed,
    /// "while saddled": the source Mount is saddled (CR 702.171b).
    SourceSaddled,
    /// "This Class is level N" exactly (CR 717.2d); a Class with no level
    /// record is level 1.
    SourceClassLevel(u8),
    /// "As long as this Class is level N or greater".
    SourceClassLevelAtLeast(u8),
    /// This anchor word was chosen as the source entered (CR 607.2d). False
    /// for a source that made no choice.
    SourceChosenAnchorWord(String),
    /// The exact ability source has these current characteristics.
    SourceMatches(CardPredicate),
    /// Triggering question: the permanent whose event fired the trigger has
    /// (or, once it has left, had) counters on it ("if it had counters on
    /// it").
    TriggeringHadCounters,
    /// Triggering question: the permanent whose event fired the trigger
    /// matches [predicate] now, or, once it has left, matched it as it last
    /// existed ("if it was attacking", CR 603.10a).
    TriggeringMatches(CardPredicate),
    /// Resolution only: a card the scope's latest mill, discard or reveal found matches
    /// [predicate] ("When you discard a nonland card this way").
    CardsThisWayMatch(CardPredicate),
    /// Resolution only: two distinct objects selected by `of` share a color
    /// (CR 105.2). Colorless is the absence of a color.
    ObjectsShareColor {
        of: Box<ObjectSelector>,
    },
    /// Resolution only: two distinct objects selected by `of` share a name
    /// (CR 201.2a); a split card has both its names (CR 709.4a).
    ObjectsShareName {
        of: Box<ObjectSelector>,
    },
    /// Resolution only: one card type (CR 205.2a) is common to every object
    /// selected by `of`; true of none or one ("all cards exiled with this
    /// Saga share a card type"). With `any_pair`, two distinct objects
    /// share a card type instead ("two cards that share a card type").
    ObjectsShareCardType {
        of: Box<ObjectSelector>,
        #[author(default = false)]
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        any_pair: bool,
    },
    /// Rechecked as the trigger resolves (CR 603.4): at least this many of
    /// the attackers it remembers are attacking you and/or planeswalkers you
    /// control. An attacker that left the battlefield still counts as it was
    /// declared (CR 603.10a, 2-player: every attacker is at you or your
    /// planeswalkers); one removed from combat does not (CR 506.4).
    /// Declaration already judged the same question.
    RememberedAttackersAtYou(u8),
    /// At least one selected attachment is attached to a permanent allowed by
    /// `host` and matching `predicate`
    /// ("if it's attached to a creature you control").
    AttachedTo {
        attachment: Box<ObjectSelector>,
        #[serde(default, skip_serializing_if = "Whose::is_any")]
        host: Whose,
        predicate: CardPredicate,
    },
    /// Resolution only: the spell whose casting triggered the ability
    /// matches [predicate] ("If that spell is a Lesson").
    TriggeringSpellMatches(CardPredicate),
    /// The spell whose casting triggered the ability, as it is or last
    /// existed on the stack, was cast with mana an object matching
    /// [predicate] produced ("if mana from a Treasure was spent to cast
    /// it", CR 601.2h, CR 106.3). Sacrificing such an object for another
    /// cost spends no mana from it.
    TriggeringSpellManaFrom(CardPredicate),
    /// Resolution only: the frame's primary target was a card in a
    /// graveyard that this resolution exiled, and it matches [predicate]
    /// ("If a creature card is exiled this way").
    TargetCardExiled(CardPredicate),
    /// Resolution only: the resolution's latest `Move`, `Sacrifice` or
    /// `Destroy` moved at least one object ("If you do", "if a creature is
    /// destroyed this way").
    Moved,
    /// Resolution only: the scope's latest coin flip was won by the player
    /// who flipped it ("If you win the flip", CR 705.2).
    WonFlip,
    /// Resolution only: the scope's latest `PutCounters` placed at least one
    /// counter ("When you do" after putting counters, CR 603.12).
    CountersPut,
    /// Resolution only: the scope's latest `Suspect` made a permanent
    /// suspected ("If you do", CR 701.60a-b; not when already suspected or
    /// prevented by CR 101.2).
    Suspected,
    /// You put a counter (of `kind`, or any kind when `None`) on this
    /// permanent's current battlefield appearance this turn (CR 122.6, 400.7).
    /// A Saga's lore counter counts as it enters (CR 715.3a), and the exact
    /// source still answers after leaving the battlefield (CR 607.2a).
    PutCounterOnSourceThisTurn {
        #[serde(skip_serializing_if = "Option::is_none")]
        kind: Option<CounterKind>,
    },
    /// The resolving spell was cast with mana from a matching producer
    /// (CR 601.2h, 106.3).
    SpellManaFrom(CardPredicate),
    /// CR 702.62b: this card is suspended.
    SourceSuspended,
    /// "if you're the monarch" / "if an opponent is the monarch" / "unless
    /// that player is the monarch" (CR 726.1): the one monarch, if any, is a
    /// player `who` selects. Read without an effect frame, only `You`,
    /// `EachOpponent`, `EachPlayer` and `AttachedController` mean anything.
    Monarch {
        who: PlayerSelector,
    },
}

/// Keep the predicate-only encoding for unqualified casts by you.
fn serialize_cast_this_turn<S: serde::Serializer>(
    who: &Actor,
    spell: &CardPredicate,
    from_hand: &bool,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    use serde::Serialize;

    #[derive(Serialize)]
    struct CastBy<'a> {
        who: &'a Actor,
        spell: &'a CardPredicate,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        from_hand: bool,
    }

    if who.is_you() && !from_hand {
        spell.serialize(serializer)
    } else {
        CastBy {
            who,
            spell,
            from_hand: *from_hand,
        }
        .serialize(serializer)
    }
}

impl TriggerCondition {
    /// "When [subject] dies", once for each matching permanent.
    pub fn dies(subject: TriggerSubject) -> Self {
        Self::Dies {
            subject,
            per: Per::Object,
        }
    }

    /// The tapper and permanent filter of "whenever [who] tap[s] a
    /// [predicate] for mana". A delayed watcher of this shape that adds mana
    /// is a mana ability (CR 605.1b).
    pub fn mana_tap(&self) -> Option<(Actor, &CardPredicate)> {
        match self {
            Self::TappedForMana {
                subject:
                    TriggerSubject::Matching {
                        whose,
                        predicate,
                        another: false,
                    },
            } if whose.owned_by.is_any() => Some((whose.controlled_by, predicate)),
            _ => None,
        }
    }

    /// "Whenever [who] casts a [predicate] spell", any spell of the turn.
    pub fn casts(who: Actor, predicate: CardPredicate) -> Self {
        TriggerCondition::Casts {
            who,
            predicate,
            nth: None,
            min_nth: None,
            targets: SpellTargetFilter::Any,
            owner: Actor::AnyPlayer,
            cast_from: None,
            cast_outside_hand: false,
            card_only: false,
            not_owned_by_caster: false,
            modal: false,
        }
    }

    /// "Whenever [who] play[s] a [predicate] land", from any zone.
    pub fn plays_land(who: Actor, predicate: CardPredicate) -> Self {
        TriggerCondition::PlaysLand {
            who,
            min_nth: None,
            predicate,
            played_from: None,
            outside_hand: false,
            another: false,
        }
    }

    /// Restrict a spell cast or land play to anywhere outside a hand.
    pub fn from_outside_hand(mut self) -> Self {
        match &mut self {
            Self::Casts {
                cast_outside_hand: outside_hand,
                ..
            }
            | Self::PlaysLand { outside_hand, .. } => *outside_hand = true,
            _ => {}
        }
        self
    }

    /// Restrict a spell cast or land play to the given zone.
    pub fn from_zone(mut self, zone: ZoneType) -> Self {
        match &mut self {
            Self::Casts {
                cast_from: from, ..
            }
            | Self::PlaysLand {
                played_from: from, ..
            } => *from = Some(zone),
            _ => {}
        }
        self
    }

    /// "At the beginning of [whose] [step]".
    pub const fn beginning_of(step: TurnStep, whose: Actor) -> Self {
        TriggerCondition::BeginningOf {
            step,
            whose,
            attached_controller: false,
            chosen_player: false,
        }
    }

    /// "Whenever [subject] attacks", whatever else attacks with it.
    /// "Whenever [subject] crews a Vehicle".
    pub fn crews(subject: TriggerSubject) -> Self {
        Self::CrewsOrSaddles {
            subject,
            crew: true,
            saddle: false,
        }
    }

    /// "Whenever [subject] saddles a Mount or crews a Vehicle".
    pub fn crews_or_saddles(subject: TriggerSubject) -> Self {
        Self::CrewsOrSaddles {
            subject,
            crew: true,
            saddle: true,
        }
    }

    pub const fn attacks(subject: TriggerSubject, per: Per) -> Self {
        TriggerCondition::Attacks {
            subject,
            per,
            attackers: AttackSize::Any,
            attacked: Actor::AnyPlayer,
            attacked_kind: AttackedKind::Any,
            nth: None,
        }
    }
}

/// The game's day/night designation (CR 732.1). A game starts as neither;
/// once it is day or night it stays one of the two for the rest of the game.
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    Hash,
    serde::Serialize,
    serde::Deserialize,
    crate::walk::Walk,
)]
pub enum DayNight {
    Day,
    Night,
}

impl DayNight {
    /// The wire name (`"day"`, `"night"`) of observations and Python views.
    pub fn name(self) -> &'static str {
        match self {
            DayNight::Day => "day",
            DayNight::Night => "night",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "day" => Some(DayNight::Day),
            "night" => Some(DayNight::Night),
            _ => None,
        }
    }
}

/// Which defenders count in addition to the seat restriction in `attacked`.
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    serde::Serialize,
    crate::walk::Walk,
)]
#[author(default)]
pub enum AttackedKind {
    Player,
    /// A player or a planeswalker (CR 506.3a), not a battle.
    PlayerOrPlaneswalker,
    #[default]
    Any,
    /// Only the player who is monarch at declaration (CR 508.3a, 726.1).
    Monarch,
    /// Only the player the source Aura enchants (CR 508.3a, 303.4).
    EnchantedPlayer,
}

impl AttackedKind {
    pub fn is_any(&self) -> bool {
        *self == Self::Any
    }
}

/// What a cast spell targets, for a cast trigger.
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    crate::walk::Walk,
)]
pub enum SpellTargetFilter {
    Any,
    /// Exactly one object, player or zone became a target, counting each
    /// time one did (CR 115.9a).
    Single,
    Matches {
        quantifier: SpellTargetQuantifier,
        #[serde(skip_serializing_if = "Option::is_none")]
        player: Option<Actor>,
        #[serde(skip_serializing_if = "Option::is_none")]
        permanent: Option<TriggerSubject>,
    },
}

#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    crate::walk::Walk,
)]
pub enum SpellTargetQuantifier {
    /// At least one target matches either subject.
    Any,
    /// The spell has exactly one distinct target, which matches.
    Only,
}

impl SpellTargetFilter {
    pub fn is_any(&self) -> bool {
        *self == Self::Any
    }
}

#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    crate::walk::Walk,
)]
pub enum CompareOp {
    Eq,
    Ge,
    Le,
    Lt,
    Gt,
}
impl CompareOp {
    pub fn test(self, left: i32, right: i32) -> bool {
        match self {
            Self::Eq => left == right,
            Self::Ge => left >= right,
            Self::Le => left <= right,
            Self::Lt => left < right,
            Self::Gt => left > right,
        }
    }
}

pub fn is_prime(n: i32) -> bool {
    n >= 2 && !(2..=n.isqrt()).any(|divisor| n % divisor == 0)
}

/// Facts retained from the enclosing resolution, after accounting for
/// bindings introduced by modes, reflexive abilities and delayed triggers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ContextMask(u16);

impl ContextMask {
    pub const NONE: Self = Self(0);
    pub const ALL: Self = Self(u16::MAX);
    pub const SOURCE_POWER: Self = Self(1 << 0);
    /// Exact objects chosen by the enclosing selection.
    pub const SELECTED: Self = Self(1 << 1);
    /// The permanent or spell whose event triggered the ability, which may
    /// have left its zone by the time the ability resolves.
    pub const TRIGGERING_OBJECT: Self = Self(1 << 2);
    /// The player or amount supplied by the triggering event.
    pub const TRIGGERING_EVENT_VALUE: Self = Self(1 << 3);
    /// The objects that produced mana spent to cast the triggering spell.
    pub const TRIGGERING_SPELL_MANA_SOURCES: Self = Self(1 << 4);
    /// The objects that produced mana spent to cast the resolving spell.
    pub const SPELL_MANA_SOURCES: Self = Self(1 << 5);
    pub const PAID_COST: Self = Self(1 << 6);
    /// What was paid to cast the trigger's source, including kicker.
    pub const SOURCE_CAST_PAYMENT: Self = Self(1 << 7);
    /// Zone the source spell was cast from (CR 400.7d).
    pub const SOURCE_CAST_ORIGIN: Self = Self(1 << 8);
    /// The value of X supplied when the ability was put on the stack.
    pub const ANNOUNCED_X: Self = Self(1 << 9);
    /// Object or player attached to the ability's source.
    pub const SOURCE_ATTACHMENT: Self = Self(1 << 10);
    /// State recorded for the source, such as linked exile, choices or combat damage.
    pub const SOURCE_RECORDED_STATE: Self = Self(1 << 11);
    /// The exact appearance that supplied the ability.
    pub const SOURCE_OBJECT: Self = Self(1 << 12);
    /// A characteristic of the source other than power, read as it last
    /// existed once it has left (CR 608.2h).
    pub const SOURCE_LKI: Self = Self(1 << 13);
    /// Batch objects bound onto the trigger's `remembered` set ("those creatures").
    pub const REMEMBERED: Self = Self(1 << 14);

    /// Whether any of the given facts is read.
    pub fn reads(self, facts: Self) -> bool {
        self.0 & facts.0 != 0
    }

    fn when(self, applies: bool) -> Self {
        if applies {
            self
        } else {
            Self::NONE
        }
    }

    /// Deferred instructions keep only reads of the ability's source.
    fn source_only(self) -> Self {
        let source = Self::SOURCE_OBJECT
            | Self::SOURCE_LKI
            | Self::SOURCE_POWER
            | Self::SOURCE_ATTACHMENT
            | Self::SOURCE_RECORDED_STATE;
        Self(self.0 & source.0)
    }

    pub fn effects<'a>(effects: impl IntoIterator<Item = &'a Effect>) -> Self {
        effects.into_iter().map(Effect::context_reads).collect()
    }
}

impl std::ops::BitOr for ContextMask {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

impl FromIterator<ContextMask> for ContextMask {
    fn from_iter<I: IntoIterator<Item = Self>>(iter: I) -> Self {
        iter.into_iter().fold(Self::NONE, std::ops::BitOr::bitor)
    }
}

impl Condition {
    /// The additional cost tested by this condition, including the two
    /// spellings retained in the 0.4.x catalog and token vocabulary.
    pub fn additional_cost_paid(&self) -> Option<AdditionalCostKind> {
        match self {
            Self::GiftPromised => Some(AdditionalCostKind::Gift),
            Self::OffspringPaid => Some(AdditionalCostKind::Offspring),
            Self::AdditionalCostPaid(kind) => Some(*kind),
            _ => None,
        }
    }

    pub fn not(condition: Condition) -> Self {
        Self::Not(Box::new(condition))
    }

    pub fn attached_matches(predicate: CardPredicate) -> Self {
        Self::AttachedTo {
            attachment: Box::new(ObjectSelector::This),
            host: Whose::ANY,
            predicate,
        }
    }

    pub fn attacked_this_turn() -> Self {
        Self::attacked_with_this_turn(CardPredicate::default())
    }

    pub fn attacked_with_this_turn(predicate: CardPredicate) -> Self {
        Self::at_least(EffectValue::AttackedThisTurn(Box::new(predicate)), 1)
    }

    pub fn permanent_entered_this_turn(predicate: CardPredicate) -> Self {
        Self::at_least(
            EffectValue::PermanentsEnteredThisTurn {
                predicate: Box::new(predicate),
                another: false,
                except_triggering: false,
            },
            1,
        )
    }

    pub fn at_least_one_value(&self) -> Option<&EffectValue> {
        match self {
            Self::Compare {
                left,
                op: CompareOp::Ge,
                right,
            } if matches!(**right, EffectValue::Fixed(1)) => Some(left),
            _ => None,
        }
    }

    pub fn is_default_attacked_this_turn(&self) -> bool {
        matches!(self.at_least_one_value(), Some(EffectValue::AttackedThisTurn(p)) if p.is_default())
    }

    pub fn is_land_entered_this_turn(&self) -> bool {
        matches!(self.at_least_one_value(), Some(EffectValue::PermanentsEnteredThisTurn { predicate, another: false, except_triggering: false }) if **predicate == CardPredicate::land())
    }

    pub fn target_matches(predicate: CardPredicate) -> Self {
        Self::TargetMatches {
            whose: Whose::ANY,
            another: false,
            predicate,
        }
    }

    pub fn target_controlled_by(who: Actor) -> Self {
        Self::TargetMatches {
            whose: Whose::controlled_by(who),
            another: false,
            predicate: CardPredicate::default(),
        }
    }

    pub fn at_least(value: impl Into<EffectValue>, minimum: impl Into<EffectValue>) -> Self {
        Self::compare(value, CompareOp::Ge, minimum)
    }

    pub fn compare(
        left: impl Into<EffectValue>,
        op: CompareOp,
        right: impl Into<EffectValue>,
    ) -> Self {
        Self::Compare {
            left: Box::new(left.into()),
            op,
            right: Box::new(right.into()),
        }
    }

    /// A threshold over an unrestricted count of matching permanents you control.
    pub fn control_count_threshold(&self) -> Option<(&CardPredicate, i32)> {
        let Self::Compare {
            left,
            op: CompareOp::Ge,
            right,
        } = self
        else {
            return None;
        };
        let (EffectValue::Objects { of, in_zone: None }, EffectValue::Fixed(count)) =
            (left.as_ref(), right.as_ref())
        else {
            return None;
        };
        Some((of.as_each_you_control()?, *count))
    }

    /// "if [who] [did `count`] `at_least` or more times this turn", summed
    /// over the selected players: "if a creature died this turn" is
    /// `(EachPlayer, CreaturesDied, 1)`. With two players, "an opponent lost
    /// N or more life" is the one opponent's `EachOpponent` sum.
    pub fn this_turn_at_least(who: PlayerSelector, count: TurnCount, at_least: i32) -> Self {
        Self::turn_history_at_least(who, count, HistoryTurn::ThisTurn, at_least)
    }

    pub fn turn_history_at_least(
        who: PlayerSelector,
        count: TurnCount,
        turn: HistoryTurn,
        at_least: i32,
    ) -> Self {
        Self::at_least(
            EffectValue::TurnHistory {
                who,
                count,
                turn,
                aggregate: Aggregate::Sum,
            },
            at_least,
        )
    }

    pub(crate) fn context_reads(&self) -> ContextMask {
        match self {
            Self::Compare { left, right, .. } => left.context_reads() | right.context_reads(),
            Self::IsPrime(value) => value.context_reads(),
            Self::ObjectsShareColor { of }
            | Self::ObjectsShareName { of }
            | Self::ObjectsShareCardType { of, .. } => of.context_reads(),
            Self::RememberedAttackersAtYou(_) => ContextMask::REMEMBERED,
            Self::AttachedTo { attachment, .. } => {
                ContextMask::SOURCE_ATTACHMENT.when(attachment.is_this())
                    | attachment.context_reads()
            }
            Self::AllOf(items) | Self::AnyOf(items) => items
                .iter()
                .map(|item| item.context_reads())
                .collect::<ContextMask>(),
            Self::TriggeringHadCounters
            | Self::TriggeringMatches(_)
            | Self::TriggeringSpellMatches(_) => ContextMask::TRIGGERING_OBJECT,
            Self::AsCast(_)
            | Self::Kicked
            | Self::OffspringPaid
            | Self::GiftPromised
            | Self::AdditionalCostPaid(_) => ContextMask::SOURCE_CAST_PAYMENT,
            Self::SpellManaFrom(_) => {
                ContextMask::SOURCE_CAST_PAYMENT | ContextMask::SPELL_MANA_SOURCES
            }
            Self::TriggeringSpellManaFrom(_) => {
                ContextMask::TRIGGERING_OBJECT | ContextMask::TRIGGERING_SPELL_MANA_SOURCES
            }
            Self::Not(inner) => inner.context_reads(),
            Self::CastFrom { .. } => {
                ContextMask::SOURCE_CAST_ORIGIN | ContextMask::SOURCE_CAST_PAYMENT
            }
            Self::PaidToward(_) | Self::CastWithKeyword(_) => ContextMask::SOURCE_CAST_PAYMENT,
            Self::Monarch { who } => who.context_reads(),
            Self::SourceMatches(predicate) => {
                ContextMask::SOURCE_LKI
                    | ContextMask::SOURCE_RECORDED_STATE.when(predicate.requires_designation())
            }
            Self::SourceTapped | Self::SourceOnBattlefield => ContextMask::SOURCE_LKI,
            Self::SourceSuspended
            | Self::OwnsMeldPair { .. }
            | Self::SourceDealtCombatDamage
            | Self::SourceDealtDamage
            | Self::SourceDamagedCreatureThisTurn
            | Self::SourceAttackingAlone
            | Self::SourceAttackedThisCombat
            | Self::SourceAttacking => ContextMask::SOURCE_OBJECT,
            Self::SourceUnprepared
            | Self::SourceHarnessed
            | Self::SourceSaddled
            | Self::SourceClassLevel(_)
            | Self::SourceClassLevelAtLeast(_)
            | Self::SourceChosenAnchorWord(_)
            | Self::PutCounterOnSourceThisTurn { .. } => ContextMask::SOURCE_RECORDED_STATE,
            Self::TargetMatches { another, .. } => ContextMask::SOURCE_OBJECT.when(*another),
            Self::DayNight(_)
            | Self::YourTurn
            | Self::DuringCombat
            | Self::BeforeCombatDamage
            | Self::DuringMainPhase
            | Self::DuringEndStep
            | Self::DuringUntapStep
            | Self::FirstOfTurn(_)
            | Self::Always
            | Self::AnyGraveyardAtLeast { .. }
            | Self::ControlsDistinctNamesAtLeast { .. }
            | Self::UnspentManaAtLeast { .. }
            | Self::HasEnduringStory
            | Self::CompletedDungeon
            | Self::HasCitysBlessing
            | Self::HasMaxSpeed
            | Self::AttackedThisCombat { .. }
            | Self::AttackingYou(_)
            | Self::PermanentLeftThisTurn { .. }
            | Self::WarpedThisTurn { .. }
            | Self::CastThisTurn { .. }
            | Self::CastAnotherThisTurn(_)
            | Self::CastAnotherNamedThisGame { .. }
            | Self::FirstSpellOfGame
            | Self::BentAllFourThisTurn
            | Self::PerformedThisTurn { .. }
            | Self::DealtCombatDamageBy { .. }
            | Self::AllTargetsLegal
            | Self::MovedMatching { .. }
            | Self::CardsThisWayMatch(_)
            | Self::TargetCardExiled(_)
            | Self::Moved
            | Self::WonFlip
            | Self::Suspected
            | Self::CountersPut => ContextMask::NONE,
        }
    }
    pub fn needs(&self) -> ValueNeeds {
        use ValueNeeds as Needs;
        match self {
            Self::Compare { left, right, .. } => left.needs().union(right.needs()),
            Self::IsPrime(value) => value.needs(),
            Self::AllOf(conditions) | Self::AnyOf(conditions) => conditions
                .iter()
                .map(Self::needs)
                .fold(Needs::default(), Needs::union),
            Self::Not(condition) => condition.needs(),
            Self::ObjectsShareColor { of }
            | Self::ObjectsShareName { of }
            | Self::ObjectsShareCardType { of, .. } => Needs::FRAME.union(of.needs()),
            Self::AttachedTo {
                attachment,
                predicate,
                ..
            } => attachment.needs().union(Needs::predicate(predicate)),
            // The batch rides the trigger itself; declaration judged it first.
            Self::RememberedAttackersAtYou(_) => Needs::TRIGGERING,
            Self::AsCast(_)
            | Self::Kicked
            | Self::OffspringPaid
            | Self::GiftPromised
            | Self::AdditionalCostPaid(_)
            | Self::PaidToward(_)
            | Self::CastWithKeyword(_)
            | Self::OwnsMeldPair { .. }
            | Self::SourceUnprepared
            | Self::SourceHarnessed
            | Self::SourceTapped
            | Self::SourceOnBattlefield
            | Self::SourceSuspended
            | Self::SourceAttackingAlone
            | Self::SourceAttacking
            | Self::SourceAttackedThisCombat
            | Self::SourceSaddled
            | Self::SourceClassLevel(_)
            | Self::SourceClassLevelAtLeast(_)
            | Self::SourceChosenAnchorWord(_)
            | Self::SourceDealtCombatDamage
            | Self::SourceDealtDamage
            | Self::SourceDamagedCreatureThisTurn
            | Self::PutCounterOnSourceThisTurn { .. }
            | Self::CastAnotherNamedThisGame { .. } => Needs::SOURCE,
            // Static monarch checks read the attachment directly from the source.
            Self::Monarch {
                who: PlayerSelector::AttachedController,
            } => Needs::SOURCE,
            Self::Monarch { who } => who.needs(),
            Self::SourceMatches(predicate) | Self::CastAnotherThisTurn(predicate) => {
                Needs::SOURCE.union(Needs::predicate(predicate))
            }
            Self::CastFrom { .. } => Needs::SOURCE,
            Self::TriggeringHadCounters => Needs::TRIGGERING,
            Self::TriggeringMatches(predicate) => {
                Needs::TRIGGERING.union(Needs::predicate(predicate))
            }
            Self::SpellManaFrom(predicate) => Needs::FRAME.union(Needs::predicate(predicate)),
            Self::TriggeringSpellManaFrom(predicate) => {
                Needs::TRIGGERING.union(Needs::predicate(predicate))
            }
            Self::TriggeringSpellMatches(predicate) => Needs::FRAME
                .union(Needs::TRIGGERING)
                .union(Needs::predicate(predicate)),
            Self::TargetMatches {
                another, predicate, ..
            } => {
                let needs = Needs::FRAME.union(Needs::predicate(predicate));
                if *another {
                    needs.union(Needs::SOURCE)
                } else {
                    needs
                }
            }
            Self::MovedMatching {
                another, predicate, ..
            } => {
                let needs = Needs::FRAME.union(Needs::predicate(predicate));
                if *another {
                    needs.union(Needs::SOURCE)
                } else {
                    needs
                }
            }
            Self::TargetCardExiled(predicate) | Self::CardsThisWayMatch(predicate) => {
                Needs::FRAME.union(Needs::predicate(predicate))
            }
            Self::AllTargetsLegal
            | Self::Moved
            | Self::WonFlip
            | Self::CountersPut
            | Self::Suspected => Needs::FRAME,
            Self::ControlsDistinctNamesAtLeast { predicate, .. }
            | Self::CastThisTurn {
                spell: predicate, ..
            }
            | Self::AttackedThisCombat { predicate, .. }
            | Self::AttackingYou(predicate)
            | Self::DealtCombatDamageBy {
                source: predicate, ..
            } => Needs::predicate(predicate),
            Self::YourTurn
            | Self::HasEnduringStory
            | Self::CompletedDungeon
            | Self::HasCitysBlessing
            | Self::HasMaxSpeed
            | Self::Always
            | Self::DayNight(_)
            | Self::DuringCombat
            | Self::BeforeCombatDamage
            | Self::DuringMainPhase
            | Self::DuringEndStep
            | Self::DuringUntapStep
            | Self::FirstOfTurn(_)
            | Self::AnyGraveyardAtLeast { .. }
            | Self::UnspentManaAtLeast { .. }
            | Self::PerformedThisTurn { .. }
            | Self::PermanentLeftThisTurn { .. }
            | Self::WarpedThisTurn { .. }
            | Self::FirstSpellOfGame
            | Self::BentAllFourThisTurn => Needs::default(),
        }
    }
}

/// A player relative to the ability's controller ("you").
/// Resolution-time player references use `PlayerSelector`.
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    crate::walk::Walk,
)]
#[author(default)]
pub enum Actor {
    You,
    Opponent,
    #[default]
    AnyPlayer,
}

impl Actor {
    pub fn is_you(&self) -> bool {
        *self == Self::You
    }

    pub fn is_any(&self) -> bool {
        *self == Self::AnyPlayer
    }

    pub fn is_opponent(&self) -> bool {
        *self == Self::Opponent
    }

    /// Whether `player` is this actor for an ability controlled by `you`.
    pub fn includes(self, you: PlayerId, player: PlayerId) -> bool {
        match self {
            Actor::You => player == you,
            Actor::Opponent => player != you,
            Actor::AnyPlayer => true,
        }
    }
}

/// Who may look at a face-down exiled card.
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    serde::Serialize,
    crate::walk::Walk,
)]
#[author(default)]
pub enum ExileViewer {
    #[default]
    You,
    /// Each player who controls the exiling appearance while the card is in exile (CR 702.75a, 406.3).
    SourceController,
}

impl ExileViewer {
    fn is_you(&self) -> bool {
        *self == Self::You
    }
}

/// How long a player may look at a face-down exiled card.
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    serde::Serialize,
    crate::walk::Walk,
)]
#[author(default)]
pub enum LookDuration {
    #[default]
    WhileExiled,
    ThisTurn,
}

impl LookDuration {
    fn while_exiled(&self) -> bool {
        *self == Self::WhileExiled
    }
}

/// Ownership and control restrictions relative to the ability's controller.
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    crate::walk::Walk,
)]
#[serde(default)]
#[author(default)]
pub struct Whose {
    #[serde(skip_serializing_if = "Actor::is_any")]
    pub controlled_by: Actor,
    #[serde(skip_serializing_if = "Actor::is_any")]
    pub owned_by: Actor,
}

impl Whose {
    pub const ANY: Self = Self {
        controlled_by: Actor::AnyPlayer,
        owned_by: Actor::AnyPlayer,
    };

    pub const fn controlled_by(actor: Actor) -> Self {
        Self {
            controlled_by: actor,
            ..Self::ANY
        }
    }

    pub const fn owned_by(actor: Actor) -> Self {
        Self {
            owned_by: actor,
            ..Self::ANY
        }
    }

    pub fn is_any(&self) -> bool {
        self.controlled_by.is_any() && self.owned_by.is_any()
    }

    pub fn matches(
        self,
        you: PlayerId,
        controller: PlayerId,
        owner: impl FnOnce() -> Option<PlayerId>,
    ) -> bool {
        self.controlled_by.includes(you, controller) && self.matches_owner(you, owner)
    }

    /// Read the owner only when the restriction names one.
    pub fn matches_owner(self, you: PlayerId, owner: impl FnOnce() -> Option<PlayerId>) -> bool {
        self.owned_by.is_any() || owner().is_some_and(|owner| self.owned_by.includes(you, owner))
    }
}

/// The characteristic whose greatest value narrows each chooser's pool to its
/// ties in `Effect::EachPlayerChooses` (CR 101.4, 608.2d).
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    crate::walk::Walk,
)]
pub enum GreatestProperty {
    /// CR 208.1.
    Power,
    /// CR 202.3.
    ManaValue,
}

/// Which damage a `TriggerCondition::DealsDamage` watches (CR 120.2a, b).
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    crate::walk::Walk,
    Default,
)]
#[author(default)]
pub enum DamageKind {
    #[default]
    Any,
    Combat,
    Noncombat,
}

impl DamageKind {
    pub fn is_any(&self) -> bool {
        *self == Self::Any
    }

    pub fn includes(self, combat: bool) -> bool {
        match self {
            Self::Any => true,
            Self::Combat => combat,
            Self::Noncombat => !combat,
        }
    }
}

/// What a `TriggerCondition::DealsDamage` event must damage: a player the
/// actor names, a permanent the subject names (CR 120.2; "deals damage to a
/// Vampire"), or anything (a player, creature, planeswalker or battle).
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    crate::walk::Walk,
)]
pub enum DamageRecipientFilter {
    Player(Actor),
    This,
    Any,
    Permanent(Box<TriggerSubject>),
    /// The player the source Aura enchants (CR 303.4, 702.5d).
    EnchantedPlayer,
    /// "a player or planeswalker" (CR 120.2): a player `Actor` names, or a
    /// planeswalker that player controls.
    PlayerOrPlaneswalker(Actor),
    /// A permanent the subject names that was the damaging spell's only
    /// target (CR 115.1, 115.9c, 120.2): "that targets only a single creature deals
    /// damage to that creature".
    OnlyTargetPermanent(Box<TriggerSubject>),
}

/// A step whose beginning triggers abilities (CR 503.1a, 504.2, 505.4,
/// 507.1, 513.1). `FirstMain` is the precombat main phase and `Combat` is the
/// beginning of combat step.
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    crate::walk::Walk,
)]
pub enum TurnStep {
    Upkeep,
    Draw,
    FirstMain,
    Combat,
    End,
    EndOfCombat,
    /// The first postcombat main phase to begin this turn (CR 505.1a).
    SecondMain,
    /// CR 514.3a: a cleanup trigger gives players priority.
    Cleanup,
    /// Any postcombat main phase, including additional main phases (CR 505.1a).
    PostcombatMain,
}

/// A per-player count of this turn's committed events, as
/// `PlayerTurnHistory` records it.
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    crate::walk::Walk,
)]
pub enum TurnCount {
    /// Total life gained (CR 119.3).
    LifeGained,
    /// Total life lost (CR 119.3), from damage, payment or a lower set total.
    LifeLost,
    /// Loyalty abilities activated (CR 606), wherever their sources are now.
    LoyaltyActivations,
    /// Equip abilities whose activation costs were paid (CR 702.6).
    EquipActivations,
    CardsDiscarded,
    /// Actual moves from the player's library to their graveyard.
    CardsFromLibraryToGraveyard,
    /// Creatures that died under the player's control (CR 700.4).
    CreaturesDied,
    /// Nontoken creatures that died under the player's control (CR 700.4,
    /// 111.1): a token that dies is a creature that died but not a card.
    NontokenCreaturesDied,
    /// Cards drawn (CR 121.1).
    CardsDrawn,
    /// Permanents sacrificed (CR 701.21).
    PermanentsSacrificed,
    /// Spells cast (CR 601), excluding copies put directly on the stack.
    SpellsCast,
    /// Spells cast from the player's hand (CR 601.2a), excluding copies put
    /// directly on the stack and spells cast from any other zone.
    SpellsCastFromHand,
    /// +1/+1 counters the player put on creatures (CR 122.6), including
    /// counters a creature entered with.
    PlusOneCountersPutOnCreatures,
    /// Counters of any kind the player put on creatures (CR 122.6),
    /// including counters a creature entered with.
    CountersPutOnCreatures,
    /// Damage dealt to the player, combat and noncombat (CR 120.3). Damage
    /// dealt while their life total can't change counts (CR 119.7);
    /// prevented damage and life loss without damage do not.
    DamageTaken,
    /// The combat part of `DamageTaken` ("was dealt combat damage").
    CombatDamageTaken,
    /// The noncombat part of `DamageTaken` ("was dealt noncombat damage").
    NoncombatDamageTaken,
    /// Lands played and spells cast from anywhere other than the player's
    /// hand (CR 305.1, 601.2a).
    PlaysOutsideHand,
    /// Lands played and spells cast from exile (CR 305.1, 601.2a, 406.1).
    PlaysFromExile,
    /// Cards that left the player's graveyard. Tokens and copies are not cards
    /// (CR 108.2b).
    CardsLeftGraveyard,
    /// Cards the player owns that were put into exile, from any zone
    /// (CR 406.1).
    CardsPutIntoExile,
    /// Tokens created under the player's control (CR 111.2).
    TokensCreated,
    /// Dilemmas the player faced: choices of one or more modes for a spell
    /// or ability (CR 700.17).
    DilemmasFaced,
    /// Permanents put into their owner's hand from the battlefield, tokens
    /// included (CR 400.3, 111.7), whoever returned them.
    PermanentsReturnedToHand,
    /// Creatures that left the battlefield under the player's control to any
    /// zone, tokens included (CR 400.7, 603.10a).
    CreaturesLeft,
    /// Creatures put into exile from the battlefield while under the
    /// player's control, tokens included (CR 406.1, 111.7, 603.10a).
    CreaturesExiled,
    /// Food permanents sacrificed under the player's control (CR 701.21a,
    /// 111.10b), judged by last known information (CR 608.2h).
    FoodsSacrificed,
    /// Artifact permanents sacrificed under the player's control (CR 701.21a),
    /// judged by last known information (CR 608.2h).
    ArtifactsSacrificed,
    /// Times the player descended: permanent cards they own put into their
    /// graveyard from anywhere, tokens excluded (CR 700.11).
    Descended,
    /// Permanents that entered the battlefield face down under the player's
    /// control (CR 708.2), even if later turned face up or gone.
    FaceDownPermanentsEntered,
    /// Permanents the player turned face up (CR 708.8). An instant or sorcery
    /// revealed instead of turned up does not count (CR 701.40g).
    PermanentsTurnedFaceUp,
    /// Artifacts put into a graveyard from the battlefield under the player's
    /// control, tokens included (CR 700.4, 400.7), judged by last known
    /// information (CR 608.2h).
    ArtifactsDied,
    /// Creature cards put into the player's graveyard from anywhere, tokens
    /// excluded (CR 111.7, 400.7), judged by the face the graveyard shows
    /// (CR 712.8a), whoever put them there.
    CreatureCardsPutIntoGraveyard,
    /// Crimes the player committed (CR 700.13): spells cast and abilities
    /// activated or put on the stack that target an opponent, something an
    /// opponent controls, or a card in an opponent's graveyard.
    CrimesCommitted,
    /// 1 if the player declared an attacker at a player or a planeswalker
    /// this turn, else 0 (CR 508.1a); a battle or a creature put onto the
    /// battlefield attacking (CR 508.4) does not count.
    AttackedPlayerOrPlaneswalker,
}

/// A phase or step that can occur more than once in a turn (CR 500.8).
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    crate::walk::Walk,
)]
pub enum TurnOccurrence {
    CombatPhase,
    EndStep,
    /// An upkeep step; every one after the turn's first is an additional step
    /// (CR 500.9).
    Upkeep,
}

/// Repeat a step in this phase (CR 500.9) or after it (CR 500.10).
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    crate::walk::Walk,
)]
pub enum AdditionalStep {
    Upkeep,
    End,
    UpkeepAfterPhase,
}

/// The turn whose completed events a condition reads.
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    crate::walk::Walk,
)]
#[author(default)]
pub enum HistoryTurn {
    #[default]
    ThisTurn,
    LastTurn,
}

/// What a `TriggerCondition::Performs` event watches: mostly keyword actions
/// (CR 701), plus events a keyword ability names, such as firebending
/// (CR 702.189a-b).
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    crate::walk::Walk,
)]
pub enum KeywordAction {
    /// Searching one's library (CR 701.23).
    Search,
    Scry,
    Surveil,
    /// A permanent connived (CR 701.50), even when no card was drawn or discarded.
    Connive,
    Waterbend,
    Earthbend,
    Firebend,
    Airbend,
    /// Manifesting dread (CR 701.62): once per instruction, even when fewer
    /// than two cards were looked at (CR 701.62b).
    ManifestDread,
    /// Discarding a card (CR 701.9): once for each card put into its
    /// owner's graveyard from their hand.
    Discard,
    Proliferate,
    /// "Whenever you face a dilemma" (CR 700.17).
    FaceDilemma,
    /// Once per completed discover, even if parts were impossible (CR 701.57b).
    Discover,
    /// Once per investigation, regardless of the tokens created (CR 701.16a).
    Investigate,
    /// A completed forage: a Food sacrificed or three graveyard cards exiled (CR 701.61a).
    Forage,
    /// Once per completed collect evidence cost, including X = 0 (CR 701.59a, 107.3d).
    CollectEvidence,
    /// "Whenever you give a gift" (CR 702.174d): once the promised opponent
    /// receives the gift as the spell or its enters trigger resolves.
    GiveGift,
    /// A Case became solved (CR 720.3b); "whenever you solve a Case".
    SolveCase,
}

impl KeywordAction {
    /// "waterbend, earthbend, firebend, or airbend".
    pub const BENDING: [KeywordAction; 4] = [
        KeywordAction::Waterbend,
        KeywordAction::Earthbend,
        KeywordAction::Firebend,
        KeywordAction::Airbend,
    ];
}

/// How often an event over several objects at once triggers: once for each
/// matching object, or once for the batch ("one or more").
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    crate::walk::Walk,
)]
pub enum Per {
    Object,
    Batch,
}

impl Per {
    pub fn is_object(&self) -> bool {
        *self == Self::Object
    }
}

/// How many creatures in all an `Attacks` trigger requires to have been
/// declared as attackers.
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    crate::walk::Walk,
)]
pub enum AttackSize {
    Any,
    /// Exactly one (CR 506.5).
    Alone,
    /// Exactly one attacker is declared against this defender.
    AloneAtDefender,
    /// At least this many declared creatures attack the same defender as the
    /// matching attacker ("attacks you with two or more creatures").
    AtLeastAtDefender(u8),
    /// At least this many declared creatures attack the trigger controller and/or
    /// planeswalkers they control (CR 508.1b; "attacks you and/or planeswalkers you control").
    AtLeastAtPlayerAndPlaneswalkers(u8),
    /// At least this many declared creatures, including the matching attacker.
    AtLeast(u8),
    /// At least this many declared attackers match the trigger's subject
    /// ("whenever you attack with two or more Spiders").
    MatchingAtLeast(u8),
    /// Another declared attacker has greater power than the matching one
    /// as attackers are declared (training, CR 702.149a).
    WithGreaterPower,
    /// Exactly this many declared creatures ("when you attack with exactly
    /// two creatures").
    Exact(u8),
    /// The declared creatures' total power is at least this much as they
    /// are declared ("attack with creatures with total power 12 or
    /// greater"). With `nth: Some(1)`, only the player's first such
    /// declaration this turn matches, whatever the source saw of earlier
    /// combats.
    TotalPowerAtLeast(u32),
}

/// Which game objects an event-based trigger condition watches.
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    crate::walk::Walk,
)]
pub enum TriggerSubject {
    /// The source itself (even a token copy), or another matching subject.
    ThisOr(Box<TriggerSubject>),
    /// The permanent this ability is on.
    This,
    /// "enchanted creature" or "equipped creature": the object the source
    /// Aura or Equipment is attached to.
    Attached,
    /// A creature dealt damage by this exact source this turn.
    CreatureDamagedByThis,
    /// "a [predicate] crewed by this this turn": a permanent this exact
    /// source tapped to pay a crew cost this turn (CR 702.122a, d). A new
    /// appearance of either has no crew history (CR 400.7).
    CrewedByThis { predicate: Box<CardPredicate> },
    /// Matches an exact appearance captured by the delayed trigger (CR 603.7c).
    /// A printed trigger has no captures and never matches.
    Remembered,
    /// "the chosen creature": a permanent this source's linked choosing
    /// ability recorded on it (CR 607.2).
    ChosenBySource,
    /// "[subject] with the greatest power among creatures its controller
    /// controls": the dying creature's power, as it last existed, is at least
    /// every other creature that player controlled immediately before the
    /// simultaneous deaths (CR 603.10a). Only a `Dies` trigger reads it; the
    /// batch of deaths supplies the pre-departure board.
    GreatestPower(Box<TriggerSubject>),
    /// "a/another [predicate]" with the specified owner and controller.
    /// `another` excludes the source itself (CR 109.4).
    Matching {
        #[serde(skip_serializing_if = "Whose::is_any")]
        whose: Whose,
        predicate: Box<CardPredicate>,
        another: bool,
    },
}

impl TriggerSubject {
    /// "a/another [predicate] [controlled_by controls]".
    pub fn matching(controlled_by: Actor, predicate: CardPredicate, another: bool) -> Self {
        Self::Matching {
            whose: Whose::controlled_by(controlled_by),
            predicate: Box::new(predicate),
            another,
        }
    }

    /// "a [predicate] you control", this included.
    pub fn you_control(predicate: CardPredicate) -> Self {
        Self::matching(Actor::You, predicate, false)
    }

    /// "another [predicate] you control".
    pub fn another_you_control(predicate: CardPredicate) -> Self {
        Self::matching(Actor::You, predicate, true)
    }

    /// "a [predicate]", whoever controls it, this included.
    pub fn any(predicate: CardPredicate) -> Self {
        Self::matching(Actor::AnyPlayer, predicate, false)
    }

    /// "another [predicate]", whoever controls it.
    pub fn another(predicate: CardPredicate) -> Self {
        Self::matching(Actor::AnyPlayer, predicate, true)
    }
}

/// The players an effect affects, relative to its controller.
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    crate::walk::Walk,
)]
pub enum PlayerSelector {
    /// The effect's controller ("you").
    You,
    /// Each opponent of the controller.
    EachOpponent,
    /// Each player, in APNAP order (CR 101.4).
    EachPlayer,
    /// The trigger's player ("they": the caster of the triggering spell).
    TriggeringPlayer,
    /// "each of that player's opponents" (Standstill): the opponents of the
    /// trigger's player, whoever controls the effect.
    TriggeringPlayersOpponents,
    /// The controller of the trigger's object ("that creature's
    /// controller"), as it is or last existed; `Effect::ForPlayer` reads it.
    TriggeringController,
    /// A chosen target player. `Some` declares the implicit targeting clause;
    /// `None` refers back to the clause already declared (boxed: a spec is
    /// far larger than the rest).
    Target(Option<Box<TargetSpec>>),
    /// Every still-legal player target of a separately declared (zero-based)
    /// clause, in APNAP order ("two target players each draw a card").
    TargetClause(usize),
    /// The controller of the frame's primary target permanent or spell, as
    /// it is or last existed ("its controller").
    TargetController,
    /// "That player or that permanent's controller" (Chain Lightning): the
    /// frame's primary target when it is a player, else its controller as
    /// it is or last existed (CR 608.2h).
    TargetOrController,
    /// The owner of the frame's primary target.
    TargetOwner,
    /// The owners of the objects `what` names ("the exiled card's owner",
    /// CR 108.3), in APNAP order; nobody when it names nothing.
    OwnerOf(Box<ObjectSelector>),
    /// The controllers of the objects `what` names ("that land's
    /// controller", CR 108.4), as they are or last existed (CR 608.2h), in
    /// APNAP order; nobody when it names nothing.
    ControllerOf(Box<ObjectSelector>),
    /// Players who accepted the enclosing each-player choice.
    Accepting,
    /// Players who declined the enclosing each-player choice.
    Declining,
    /// The player the source Aura enchants, as it is or last existed
    /// ("enchanted player", CR 303.4, 702.5d).
    EnchantedPlayer,
    /// The controller of the permanent the source is attached to ("that
    /// player", CR 303.4, 301.5), readable by conditions without a frame.
    AttachedController,
    /// The owner of the resolving ability's source, as it is or last existed
    /// ("Gandalf's owner", CR 108.3).
    SourceOwner,
    /// The enclosing ChooseValue's player, otherwise the source's
    /// as-enters choice (CR 607.2d).
    ChosenPlayer,
    /// Each player the preceding damage instruction dealt damage to ("a
    /// player is dealt damage this way", CR 120.3), after prevention and
    /// redirection.
    DamagedThisWay,
    /// The player controlling the resolving ability or spell, named from
    /// inside a `ForPlayer` that has switched `You` to another player ("that
    /// player may have you draw a card", CR 113.8).
    ResolvingController,
    /// Each player who controls the most permanents matching the predicate,
    /// ties included ("each player who controls the most creatures", CR 608.2c).
    /// The maximum is fixed once before any player is acted on, so what the
    /// instruction does for the first player cannot change who else counts.
    ControlsMost(Box<CardPredicate>),
}

/// Which mana types [`Effect::AddManaOfType`] offers.
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    crate::walk::Walk,
)]
pub enum ManaTypeSource {
    /// A color of a matching permanent its controller controls (CR 105.2).
    ColorsAmong(Box<CardPredicate>),
    /// A type a matching permanent its controller controls could produce
    /// (CR 106.7).
    CouldProduce(Box<CardPredicate>),
    /// A color of a card exiled with this permanent's linked ability
    /// (CR 607.2a, 106.1a): colorless cards add no type, and the colors are
    /// read from the cards as they are in exile now.
    ColorsOfExiledWithSource,
    /// The types this permanent last noted when mana was spent on its linked
    /// ability (CR 607.2a, 106.1b); none until it notes one.
    LastNoted,
    /// Types the permanent sacrificed to pay this ability could produce
    /// immediately before it left the battlefield (CR 106.7, 608.2h).
    PaidCouldProduce,
}

/// Whose control a moved card enters under, when not the resolving player's.
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    crate::walk::Walk,
)]
pub enum EntersUnder {
    /// "under its owner's control" (CR 108.3): each moved card's own owner.
    Owner,
    Player(PlayerSelector),
}

impl PlayerSelector {
    fn needs(&self) -> ValueNeeds {
        use ValueNeeds as Needs;
        match self {
            Self::You | Self::EachOpponent | Self::EachPlayer => Needs::default(),
            Self::TriggeringPlayer
            | Self::TriggeringPlayersOpponents
            | Self::TriggeringController => Needs::FRAME.union(Needs::TRIGGERING),
            Self::Target(_)
            | Self::TargetClause(_)
            | Self::TargetController
            | Self::TargetOrController
            | Self::TargetOwner
            | Self::Accepting
            | Self::Declining
            | Self::EnchantedPlayer
            | Self::AttachedController
            | Self::SourceOwner
            | Self::ChosenPlayer
            | Self::ResolvingController
            | Self::DamagedThisWay => Needs::FRAME,
            Self::OwnerOf(what) | Self::ControllerOf(what) => Needs::FRAME.union(what.needs()),
            Self::ControlsMost(predicate) => Needs::FRAME.union(Needs::predicate(predicate)),
        }
    }

    fn context_reads(&self) -> ContextMask {
        match self {
            Self::OwnerOf(what) | Self::ControllerOf(what) => what.context_reads(),
            Self::ControlsMost(_) => ContextMask::SOURCE_OBJECT,
            Self::TriggeringController => ContextMask::TRIGGERING_OBJECT,
            Self::TriggeringPlayer | Self::TriggeringPlayersOpponents => {
                ContextMask::TRIGGERING_EVENT_VALUE
            }
            Self::EnchantedPlayer | Self::AttachedController => ContextMask::SOURCE_ATTACHMENT,
            Self::SourceOwner | Self::ChosenPlayer => ContextMask::SOURCE_OBJECT,
            Self::You
            | Self::EachOpponent
            | Self::EachPlayer
            | Self::Target(_)
            | Self::TargetClause(_)
            | Self::TargetController
            | Self::TargetOrController
            | Self::TargetOwner
            | Self::Accepting
            | Self::Declining
            | Self::ResolvingController
            | Self::DamagedThisWay => ContextMask::NONE,
        }
    }

    pub fn is_you(&self) -> bool {
        *self == Self::You
    }

    pub fn is_each_player(&self) -> bool {
        *self == Self::EachPlayer
    }

    /// A declaration of the implicit targeting clause on the chosen player.
    pub fn target(spec: TargetSpec) -> Self {
        Self::Target(Some(Box::new(spec)))
    }

    /// The spec this selector declares; a back-reference declares none.
    pub fn declared_target(&self) -> Option<&TargetSpec> {
        match self {
            Self::Target(spec) => spec.as_deref(),
            Self::You
            | Self::EachOpponent
            | Self::EachPlayer
            | Self::TriggeringPlayer
            | Self::TriggeringPlayersOpponents
            | Self::TriggeringController
            | Self::TargetClause(_)
            | Self::TargetController
            | Self::TargetOrController
            | Self::TargetOwner
            | Self::Accepting
            | Self::Declining
            | Self::EnchantedPlayer
            | Self::AttachedController
            | Self::SourceOwner
            | Self::ChosenPlayer
            | Self::OwnerOf(_)
            | Self::ControllerOf(_)
            | Self::ControlsMost(_)
            | Self::ResolvingController
            | Self::DamagedThisWay => None,
        }
    }

    /// Whether this names a chosen target, declared here or elsewhere.
    pub fn reads_target(&self) -> bool {
        matches!(self, Self::Target(_) | Self::TargetClause(_))
    }
}

/// A permanent characteristic, read live or at its last battlefield appearance.
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    crate::walk::Walk,
)]
pub enum ObjectProperty {
    Power,
    Toughness,
    ManaValue,
    /// How many of the five colors it is (CR 105.2), `0..=5`.
    Colors,
    BasicLandTypes,
    Subtypes(crate::subtype::SubtypeCategory),
    /// How many counters of this kind are on it ("the number of soul
    /// counters on this artifact").
    Counters(CounterKind),
    /// How many counters of every kind are on it ("the number of counters
    /// on it", CR 122.1).
    TotalCounters,
    /// The kinds of counters on it, as a set: `Distinct` counts the
    /// "different kinds of counters among" several objects (CR 122.1).
    CounterKinds,
    ManaSpent,
    CardTypes,
    /// Effective keyword abilities, restricted to the listed set when supplied.
    Keywords(Option<Keywords>),
    /// How many distinct colors of mana were spent to cast this spell (`0..=5`, CR 601.2h).
    ColorsSpent,
    /// How many mana symbols of this color its mana cost has, a hybrid symbol
    /// counted once (CR 107.4e, 700.5). A permanent reads its copiable cost.
    ManaSymbols(Color),
    /// The spell’s current chosen X, or its last value on the stack (CR 608.2h).
    AnnouncedX,
    /// How many of a Room's doors are unlocked, `0..=2` (CR 709.5); any
    /// other object has none.
    UnlockedDoors,
    /// Total damage dealt to it this turn, however it was dealt: marked,
    /// as -1/-1 counters, or to a noncreature permanent. Regeneration does
    /// not erase it (CR 120.3, 701.19a).
    DamageDealtThisTurn,
    /// Its exact set of colors as one value (CR 105.2): `Distinct` counts
    /// the different color combinations among several objects.
    ColorCombination,
    /// How many creatures were tapped to crew this Vehicle this turn, each
    /// counted once even if it has since left (CR 702.122d, 608.2h).
    CrewersThisTurn,
    /// Its card types that are permanent types (CR 205.2a), as one set:
    /// instant, sorcery and kindred never count.
    PermanentTypes,
    /// Its power before layer 7c modifiers and counters: the result of
    /// characteristic-defining abilities and base-setting effects (CR 613.4a,
    /// 613.4b). A card or object off the battlefield reads its printed power.
    BasePower,
}

#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    crate::walk::Walk,
)]
#[author(default)]
pub enum Aggregate {
    #[default]
    Sum,
    Max,
    Distinct,
    Min,
    MostCommon,
}

/// Use the evaluated maximum as the required count, even when it exceeds 99.
pub const SELECT_EXACTLY_MAX: usize = 99;

// Colors and basic land types fit in one word. Subtype sets use the
// subtype table's index space, including categories with more than 32 names.
const fn property_set_words() -> usize {
    let count = crate::subtype::SUBTYPES.len();
    let count = if Keyword::ALL.len() > count {
        Keyword::ALL.len()
    } else {
        count
    };
    let count = if CounterKind::ALL.len() > count {
        CounterKind::ALL.len()
    } else {
        count
    };
    count.div_ceil(u32::BITS as usize)
}

const PROPERTY_SET_WORDS: usize = property_set_words();

/// The characteristic of one object, before counting across objects.
pub enum PropertyValue {
    Number(i32),
    Set([u32; PROPERTY_SET_WORDS]),
}

impl PropertyValue {
    pub fn colors(colors: &crate::mana::Colors) -> Self {
        Self::from_bits(u32::from(crate::mana::Color::bits(colors)))
    }

    /// The exact color set as one number, so `Distinct` counts combinations.
    pub fn color_combination(colors: &crate::mana::Colors) -> Self {
        Self::Number(i32::from(crate::mana::Color::bits(colors)))
    }

    pub fn card_types(types: &crate::card::CardTypes) -> Self {
        Self::from_bits(
            types
                .types
                .iter()
                .fold(0u32, |bits, card_type| bits | 1 << *card_type as u32),
        )
    }

    pub fn permanent_types(types: &crate::card::CardTypes) -> Self {
        Self::from_bits(
            crate::card::CardType::PERMANENT_TYPES
                .iter()
                .filter(|card_type| types.types.contains(card_type))
                .fold(0u32, |bits, card_type| bits | 1 << *card_type as u32),
        )
    }

    pub fn basic_land_types(subtypes: &[SubtypeId]) -> Self {
        let bits = crate::subtype::BASIC_LAND_TYPES
            .iter()
            .enumerate()
            .filter(|(_, name)| {
                subtypes
                    .iter()
                    .any(|subtype| subtype.eq_ignore_ascii_case(name))
            })
            .fold(0u32, |bits, (index, _)| bits | (1 << index));
        Self::from_bits(bits)
    }

    pub fn keywords(keywords: Keywords, listed: Option<Keywords>) -> Self {
        let mut words = [0; PROPERTY_SET_WORDS];
        let width = u32::BITS as usize;
        for keyword in listed
            .unwrap_or(keywords)
            .iter()
            .filter(|&k| keywords.has(k))
        {
            let index = keyword as usize;
            words[index / width] |= 1 << (index % width);
        }
        Self::Set(words)
    }

    pub fn counter_kinds(counters: &crate::permanent::Counters) -> Self {
        let mut words = [0; PROPERTY_SET_WORDS];
        let width = u32::BITS as usize;
        for (kind, _) in counters.iter() {
            let index = kind as usize;
            words[index / width] |= 1 << (index % width);
        }
        Self::Set(words)
    }

    pub fn subtypes(
        category: crate::subtype::SubtypeCategory,
        subtypes: &[SubtypeId],
        all_creature_types: bool,
    ) -> Self {
        use crate::subtype::{SubtypeCategory, SUBTYPES};

        let mut words = [0; PROPERTY_SET_WORDS];
        let include = |index: usize| {
            if SUBTYPES[index].1 == category {
                let width = u32::BITS as usize;
                words[index / width] |= 1 << (index % width);
            }
        };
        if category == SubtypeCategory::Creature && all_creature_types {
            (0..SUBTYPES.len()).for_each(include);
        } else {
            subtypes
                .iter()
                .filter_map(SubtypeId::index)
                .for_each(include);
        }
        Self::Set(words)
    }

    fn from_bits(bits: u32) -> Self {
        let mut words = [0; PROPERTY_SET_WORDS];
        words[0] = bits;
        Self::Set(words)
    }

    pub fn count(self) -> i32 {
        match self {
            Self::Number(number) => number,
            Self::Set(words) => words.iter().map(|word| word.count_ones() as i32).sum(),
        }
    }
}

impl Aggregate {
    fn is_sum(&self) -> bool {
        *self == Self::Sum
    }

    pub fn evaluate(self, values: impl Iterator<Item = i32>) -> i32 {
        self.properties(values.map(PropertyValue::Number))
    }

    pub fn properties(self, values: impl Iterator<Item = PropertyValue>) -> i32 {
        self.read(|add| {
            values.for_each(add);
            Some(())
        })
        .expect("iterator always supplies its properties")
    }

    /// Collect properties from a selector that may be unavailable in this context.
    pub fn read(
        self,
        visit: impl FnOnce(&mut dyn FnMut(PropertyValue)) -> Option<()>,
    ) -> Option<i32> {
        match self {
            Self::Sum => {
                let mut sum = 0;
                visit(&mut |value| sum += value.count())?;
                Some(sum)
            }
            Self::Max | Self::Min => {
                let mut result: Option<i32> = None;
                visit(&mut |value| {
                    let count = value.count();
                    result = Some(match (self, result) {
                        (Self::Max, Some(old)) => old.max(count),
                        (Self::Min, Some(old)) => old.min(count),
                        _ => count,
                    });
                })?;
                Some(result.unwrap_or(0))
            }
            Self::MostCommon => {
                let mut counts = [[0; u32::BITS as usize]; PROPERTY_SET_WORDS];
                let mut numbers = std::collections::BTreeMap::<i32, i32>::new();
                let mut most = 0;
                visit(&mut |value| match value {
                    PropertyValue::Number(number) => {
                        let count = numbers.entry(number).or_default();
                        *count += 1;
                        most = most.max(*count);
                    }
                    PropertyValue::Set(words) => {
                        for (mut bits, counts) in words.into_iter().zip(&mut counts) {
                            while bits != 0 {
                                let count = &mut counts[bits.trailing_zeros() as usize];
                                *count += 1;
                                most = most.max(*count);
                                bits &= bits - 1;
                            }
                        }
                    }
                })?;
                Some(most)
            }
            Self::Distinct => {
                let mut numbers = std::collections::BTreeSet::new();
                let mut union = [0; PROPERTY_SET_WORDS];
                visit(&mut |value| match value {
                    PropertyValue::Number(number) => {
                        numbers.insert(number);
                    }
                    PropertyValue::Set(words) => union
                        .iter_mut()
                        .zip(words)
                        .for_each(|(result, word)| *result |= word),
                })?;
                Some(numbers.len() as i32 + PropertyValue::Set(union).count())
            }
        }
    }
}

#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    crate::walk::Walk,
)]
pub enum ArithmeticOp {
    Add,
    Sub,
    Mul,
    DivDown,
    DivUp,
    Min,
    Max,
    Pow,
    /// Remainder after division ("an even number of counters").
    Rem,
}

#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    crate::walk::Walk,
)]
pub enum PlayerQuantity {
    LifeTotal,
    StartingLife,
    CardsInHand,
    CardsInLibrary,
    CardsInGraveyard,
    /// Turns this player has begun, including the current one ("your first,
    /// second, or third turn of the game").
    TurnsTaken,
    /// The player's speed (CR 702.179f): `0` when they have none.
    Speed,
    /// Extra turns this player has begun this game (CR 500.7): "haven't begun
    /// an extra turn this game". A queued turn that never begins doesn't count.
    ExtraTurnsBegun,
    /// The number of counters on this player (CR 122.1).
    TotalCounters,
    /// The number of counters of one kind on this player (CR 122.1): "three
    /// or more poison counters" (corrupted).
    Counters(crate::permanent::CounterKind),
    /// The creatures in this player's party (CR 700.8): at most one Cleric,
    /// Rogue, Warrior and Wizard each, every creature filling one role, as
    /// many roles as it can (CR 700.8b). "Full party" is a count of four
    /// (CR 700.8c).
    PartySize,
    RingTemptations,
    /// The player themself: `1` per selected player, so a sum counts the
    /// players chosen ("any number of target opponents", CR 115.1).
    Count,
}

/// Bindings an expression can ask for. A bound role can have no subject,
/// as when the source has no attachment or the triggering event names no object.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ValueNeeds(u8);

impl ValueNeeds {
    pub const SOURCE: Self = Self(1);
    pub const ANNOUNCED_COSTS: Self = Self(1 << 1);
    pub const CAST_SPELL: Self = Self(1 << 2);
    pub const TRIGGERING: Self = Self(1 << 3);
    pub const AFFECTED: Self = Self(1 << 4);
    pub const FRAME: Self = Self(1 << 5);
    /// Batch members remembered by a trigger (CR 603.4).
    pub const REMEMBERED: Self = Self(1 << 6);
    pub const ANNOUNCED_X: Self = Self(1 << 7);
    pub const SPELL_PRICING: Self = Self::SOURCE
        .union(Self::CAST_SPELL)
        .union(Self::ANNOUNCED_COSTS);
    pub const RESOLUTION: Self = Self::SOURCE
        .union(Self::ANNOUNCED_COSTS)
        .union(Self::TRIGGERING)
        .union(Self::FRAME)
        .union(Self::REMEMBERED)
        .union(Self::ANNOUNCED_X);

    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub const fn fits(self, bindings: Self) -> bool {
        self.0 & !bindings.0 == 0
    }

    pub fn when(self, bound: bool) -> Self {
        if bound {
            self
        } else {
            Self::default()
        }
    }

    fn predicate(predicate: &CardPredicate) -> Self {
        Self::SOURCE.when(predicate.reads(crate::predicate::PredicateDomain::SOURCE))
    }
}

impl HistoryTurn {
    fn is_this_turn(&self) -> bool {
        *self == Self::ThisTurn
    }
}

/// A number read from the game in whichever context evaluates it.
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    crate::walk::Walk,
)]
#[author(tag = "value")]
pub enum EffectValue {
    /// A count over the selected players in the current or preceding turn.
    /// Omitting defaults preserves the two-field program's token sequence.
    TurnHistory {
        who: PlayerSelector,
        count: TurnCount,
        #[serde(default, skip_serializing_if = "HistoryTurn::is_this_turn")]
        turn: HistoryTurn,
        #[serde(default, skip_serializing_if = "Aggregate::is_sum")]
        aggregate: Aggregate,
    },
    Property {
        of: Box<ObjectSelector>,
        property: ObjectProperty,
        aggregate: Aggregate,
    },
    /// Damage dealt this turn by sources of `color` that `who` controlled
    /// when they dealt it (CR 120.2, 608.2h).
    DamageDealtThisTurn {
        who: PlayerSelector,
        kind: DamageKind,
        color: Color,
    },
    #[author(integer)]
    Fixed(i32),
    /// The resolving spell's announced X (CR 107.3).
    X,
    /// The number selected by the enclosing choice.
    ChosenNumber,
    /// The number of card types the spell being cast shares with cards
    /// exiled with the cost reduction's source (CR 607.2a, 205.2a).
    SharedCardTypesWithExiledWithSource,
    /// Excess damage (CR 120.4a) the resolution's latest damage instruction
    /// dealt to its permanent; 0 outside a resolution.
    ExcessDamage,
    /// Damage the resolution's latest damage instruction actually dealt,
    /// after prevention (CR 120.3), read by "equal to the damage dealt this
    /// way"; 0 outside a resolution.
    DamageDealtThisWay,
    /// Amount from the event that triggered this ability (damage dealt or life lost).
    TriggeringAmount,
    /// Modes chosen for the modal spell that fired this cast trigger (CR 700.2d);
    /// 0 for any other trigger.
    TriggeringSpellModes,
    /// Total life actually lost to this scope's latest LoseLife instruction.
    LifeLostThisWay,
    /// Cards actually drawn by the latest draw instruction in this scope.
    CardsDrawnThisWay,
    /// Cards the scope's latest reveal instruction revealed (CR 701.20a),
    /// still counted after they move (Madcap Experiment).
    CardsRevealedThisWay,
    /// Counters actually removed by this scope's `RemoveCounters`
    /// instructions (Garnet: "for each lore counter removed this way").
    CountersRemovedThisWay,
    /// Counters actually moved by this scope's latest `MoveCounters` (CR 122.5).
    CountersMovedThisWay,
    /// Kept cards the scope's latest surveil put back on top of the library
    /// (CR 701.25a): those not put into the graveyard.
    SurveilledOnTop,
    /// Coins that came up heads in the scope's latest flip (CR 705.1).
    CoinsHeads,
    /// The result of the scope's latest die roll (CR 706.2).
    DieResult,
    /// Spells and abilities actually countered by this scope's latest
    /// `Counter` instruction (CR 701.6a, b).
    CounteredThisWay,
    /// Matching casts by the controller strictly before the triggering spell.
    SpellsCastBeforeTriggering {
        who: Actor,
        spells: Box<CardPredicate>,
    },
    /// The amount the tapped creature contributes to station, with applicable statics.
    StationAmount,
    /// Number of objects named by a resolution result or selector.
    Objects {
        of: Box<ObjectSelector>,
        /// Count only objects now in this zone: "put into a graveyard this
        /// way" excludes a milled card a replacement exiled instead (CR
        /// 614.6), "return it to your hand" one that went elsewhere.
        #[serde(skip_serializing_if = "Option::is_none")]
        in_zone: Option<ZoneType>,
    },
    /// "The amount of mana spent to cast" the resolving spell, or the
    /// permanent whose entering triggered the resolving ability (CR 601.2h):
    /// mana actually paid, additional costs included; 0 for anything else.
    ManaSpentToCast {
        #[serde(skip_serializing_if = "Option::is_none")]
        color: Option<Color>,
        /// "mana from a Cave spent to cast it": only mana whose producer, as
        /// it was or last existed, matches (CR 601.2h, 106.3).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<Box<CardPredicate>>,
    },
    /// Converge: the number of colors of that mana.
    ColorsSpentToCast,
    /// Each active target's announced divided share (CR 601.2d, 602.2b),
    /// paired with `TargetRequirement.division` in the enclosing `TargetClause`.
    TargetDivision,
    Arithmetic {
        op: ArithmeticOp,
        left: Box<EffectValue>,
        right: Box<EffectValue>,
    },
    /// Sum the quantity over the selected players.
    Player {
        who: PlayerSelector,
        quantity: PlayerQuantity,
        /// How the per-player quantities combine; `Max` reads "the most life".
        #[serde(default, skip_serializing_if = "Aggregate::is_sum")]
        aggregate: Aggregate,
    },
    /// "Each graveyard with `cards` or more cards in it": the number of
    /// players whose graveyard holds at least that many cards.
    GraveyardsAtLeast { cards: u8 },
    /// Devotion to `colors` (CR 700.5): the mana symbols of any of those
    /// colors among the mana costs of permanents the selected players
    /// control, each symbol counted once.
    Devotion { who: PlayerSelector, colors: Colors },
    /// Number of nonempty English names among matching permanents you control.
    DistinctPermanentNames(Box<CardPredicate>),
    /// The most matching permanents you control that share one name
    /// (CR 201.2: "eight or more artifacts with the same name").
    MostPermanentsSharingName(Box<CardPredicate>),
    /// Matching permanents that entered the battlefield under your control
    /// this turn, counting each object once and including ones that left.
    PermanentsEnteredThisTurn {
        predicate: Box<CardPredicate>,
        /// "another": the ability's source appearance is not counted
        /// (CR 109.1, 400.7).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        another: bool,
        /// "for each other ... that entered": the triggering permanent is
        /// not counted (CR 603.2), whichever ability it triggered.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        except_triggering: bool,
    },
    /// Matching creatures you declared as attackers this turn (CR 508.1a),
    /// counting each object once and reading ones that left as they last
    /// existed. A creature put onto the battlefield attacking never attacked
    /// (CR 508.4).
    AttackedThisTurn(Box<CardPredicate>),
    /// Number of kicker costs paid for the spell (CR 702.33d, 702.33e).
    TimesKicked,
    /// How many times the resolving `OptionalPayment { repeat }` was paid
    /// (CR 118.12).
    TimesPaid,
    /// The announced count of the specified printed additional cost (CR 601.2b).
    TimesAdditionalCostPaid(AdditionalCostKind),
    /// Matching creatures declared as attackers this turn by the specified actor.
    AttackedThisTurnBy {
        #[author(default = Box::<CardPredicate>::default())]
        predicate: Box<CardPredicate>,
        who: Actor,
    },
    /// Matching creatures controlled by `who` that died this turn (CR 700.4),
    /// each read as it last existed on the battlefield (CR 603.10a, 608.2h).
    CreaturesDiedThisTurn {
        #[author(default = Box::<CardPredicate>::default())]
        predicate: Box<CardPredicate>,
        who: Actor,
    },
    /// Distinct sources `who` controlled when they dealt damage this turn
    /// (CR 120.2, 608.2h). A source that leaves and returns is a new object
    /// (CR 400.7) and counts again.
    DamageSourcesThisTurn { who: PlayerSelector },
    /// Matching spells `who` cast this turn, read as cast (CR 601.2i); copies
    /// are never cast (CR 707.10).
    SpellsCastThisTurn {
        who: PlayerSelector,
        #[author(default = Box::<CardPredicate>::default())]
        predicate: Box<CardPredicate>,
        /// "other spells": the ability's source spell is not counted
        /// (CR 109.1). A recast after leaving the stack is a new object
        /// (CR 400.7), so its earlier cast still counts.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        another: bool,
    },
}

/// One cost element (CR 118.1), wherever it is paid: an activation's cost,
/// a spell's alternative or additional cost (CR 118.8–118.9), or a cost paid
/// as something resolves (ward, "unless pays").
/// Waterbend pays only generic mana; taps never count as mana production.
/// Life is paid in one action by a player whose life total is at least the
/// amount (CR 119.4); no mana is owed for it.
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    crate::walk::Walk,
)]
#[author(tag = "cost")]
pub enum PaymentCost {
    Mana(ManaCost),
    /// "Waterbend {N}", or {X} for each of `x`: generic mana that taps of
    /// untapped artifacts and creatures may pay, {1} each. A spell's {X}
    /// is announced with its own (CR 107.3a).
    Waterbend {
        generic: u8,
        #[serde(skip_serializing_if = "crate::is_zero")]
        x: u8,
    },
    Life(u32),
    /// "Get N [kind] counters" (CR 122.1): the paying player gets the
    /// counters, through counter replacements. Only a resolving payment
    /// (ward's "Ward—Get five poison counters") owes it.
    GetCounters {
        kind: CounterKind,
        count: u16,
    },
    /// "Pay life equal to [value]", read when the ability resolves (ward's
    /// "Pay life equal to this creature's power"); a negative value owes
    /// nothing (CR 107.1b). Spell additional costs may read the announced X.
    LifeValue(Box<EffectValue>),
    Discard,
    /// Discard a card from hand matching the predicate.
    DiscardMatching(Box<CardPredicate>),
    /// Reveal a card from your hand matching the predicate (CR 701.20).
    Reveal(CardPredicate),
    /// "Exile a [predicate] card from your hand": another matching card in
    /// hand, chosen as the cost is paid (Force of Negation). The spell being
    /// cast never pays for itself.
    ExileFromHand(Box<CardPredicate>),
    /// "Exile a [predicate] card with mana value X from your hand" (CR 107.3c,
    /// 118.9): the announced X is that card's mana value, so the cost is a
    /// fixed `ExileFromHand` once X is announced. The payable values of X
    /// have gaps (Disrupting Shoal).
    ExileFromHandManaValueX(Box<CardPredicate>),
    /// "Unattach an [predicate] from this permanent" (CR 701.3d): an
    /// object attached to the source, chosen as the cost is announced.
    Unattach(Box<CardPredicate>),
    /// Forage (CR 701.61a): exile three cards from your graveyard or
    /// sacrifice a Food, chosen as the cost is paid.
    Forage,
    /// Multiple costs that must all be paid (e.g. "Ward—{3}, Pay 3 life").
    All(Vec<PaymentCost>),
    /// Choose one complete way to pay the stated cost.
    AnyOf(Vec<PaymentCost>),
    Sacrifice(crate::card::SacrificeCost),
    /// "Return [predicate] you control to its owner's hand" (CR 118.3):
    /// chosen like a sacrifice, moved to hand instead.
    ReturnToHand(crate::card::SacrificeCost),
    /// With Players(You) and a named kind, pay counters from yourself (CR 107.14).
    RemoveCounters {
        from: ObjectSelector,
        #[serde(skip_serializing_if = "Option::is_none")]
        kind: Option<CounterKind>,
        count: u16,
    },
    Exile {
        what: ObjectSelector,
        /// CR 607.2a: the exiled card is linked to the permanent this spell
        /// becomes ("each card exiled with it").
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        linked: bool,
    },
    /// "Remove any number of [kind] counters from this" (CR 107.1c, 602.2b):
    /// the number is the announced X, which may be zero.
    ///
    /// With Players(You) the counters are the player's own (CR 107.14), as
    /// for `RemoveCounters`.
    RemoveCountersX {
        #[author(default = ObjectSelector::This)]
        #[serde(
            default = "ObjectSelector::this",
            skip_serializing_if = "ObjectSelector::is_this"
        )]
        from: ObjectSelector,
        kind: CounterKind,
    },
    /// "Sacrifice X [predicate]" (CR 107.1c, 602.2b): the announced X is the
    /// number of permanents chosen, so the cost is a fixed sacrifice once
    /// X is announced (`ActivatedAbilityDefinition::with_announced_x`).
    SacrificeX(crate::card::SacrificeCost),
    /// "Sacrifice a [predicate] with mana value X" (CR 107.1c, 602.2b): the
    /// announced X is that permanent's mana value, so the cost is a fixed
    /// `Sacrifice` once X is announced. Unlike a count, the payable values of
    /// X can have gaps.
    SacrificeManaValueX(crate::card::SacrificeCost),
    /// "Sacrifice a creature with power X or greater" (CR 702.153a casualty,
    /// 107.3): the announced X is the least power the sacrificed creature
    /// may have, so the cost is a `Sacrifice` with that `min_power` once X
    /// is announced.
    SacrificePowerX(crate::card::SacrificeCost),
    /// "Tap X untapped [predicate] you control" (CR 107.1c, 602.2b): the
    /// announced X is the number tapped, so the cost is a fixed `Tap` once X
    /// is announced. X may be zero.
    TapX(crate::card::TapCost),
    /// "Exile X [predicate] cards from your graveyard" (CR 107.1c, 602.2b),
    /// fixed to `ExileFromGraveyard { count: X }` once X is announced; X may
    /// be zero.
    ExileFromGraveyardX {
        predicate: CardPredicate,
    },
    /// "Discard X cards" (CR 107.1c, 602.2b, 701.9a): the announced X is the
    /// number discarded, so the cost is X `Discard`s once X is announced. X
    /// may be zero.
    DiscardX,
    /// Behold `count` distinct matching cards: choose permanents you control
    /// or reveal cards from your hand (CR 701.4a). With `exile`, each is
    /// exiled as the cost is paid and stays linked to the permanent the spell
    /// becomes (CR 607.2a).
    Behold {
        predicate: CardPredicate,
        count: u8,
        exile: bool,
    },
    /// Blight N (CR 701.68a): put N -1/-1 counters on a creature you control.
    Blight(u16),
    /// "Blight X. X can't be greater than `max`" (CR 107.3a, 701.68a): the
    /// announced X is the number of counters.
    BlightX {
        max: Box<EffectValue>,
    },
    /// "Choose a creature type and behold `count` [predicate]s of that type"
    /// (CR 701.4a, 205.3m). The chosen type stays on the payment receipt.
    /// Spell costs only: the cast offers one payment per payable type.
    BeholdChosenType {
        predicate: CardPredicate,
        count: u8,
    },
    /// "Choose [object]" as a cost (CR 601.2b, h): nothing happens to it.
    /// The resolving effect reads it as `Paid(How::Chosen)`, from last known
    /// information if it has left (CR 608.2h).
    Choose(Box<ObjectClause>),
    /// "Discard a card at random" (CR 701.9b): the payer only decides
    /// whether to pay. Only a resolving payment (ward) owes it.
    DiscardAtRandom,
    /// "Discard your hand" (CR 118.3): every card in the payer's hand at
    /// once, with no choice; an empty hand pays it.
    DiscardHand,
    /// Reveal the secret choice the payer made for this permanent.
    RevealChosen,
    /// Pay with one named object rather than a choice (CR 602.2b, 118.3):
    /// tap ({T}, CR 107.5), sacrifice, exile, return to hand or discard the
    /// source (`This`), or exile or tap the permanent that granted the
    /// ability (`Grantor`). Tapping the grantor is not a {T} cost, so its
    /// summoning sickness doesn't matter (CR 302.6). `how` is the receipt's
    /// word for the act.
    Object {
        what: ObjectSelector,
        how: How,
    },
    /// "Tap N untapped [predicate] you control" (`Toward::Printed`; the
    /// source itself qualifies unless the cost is `another`), or station's "tap another untapped creature
    /// you control" (`Toward::Station`, CR 702.184a). Not a {T} cost, so
    /// summoning sickness doesn't matter (CR 302.6).
    Tap(crate::card::TapCost, Toward),
    /// Tap other untapped creatures with total power `power` or greater:
    /// crew (`Toward::Crew`, CR 702.122a) or saddle (`Toward::Saddle`,
    /// CR 702.171a).
    TapPower {
        power: i32,
        toward: Toward,
    },
    /// "Sacrifice any number of creatures you control with total power N or
    /// greater" (CR 118.3, 701.21a), paid while resolving. The chosen
    /// creatures are sacrificed together.
    SacrificePower {
        power: i32,
    },
    /// "Put N [kind] counters on this" (CR 118.3, 602.2b): paid with the
    /// other costs, before the ability is on the stack.
    AddCounters {
        kind: CounterKind,
        count: u16,
    },
    /// A loyalty symbol: add or remove loyalty counters from this
    /// planeswalker (CR 606.4). Only a planeswalker's activation pays it.
    Loyalty(crate::card::LoyaltyCost),
    /// Exile matching cards from your graveyard as an announced cost.
    /// Choices are reserved and exiled together when the cost is paid.
    ExileFromGraveyard {
        predicate: CardPredicate,
        count: u8,
    },
    /// "Exile any number of [predicate] cards from your graveyard with
    /// [N] or more [color] mana symbols among their mana costs" (CR 107.4e):
    /// cards are chosen one at a time and the payer may stop once the chosen
    /// cards hold `min_symbols`; all are exiled together.
    ExileFromGraveyardSymbols {
        predicate: CardPredicate,
        color: Color,
        min_symbols: u16,
    },
    /// "Exile any number of [predicate] cards from your graveyard with
    /// [N] or more card types among them" (CR 205.2a, 702.138a): cards are
    /// chosen one at a time and the payer may stop once the chosen cards
    /// hold `min_types` distinct card types; all are exiled together.
    ExileFromGraveyardCardTypes {
        predicate: CardPredicate,
        min_types: u8,
    },
    /// Craft (CR 702.167a): exile this permanent and `min` or more other
    /// permanents you control or cards in your graveyard matching
    /// `predicate`, chosen one at a time as the cost is paid; all are exiled
    /// together. When `slots` is nonempty each material fills a distinct slot
    /// ("Craft with a Dinosaur, a Merfolk, a Pirate, and a Vampire"); `min`
    /// is then the slot count and exactly that many are chosen.
    Craft {
        predicate: CardPredicate,
        min: u8,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        slots: Vec<CardPredicate>,
    },
    /// CR 608.2g, 202.1: pay the named object’s mana cost, reduced by
    /// up to this much generic mana. Read the cost during resolution.
    ObjectManaCost {
        of: ObjectSelector,
        reduce_generic: u8,
    },
    /// Opponent gains life as a cost (CR 119.7).
    OpponentGainsLife(u32),
    /// "Collect evidence N" (CR 701.59a): exile cards from your graveyard
    /// with total mana value N or greater, chosen one at a time; the payer
    /// may add more once N is reached. All are exiled together.
    CollectEvidence(u16),
    /// "Collect evidence X, where X is [value]" (CR 701.59a): the value is
    /// read from the chosen targets and fixed with them (CR 601.2c, f).
    CollectEvidenceValue(Box<EffectValue>),
    /// "Collect evidence X" (CR 701.59a, 107.3d): the resolving effect's
    /// controller announces X, then exiles cards with total mana value X or
    /// greater; X is 0 or more and is read by the effects that follow.
    CollectEvidenceX,
    /// "Exile one or more [predicate] you control with total mana value X"
    /// (CR 107.1c, 602.2b): the announced X is the sum of the chosen
    /// permanents' mana values, so only sums some subset can make are
    /// announceable. Fixed to `ExileTotalManaValue` once X is announced.
    ExileTotalManaValueX {
        predicate: CardPredicate,
        another: bool,
    },
    /// The announced form of `ExileTotalManaValueX`: one or more permanents
    /// chosen with total mana value `total` (CR 107.1c).
    ExileTotalManaValue {
        predicate: CardPredicate,
        another: bool,
        total: u8,
    },
    /// Generic mana evaluated when a resolution payment is offered (CR 608.2h).
    GenericMana(Box<EffectValue>),
    /// "Remove [value] [kind] counters from [from]", read when the resolving
    /// effect starts paying (CR 608.2h): Satya's "pay {E} equal to that
    /// token's mana value". A value of 0 is always payable (CR 118.5).
    RemoveCountersValue {
        from: ObjectSelector,
        kind: CounterKind,
        count: Box<EffectValue>,
    },
    /// "Collect evidence N. Cards exiled this way are linked to the source"
    /// (CR 701.59a, 607.2a): [`Self::CollectEvidence`] whose exiled cards are
    /// linked to the ability's source permanent.
    CollectEvidenceLinked(u16),
}

impl PaymentCost {
    /// This cost once X is announced: "exile a card with mana value X from
    /// your hand" is a fixed hand exile of a card with that mana value
    /// (CR 107.3c).
    pub fn with_announced_hand_exile(self, x: u8) -> Self {
        match self {
            Self::ExileFromHandManaValueX(predicate) => {
                Self::ExileFromHand(Box::new(predicate.with(|fields| {
                    fields.min_mana_value = Some(x);
                    fields.max_mana_value = Some(x);
                })))
            }
            Self::All(parts) => Self::All(
                parts
                    .into_iter()
                    .map(|part| part.with_announced_hand_exile(x))
                    .collect(),
            ),
            cost => cost,
        }
    }

    pub fn announces_x(&self) -> bool {
        match self {
            Self::Mana(cost) => cost.x > 0,
            Self::Waterbend { x, .. } => *x > 0,
            Self::LifeValue(value) => matches!(**value, EffectValue::X),
            Self::BlightX { .. }
            | Self::SacrificeX(_)
            | Self::SacrificePowerX(_)
            | Self::ExileFromHandManaValueX(_)
            | Self::ExileTotalManaValueX { .. } => true,
            Self::AnyOf(parts) | Self::All(parts) => parts.iter().any(Self::announces_x),
            _ => false,
        }
    }

    /// Whether paying this could move a card to or from a library (CR 605.1a).
    /// Exhaustive so a new cost must be classified.
    pub(crate) fn moves_library_card(&self) -> bool {
        match self {
            Self::All(parts) | Self::AnyOf(parts) => parts.iter().any(Self::moves_library_card),
            Self::Exile { what, .. } | Self::Object { what, .. } => what.names_library(false),
            Self::Mana(_)
            | Self::Waterbend { .. }
            | Self::Life(_)
            | Self::OpponentGainsLife(_)
            | Self::GetCounters { .. }
            | Self::ObjectManaCost { .. }
            | Self::LifeValue(_)
            | Self::GenericMana(_)
            | Self::RemoveCountersValue { .. }
            | Self::Discard
            | Self::DiscardMatching(_)
            | Self::Reveal(_)
            | Self::ExileFromHand(_)
            | Self::ExileFromHandManaValueX(_)
            | Self::Unattach(_)
            | Self::Forage
            | Self::Sacrifice(_)
            | Self::ReturnToHand(_)
            | Self::RemoveCounters { .. }
            | Self::RemoveCountersX { .. }
            | Self::SacrificeX(_)
            | Self::SacrificeManaValueX(_)
            | Self::SacrificePowerX(_)
            | Self::TapX(_)
            | Self::ExileFromGraveyardX { .. }
            | Self::DiscardX
            | Self::Behold { .. }
            | Self::Blight(_)
            | Self::BlightX { .. }
            | Self::BeholdChosenType { .. }
            | Self::Choose(_)
            | Self::DiscardAtRandom
            | Self::DiscardHand
            | Self::RevealChosen
            | Self::Tap(..)
            | Self::TapPower { .. }
            | Self::SacrificePower { .. }
            | Self::AddCounters { .. }
            | Self::Loyalty(_)
            | Self::ExileFromGraveyard { .. }
            | Self::ExileFromGraveyardSymbols { .. }
            | Self::ExileFromGraveyardCardTypes { .. }
            | Self::Craft { .. }
            | Self::CollectEvidence(_)
            | Self::CollectEvidenceValue(_)
            | Self::CollectEvidenceX
            | Self::ExileTotalManaValueX { .. }
            | Self::ExileTotalManaValue { .. }
            | Self::CollectEvidenceLinked(_) => false,
        }
    }

    /// What bargain sacrifices: an artifact, enchantment or token (CR 702.166a).
    pub fn bargain() -> Self {
        Self::Sacrifice(crate::card::SacrificeCost {
            count: 1,
            predicate: CardPredicate::default().with(|fields| {
                fields.any_of = vec![
                    CardPredicate::default().with(|fields| {
                        fields.card_types_any = vec![CardType::Artifact, CardType::Enchantment]
                    }),
                    CardPredicate::token(),
                ]
            }),
            another: false,
            attached_to_source: false,
            distinct_names: false,
        })
    }

    /// "Behold a [predicate]".
    pub fn behold(predicate: CardPredicate) -> Self {
        Self::Behold {
            predicate,
            count: 1,
            exile: false,
        }
    }

    /// "Behold `count` [predicate]s", each a different object.
    pub fn behold_n(predicate: CardPredicate, count: u8) -> Self {
        Self::Behold {
            predicate,
            count,
            exile: false,
        }
    }

    /// "Behold a [predicate] and exile it".
    pub fn behold_and_exile(predicate: CardPredicate) -> Self {
        Self::Behold {
            predicate,
            count: 1,
            exile: true,
        }
    }

    /// This cost with each mana {X} at `x`, the value announced for X
    /// (CR 107.3a): "unless its controller pays {X}" owes that much generic.
    pub fn with_x(&self, x: u8) -> Self {
        match self {
            Self::Mana(cost) if cost.x > 0 => Self::Mana(cost.with_x(x)),
            Self::All(parts) => Self::All(parts.iter().map(|part| part.with_x(x)).collect()),
            Self::AnyOf(parts) => Self::AnyOf(parts.iter().map(|part| part.with_x(x)).collect()),
            other => other.clone(),
        }
    }

    /// Pay by doing `how` to the ability's own source.
    pub const fn source(how: How) -> Self {
        Self::Object {
            what: ObjectSelector::This,
            how,
        }
    }

    /// Pay by doing `how` to the permanent that granted the ability.
    pub const fn grantor(how: How) -> Self {
        Self::Object {
            what: ObjectSelector::Grantor,
            how,
        }
    }

    /// "Waterbend {N}".
    pub const fn waterbend(generic: u8) -> Self {
        Self::Waterbend { generic, x: 0 }
    }

    /// "Crew N" (CR 702.122a).
    pub const fn crew(power: i32) -> Self {
        Self::TapPower {
            power,
            toward: Toward::Crew,
        }
    }

    /// "Teamwork N" (CR 702.194a): tap creatures with total power N or more.
    pub const fn teamwork(power: i32) -> Self {
        Self::TapPower {
            power,
            toward: Toward::Teamwork,
        }
    }

    /// "Saddle N" (CR 702.171a).
    pub const fn saddle(power: i32) -> Self {
        Self::TapPower {
            power,
            toward: Toward::Saddle,
        }
    }

    /// Station's "tap another untapped creature you control" (CR 702.184a).
    /// "Another" is the payment's: its candidates exclude the source.
    pub fn station() -> Self {
        Self::Tap(
            crate::card::TapCost {
                predicate: CardPredicate::creature(),
                count: 1,
                another: false,
            },
            Toward::Station,
        )
    }

    /// "Tap N untapped [predicate] you control".
    pub fn tap(predicate: CardPredicate, count: usize) -> Self {
        Self::Tap(
            crate::card::TapCost {
                predicate,
                count,
                another: false,
            },
            Toward::Printed,
        )
    }

    /// "Tap N other untapped [predicate] you control": the source can't pay.
    pub fn tap_other(predicate: CardPredicate, count: usize) -> Self {
        Self::Tap(
            crate::card::TapCost {
                predicate,
                count,
                another: true,
            },
            Toward::Printed,
        )
    }

    /// "Remove N [kind] counters from this".
    pub const fn remove_counters(kind: CounterKind, count: u16) -> Self {
        Self::RemoveCounters {
            from: ObjectSelector::This,
            kind: Some(kind),
            count,
        }
    }

    /// The mana this cost states, or `None` for a nonmana payment. For readers of a definition (a ward's price); a
    /// payment being made owes `CostComponent`s.
    pub fn mana(&self) -> Option<ManaCost> {
        match self {
            Self::Mana(cost) => Some(cost.clone()),
            Self::Waterbend { generic, x } => Some(ManaCost {
                x: *x,
                ..ManaCost::default().with_generic(*generic)
            }),
            Self::Life(_)
            | Self::OpponentGainsLife(_)
            | Self::GetCounters { .. }
            | Self::ObjectManaCost { .. }
            | Self::LifeValue(_)
            | Self::GenericMana(_)
            | Self::RemoveCountersValue { .. }
            | Self::Discard
            | Self::DiscardMatching(_)
            | Self::Reveal(_)
            | Self::ExileFromHand(_)
            | Self::ExileFromHandManaValueX(_)
            | Self::Unattach(_)
            | Self::Forage
            | Self::ExileFromGraveyard { .. }
            | Self::ExileFromGraveyardSymbols { .. }
            | Self::ExileFromGraveyardCardTypes { .. }
            | Self::Craft { .. }
            | Self::CollectEvidence(_)
            | Self::CollectEvidenceValue(_)
            | Self::CollectEvidenceX
            | Self::ExileTotalManaValueX { .. }
            | Self::ExileTotalManaValue { .. }
            | Self::CollectEvidenceLinked(_)
            | Self::ExileFromGraveyardX { .. }
            | Self::DiscardX
            | Self::AnyOf(_)
            | Self::Sacrifice(_)
            | Self::SacrificeX(_)
            | Self::SacrificeManaValueX(_)
            | Self::SacrificePowerX(_)
            | Self::TapX(_)
            | Self::ReturnToHand(_)
            | Self::RemoveCounters { .. }
            | Self::RemoveCountersX { .. }
            | Self::Exile { .. }
            | Self::Behold { .. }
            | Self::Blight(_)
            | Self::BlightX { .. }
            | Self::BeholdChosenType { .. }
            | Self::Choose(_)
            | Self::DiscardAtRandom
            | Self::DiscardHand
            | Self::RevealChosen
            | Self::Object { .. }
            | Self::Tap(..)
            | Self::TapPower { .. }
            | Self::SacrificePower { .. }
            | Self::AddCounters { .. }
            | Self::Loyalty(_) => None,
            Self::All(parts) => parts
                .iter()
                .filter_map(Self::mana)
                .reduce(|a, b| a.plus(&b)),
        }
    }

    /// The parts of this cost other than mana, or `None` when it is all mana
    /// (an alternative cost's non-mana payment).
    pub fn without_mana(&self) -> Option<Self> {
        match self {
            Self::Mana(_) => None,
            Self::All(parts) => {
                let mut rest: Vec<Self> = parts
                    .iter()
                    .filter(|part| part.mana().is_none())
                    .cloned()
                    .collect();
                match rest.len() {
                    0 => None,
                    1 => rest.pop(),
                    _ => Some(Self::All(rest)),
                }
            }
            other => other.mana().is_none().then(|| other.clone()),
        }
    }

    /// A waterbend cost's printed symbols, "{X}{5}"; `None` for another cost.
    pub fn waterbend_symbols(&self) -> Option<String> {
        let Self::Waterbend { generic, x } = self else {
            return None;
        };
        let mut symbols = "{X}".repeat(usize::from(*x));
        if *generic > 0 || *x == 0 {
            symbols.push_str(&format!("{{{generic}}}"));
        }
        Some(symbols)
    }

    /// The generic mana waterbend taps may pay when `{X}` is announced as
    /// `x`: every waterbend part of this cost.
    pub fn waterbend_generic(&self, x: u8) -> u8 {
        match self {
            Self::Waterbend { generic, x: each } => generic.saturating_add(each.saturating_mul(x)),
            Self::All(parts) => parts
                .iter()
                .fold(0, |sum, part| sum.saturating_add(part.waterbend_generic(x))),
            _ => 0,
        }
    }

    /// Whether some way of paying this cost spends mana.
    pub fn may_spend_mana(&self) -> bool {
        match self {
            Self::AnyOf(parts) | Self::All(parts) => parts.iter().any(Self::may_spend_mana),
            cost => cost
                .mana()
                .is_some_and(|mana| mana.mana_value > 0 || mana.x > 0),
        }
    }

    /// Alternative mana prices take activation modifiers separately (CR 601.2f).
    pub fn has_mana_branch(&self) -> bool {
        matches!(self, Self::AnyOf(branches) if branches.iter().any(|cost| matches!(cost, Self::Mana(_))))
    }

    /// Total life this cost requires; 0 without a life component.
    pub fn life(&self) -> u32 {
        match self {
            Self::Life(life) => *life,
            Self::All(parts) => parts.iter().map(Self::life).sum(),
            _ => 0,
        }
    }
}

/// Counters a zone move puts on the entering permanent. A single counter
/// retains its original bare-kind representation in card learning programs.
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Debug,
    PartialEq,
    Eq,
    crate::walk::Walk,
)]
pub struct EntryCounters {
    pub kind: CounterKind,
    #[author(default = EffectValue::Fixed(1))]
    pub count: EffectValue,
    /// CR 614.12: the counters apply only if the permanent, as it would exist
    /// on the battlefield after copy effects and continuous effects, matches
    /// ("If a creature enters this way, it enters with an additional +1/+1
    /// counter").
    #[author(default)]
    pub if_entering: Option<Box<CardPredicate>>,
}

impl From<CounterKind> for EntryCounters {
    fn from(kind: CounterKind) -> Self {
        Self {
            kind,
            count: EffectValue::Fixed(1),
            if_entering: None,
        }
    }
}

impl serde::Serialize for EntryCounters {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match &self.if_entering {
            Some(predicate) => (&self.kind, &self.count, predicate).serialize(serializer),
            None if self.count == EffectValue::Fixed(1) => self.kind.serialize(serializer),
            None => (&self.kind, &self.count).serialize(serializer),
        }
    }
}

/// Where a countered spell goes instead of its owner's graveyard
/// (CR 701.6a, 614.1a).
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    crate::walk::Walk,
)]
pub enum CounterDestination {
    /// "Put it into its owner's hand instead" (Remand).
    Hand,
    /// "Put it on top of its owner's library instead" (Memory Lapse).
    LibraryTop,
}

/// Where in a library a moved or ordered card goes.
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    crate::walk::Walk,
)]
pub enum LibraryEnd {
    Top,
    Bottom,
    /// "Nth from the top": `n - 1` cards stay above it, or it goes on the
    /// bottom of a library with fewer cards (CR 401.5). Counts from 1, so
    /// `FromTop(2)` is "second from the top".
    FromTop(u8),
    /// "On the bottom of your library in a random order": nobody chooses or
    /// learns the order (CR 401.4).
    BottomRandom,
}

/// Which objects a verb acts on, read as the instruction resolves
/// (`Game::select`). A verb acts only on the objects it can: counters, taps
/// and sacrifices need battlefield permanents, a move any card object, a
/// continuous effect a permanent or player.
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    crate::walk::Walk,
)]
#[author(tag = "select")]
pub enum ObjectSelector {
    /// The exact source while live and not phased out. A qualifying
    /// departure trigger can also find its immediate graveyard or exile
    /// arrival (CR 400.7e, f). Use `Paid`, `Moved` or `Remembered` to name
    /// an object moved by this ability's cost or effect (CR 400.7j).
    This,
    /// The clause's chosen target. In an effect list without an explicit
    /// `TargetClause`, the first selector to read the target carries
    /// `Some(spec)` and declares the implicit clause ("target creature");
    /// every other use is `None` ("it").
    Target(Option<Box<TargetSpec>>),
    /// The legal targets of a specified clause, independent of the cursor.
    ClauseTarget(usize),
    /// All eligible targets across the frame's targeting clauses.
    AllTargets,
    /// All eligible targets of the active clause, acted on by one instruction
    /// ("put a counter on each target"). Unlike `ForEachTarget`, this does not
    /// run a separate instruction sequence or commit a separate event per slot.
    Targets,
    /// The clause's chosen target permanent and every other permanent with
    /// the same name as it (CR 201.2a: an empty name matches nothing), fixed
    /// together so one instruction acts on all of them at once ("destroy
    /// target nonland permanent and all other permanents with the same name
    /// as that permanent"). Nothing once the target is illegal (CR 608.2b).
    TargetAndSameName(Option<Box<TargetSpec>>),
    /// The distinct permanents counters were put on this way (CR 122.6).
    CountersPutThisWay,
    /// The permanent whose event fired the trigger ("that creature", "that
    /// token"), which the trigger keeps as its context.
    Triggering,
    /// The permanent a `DealsDamage` event damaged ("that permanent"; CR 120.3).
    /// A damaged player is `Players(TriggeringPlayer)`.
    TriggeringDamageRecipient,
    /// The player or planeswalker the triggering attacker was attacking when
    /// it was declared ("the player or planeswalker it's attacking",
    /// CR 508.1, 608.2c). A planeswalker that left the battlefield is nothing.
    AttackedDefender,
    /// The permanents the triggering spell targeted ("those creatures"),
    /// from its last known targets once it has left the stack (CR 608.2h).
    TriggeringSpellTargets,
    /// Every spell and ability on the stack that `controller` controls
    /// (CR 405.1). Only spells are card objects; `Counter` also reaches the
    /// abilities.
    Stack { controller: Actor },
    /// Objects captured when a delayed trigger was created, still in the same
    /// incarnation; separate from the object supplied by its triggering event.
    Remembered,
    /// Cards in exile linked to the exact ability source (CR 607.2a).
    ExiledWithSource,
    /// Every card in the resolving player's library except its bottom card.
    LibraryExceptBottom,
    /// The object the source Aura or Equipment is attached to.
    Attached,
    /// Every permanent attached to an object `of` names, in battlefield
    /// order ("an Equipment attached to that creature", CR 301.5). Phased-out
    /// attachments are treated as though they do not exist (CR 702.26b).
    AttachedTo(Box<ObjectSelector>),
    /// Equipment from `equipment` that can legally attach to at least one
    /// creature in `hosts` as this instruction resolves (CR 301.5c).
    CanEquip {
        equipment: Box<ObjectSelector>,
        hosts: Box<ObjectSelector>,
    },
    /// The token this resolution created last ("that token").
    CreatedThisWay,
    /// The Army the scope's latest `Effect::Amass` chose ("the amassed
    /// Army", CR 701.47c), as it still exists; nothing if none was chosen.
    Amassed,
    /// The exact permanent that granted the resolving ability ("return
    /// Trusty Boomerang"); nothing once it has left the battlefield.
    Grantor,
    /// The objects the resolution's latest `Move` or `Sacrifice` moved, as
    /// they now exist ("then return it to the battlefield").
    Moved,
    /// The battlefield objects the resolution's latest `Move` or `Sacrifice`
    /// moved, as they last existed there (CR 608.2h, 400.7): "the sacrificed
    /// creature's power". Unlike `Moved` it never names the arrivals, so
    /// later draws cannot widen it.
    Departed,
    /// Cards moved by the latest mill, surveil or discard in this scope. Milled
    /// cards are tracked only to a public zone (CR 701.17c). Later moves do not
    /// replace this distinct instruction result.
    CardsThisWay,
    /// The permanents the scope's latest damage instruction dealt damage
    /// to, as they still exist ("a creature dealt damage this way");
    /// prevented damage deals none.
    DamagedThisWay,
    /// The cards in your hand that you drew this turn (CR 121.1).
    DrawnThisTurn,
    /// Exact objects chosen by the enclosing SelectObjects operation.
    Selected,
    /// Exact objects from the enclosing `SelectObjects`' `from` domain that
    /// were not chosen (`from` minus `Selected`, still live). Available in
    /// both `effects` and `if_declined`.
    Unselected,
    /// Top N cards of the resolving player's library, top first, fixed when
    /// the instruction runs.
    LibraryTop(Box<EffectValue>),
    /// Bottom N cards of the resolving player's library (CR 401.5), bottom
    /// first, read when the instruction runs.
    LibraryBottom(Box<EffectValue>),
    /// Top N cards of the one resolved player's library, top first: the
    /// resolving controller still chooses and looks ("look at the top nine
    /// cards of target opponent's library").
    LibraryTopOf {
        player: PlayerSelector,
        count: Box<EffectValue>,
    },
    /// The objects that paid the resolving spell's or ability's cost by
    /// being `How` ("the sacrificed creature", CR 602.2b). Property reads
    /// use each object's last known information once it has left; the
    /// selection names only those still in their paying appearance.
    Paid(How),
    /// The objects that paid toward `Toward` by any means ("each creature
    /// that convoked this spell", CR 702.51a). Reads last known
    /// information once an object has left (CR 608.2h).
    PaidToward(Toward),
    /// The objects `of` names that match [predicate], without a choice
    /// ("put all instant and sorcery cards from among them into your hand").
    Matching {
        of: Box<ObjectSelector>,
        predicate: Box<CardPredicate>,
        /// Only objects now in this zone: "put into a graveyard this way"
        /// leaves out a card a replacement exiled instead (CR 614.6).
        #[serde(skip_serializing_if = "Option::is_none")]
        in_zone: Option<ZoneType>,
        /// Only objects this player owns ("the cards you shuffled in this
        /// way", CR 108.3), read where `you` is the resolving player.
        #[serde(default, skip_serializing_if = "Actor::is_any")]
        owned_by: Actor,
        /// Only permanents this player now controls (CR 108.4), read where
        /// `you` is the resolving player: a delayed return that checks the
        /// moved permanent is still under your control.
        #[serde(default, skip_serializing_if = "Actor::is_any")]
        controlled_by: Actor,
    },
    /// Cards the resolving player owns in a zone. Hidden selection retains
    /// the zone provenance across sampled worlds.
    Zone(ZoneType),
    /// Cards the resolving player owns outside the game (CR 400.11).
    OutsideGame,
    /// Cards `player` owns in a zone ("search target opponent's library",
    /// "that player's hand"). The resolving player selects, and only that zone
    /// is revealed to them; an absent or multi-player selection selects
    /// nothing. The resolving player's own zone is `Zone`.
    ZoneOf {
        player: PlayerSelector,
        zone: ZoneType,
    },
    /// Every object any member selects ("a card in their hand or that
    /// creature"), without duplicates.
    Union(Vec<ObjectSelector>),
    /// The next spell the resolving player casts, captured at commitment.
    NextSpellYouCast,
    /// A permanent matching the clause, chosen by the resolving player ("sacrifice a creature",
    /// "tap a creature you control"); the instruction suspends on the choice
    /// (`Decision::ChooseObject`) and runs over it.
    Chosen {
        clause: Box<ObjectClause>,
        #[serde(skip_serializing_if = "Option::is_none")]
        except: Option<Except>,
    },
    /// Every matching permanent, graveyard or exile card, or spell (CR 112.1).
    /// A bound controller narrows battlefield and stack matches. Boxed so the
    /// bounds do not size every `Effect`.
    Each(Box<EachSelector>),
    /// The object a continuous effect is modifying.
    Affected,
    /// Players named by a player-accepting verb. Use `Target` or
    /// `ClauseTarget` for targeted players so the verb reads the target slots
    /// directly, including any divided amounts.
    Players(PlayerSelector),
    /// CR 601.3b, 611.2c: the next spell you cast with this type.
    NextSpellOfType(crate::card::CardType),
    /// CR 113.7a: sources of abilities countered by the preceding instruction.
    CounteredAbilitySources,
    /// First matching card from the top, determined at resolution (CR 404.2).
    GraveyardTopMatching {
        owner: PlayerSelector,
        predicate: Box<CardPredicate>,
    },
}

/// The clause and bounds of [`ObjectSelector::Each`].
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    crate::walk::Walk,
)]
pub struct EachSelector {
    pub clause: Box<ObjectClause>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub controller: Option<BoundController>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub except: Option<Except>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_mana_value: Option<Box<EffectValue>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exact_mana_value: Option<Box<EffectValue>>,
    /// "with toughness N or less", N read as the instruction resolves
    /// (CR 608.2h), checked against effective toughness.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_toughness: Option<Box<EffectValue>>,
    /// "with power N or greater", N read as the instruction resolves
    /// (CR 608.2h), checked against effective power (CR 613.1g).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_power: Option<Box<EffectValue>>,
    /// "with the same name as that permanent" (CR 201.2a): the frame's
    /// present primary target names the match. A nameless target
    /// (face-down, CR 708.2) matches nothing.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub same_name_as_target: bool,
}

impl EachSelector {
    pub fn new(clause: ObjectClause) -> Self {
        Self {
            clause: Box::new(clause),
            controller: None,
            except: None,
            max_mana_value: None,
            exact_mana_value: None,
            max_toughness: None,
            min_power: None,
            same_name_as_target: false,
        }
    }
}

/// A player binding that further restricts the controller of an `Each` match.
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    crate::walk::Walk,
)]
pub enum BoundController {
    /// The frame's primary target player.
    TargetPlayer,
    /// The opponent named by the source's entry choice, if it made one.
    ChosenPlayer,
    /// Players the exact source hit in combat this turn.
    DamagedBySourceInCombat,
    /// The event-fixed player of the trigger.
    TriggeringPlayer,
    /// The recipient player of the instruction's current per-recipient
    /// evaluation (CR 608.2c): "each player ... equal to the number of
    /// nonbasic lands that player controls".
    AffectedPlayer,
    /// The still-legal player targets of the separately declared (zero-based)
    /// targeting clause (CR 115.3, 608.2b): "deals 1 damage to each
    /// creature they control" after a later clause became active.
    TargetClause(usize),
    /// The current controller of the frame's present primary target
    /// permanent (CR 608.2b: nobody if it is no longer a legal target).
    TargetController,
}

/// What a `Chosen` or `Each` selector leaves out.
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    crate::walk::Walk,
)]
pub enum Except {
    /// "another": the source permanent.
    This,
    /// "other": the permanent whose event triggered the ability.
    Triggering,
    /// Exact arrivals of the preceding movement ("another permanent card").
    Moved,
    /// "all other": the clause's chosen target (Avatar's Wrath).
    Target,
    /// Exact objects from the preceding token creation ("all other Nightmare
    /// tokens you control").
    CreatedThisWay,
    /// Permanents bound in `frame.remembered` during this resolution.
    Remembered,
    /// Each selected permanent ("destroy all other permanents" after each
    /// player chose lands to keep, CR 101.4).
    Selected,
    /// Each selected permanent, and every permanent of its controller that
    /// shares a creature type with it (CR 205.3m): what "all other creatures
    /// ... that don't share a creature type with the chosen creature" keeps.
    SelectedAndKin,
    /// Permanents matching the predicate and the specified owner and controller.
    Matching {
        #[serde(skip_serializing_if = "Whose::is_any")]
        whose: Whose,
        predicate: Box<CardPredicate>,
    },
}

impl ObjectSelector {
    pub fn this() -> Self {
        ObjectSelector::This
    }

    pub fn is_this(&self) -> bool {
        matches!(self, Self::This)
    }

    pub fn you() -> Self {
        Self::Players(PlayerSelector::You)
    }

    pub fn is_you(&self) -> bool {
        matches!(self, Self::Players(PlayerSelector::You))
    }

    pub fn property(self, property: ObjectProperty, aggregate: Aggregate) -> EffectValue {
        EffectValue::Property {
            of: Box::new(self),
            property,
            aggregate,
        }
    }

    pub fn matching(self, predicate: CardPredicate) -> Self {
        Self::Matching {
            of: Box::new(self),
            predicate: Box::new(predicate),
            in_zone: None,
            owned_by: Actor::AnyPlayer,
            controlled_by: Actor::AnyPlayer,
        }
    }

    /// Count every object named by this selector. Bare `Moved` counts the
    /// committed moves, even if an arrival has since changed zones again.
    pub fn count(self) -> EffectValue {
        EffectValue::Objects {
            of: Box::new(self),
            in_zone: None,
        }
    }

    /// Every [predicate] card in graveyards `owner` names ("cards in your
    /// graveyard", "in all graveyards").
    pub fn graveyard(owner: Actor, predicate: CardPredicate) -> Self {
        Self::each(ObjectClause::graveyard_card_by(owner, predicate))
    }

    /// "Each [predicate] you control".
    pub fn each_you_control(predicate: CardPredicate) -> Self {
        Self::each(ObjectClause::permanent_you_control(predicate))
    }

    /// Recognize the same unrestricted selection used by counts and thresholds.
    pub fn as_each_you_control(&self) -> Option<&CardPredicate> {
        self.as_each_you_control_except(None)
    }

    /// A controlled battlefield selection with exactly the given exclusion.
    pub fn as_each_you_control_except(&self, except: Option<&Except>) -> Option<&CardPredicate> {
        self.each_clause_except(except)?
            .sole_battlefield_predicate(Whose::controlled_by(Actor::You))
    }

    pub fn as_each_zone_card(&self, zone: ZoneType) -> Option<(Actor, &CardPredicate)> {
        self.each_clause_except(None)?
            .sole_zone_owner_predicate(zone)
    }

    fn each_clause_except(&self, expected: Option<&Except>) -> Option<&ObjectClause> {
        match self {
            Self::Each(each) => match &**each {
                EachSelector {
                    clause,
                    controller: None,
                    except,
                    max_mana_value: None,
                    exact_mana_value: None,
                    max_toughness: None,
                    min_power: None,
                    same_name_as_target: false,
                } if except.as_ref() == expected => Some(clause),
                _ => None,
            },
            _ => None,
        }
    }

    /// Every card object admitted by a battlefield or public card zone clause.
    pub fn each(clause: ObjectClause) -> Self {
        Self::Each(Box::new(EachSelector::new(clause)))
    }

    pub fn each_controlled_by(controller: BoundController, predicate: CardPredicate) -> Self {
        Self::Each(Box::new(EachSelector {
            controller: Some(controller),
            ..EachSelector::new(ObjectClause::permanent(predicate))
        }))
    }

    /// "Each other [predicate] you control".
    pub fn each_other_you_control(predicate: CardPredicate) -> Self {
        Self::Each(Box::new(EachSelector {
            except: Some(Except::This),
            ..EachSelector::new(ObjectClause::permanent_you_control(predicate))
        }))
    }

    /// "A [predicate] you control", chosen as the instruction resolves.
    pub fn chosen(predicate: CardPredicate) -> Self {
        Self::chosen_matching(ObjectClause::permanent_you_control(predicate))
    }

    pub fn chosen_matching(clause: ObjectClause) -> Self {
        Self::Chosen {
            clause: Box::new(clause),
            except: None,
        }
    }

    /// "Another [predicate] you control", chosen as the instruction resolves.
    pub fn another_chosen(predicate: CardPredicate) -> Self {
        Self::Chosen {
            clause: Box::new(ObjectClause::permanent_you_control(predicate)),
            except: Some(Except::This),
        }
    }

    /// A declaration of the implicit targeting clause on its chosen object.
    pub fn target(spec: TargetSpec) -> Self {
        Self::Target(Some(Box::new(spec)))
    }

    /// Whether this names cards in a library; `selected_in_library` answers
    /// for `Selected` and `Unselected`.
    fn names_library(&self, selected_in_library: bool) -> bool {
        match self {
            Self::LibraryExceptBottom
            | Self::LibraryTop(_)
            | Self::LibraryBottom(_)
            | Self::LibraryTopOf { .. }
            | Self::Zone(ZoneType::Library)
            | Self::ZoneOf {
                zone: ZoneType::Library,
                ..
            } => true,
            Self::Selected | Self::Unselected => selected_in_library,
            Self::Matching { of, .. } | Self::AttachedTo(of) => {
                of.names_library(selected_in_library)
            }
            Self::Union(members) => members
                .iter()
                .any(|member| member.names_library(selected_in_library)),
            _ => false,
        }
    }

    /// Whether this names a chosen target, declared here or elsewhere.
    pub fn reads_target(&self) -> bool {
        match self {
            Self::Target(_)
            | Self::Targets
            | Self::TargetAndSameName(_)
            | Self::ClauseTarget(_)
            | Self::AllTargets => true,
            Self::Each(each) => {
                each.controller == Some(BoundController::TargetPlayer)
                    || each.controller == Some(BoundController::TargetController)
                    || each.same_name_as_target
            }
            Self::Players(who) => who.reads_target(),
            Self::Matching { of, .. } | Self::AttachedTo(of) => of.reads_target(),
            Self::Union(members) => members.iter().any(Self::reads_target),
            Self::CanEquip { equipment, hosts } => equipment.reads_target() || hosts.reads_target(),
            Self::GraveyardTopMatching { owner: player, .. }
            | Self::LibraryTopOf { player, .. }
            | Self::ZoneOf { player, .. } => player.reads_target(),
            _ => false,
        }
    }

    /// The spec this selector declares; a back-reference declares none.
    pub fn declared_target(&self) -> Option<&TargetSpec> {
        match self {
            Self::Target(spec) | Self::TargetAndSameName(spec) => spec.as_deref(),
            Self::Matching { of, .. } | Self::AttachedTo(of) => of.declared_target(),
            Self::Union(members) => members.iter().find_map(Self::declared_target),
            Self::CanEquip { equipment, hosts } => equipment
                .declared_target()
                .or_else(|| hosts.declared_target()),
            Self::GraveyardTopMatching { owner: player, .. }
            | Self::LibraryTopOf { player, .. }
            | Self::ZoneOf { player, .. } => player.declared_target(),
            Self::Each(each) if each.controller == Some(BoundController::TargetPlayer) => {
                Some(&TARGET_PLAYER)
            }
            Self::This
            | Self::Targets
            | Self::Affected
            | Self::ClauseTarget(_)
            | Self::AllTargets
            | Self::Triggering
            | Self::TriggeringSpellTargets
            | Self::TriggeringDamageRecipient
            | Self::AttackedDefender
            | Self::Stack { .. }
            | Self::Attached
            | Self::Remembered
            | Self::CreatedThisWay
            | Self::Amassed
            | Self::LibraryExceptBottom
            | Self::ExiledWithSource
            | Self::Grantor
            | Self::Moved
            | Self::Departed
            | Self::CountersPutThisWay
            | Self::CardsThisWay
            | Self::DamagedThisWay
            | Self::OutsideGame
            | Self::Selected
            | Self::Unselected
            | Self::DrawnThisTurn
            | Self::LibraryTop(_)
            | Self::LibraryBottom(_)
            | Self::Paid(_)
            | Self::PaidToward(_)
            | Self::Zone(_)
            | Self::NextSpellOfType(_)
            | Self::CounteredAbilitySources
            | Self::NextSpellYouCast
            | Self::Players(_)
            | Self::Chosen { .. }
            | Self::Each(_) => None,
        }
    }

    /// Whether the selector reads the top cards of a library.
    pub fn is_library_top(&self) -> bool {
        matches!(self, Self::LibraryTop(_) | Self::LibraryTopOf { .. })
    }

    /// Whether the selector asks the resolving player to choose.
    pub fn is_chosen(&self) -> bool {
        matches!(self, Self::Chosen { .. })
    }
}

/// How a card a [`Effect::Move`] exiles stays linked to the exact source
/// (CR 607.2a); either link lasts only while the source is on the
/// battlefield as it exiles.
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    crate::walk::Walk,
)]
pub enum LinkedExile {
    /// "Exiled with this creature": the link outlives the source, so a
    /// later `CastFrom::ExiledWithSource` window still finds the card.
    WithSource,
    /// "Until this creature leaves the battlefield": the card returns at
    /// once (no stack) when the source leaves (CR 610.3).
    UntilSourceLeaves,
    /// Champion (CR 702.72a): exiled with the source like `WithSource`, and
    /// the exile is also a championing of that permanent (CR 702.72c).
    Champion,
    /// CR 610.3. Wait for a new designation, even if an opponent is already monarch.
    UntilOpponentBecomesMonarch,
}

/// Who chooses the card an `ExileLinked` effect exiles.
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    crate::walk::Walk,
)]
pub enum LinkedChooser {
    Controller,
    Owner,
}

/// The next interval actually taken by a controlled player (CR 720).
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    crate::walk::Walk,
)]
pub enum PlayerControlDuration {
    NextCombat,
    NextTurn,
}

/// Printed bullets and the number that may be chosen (CR 700.2).
/// With no explicit limit, exactly one bullet is chosen.
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Debug,
    Default,
    PartialEq,
    Eq,
    serde::Serialize,
    crate::walk::Walk,
)]
#[author(default)]
pub struct Modes {
    pub modes: Vec<Vec<Effect>>,
    #[serde(skip_serializing_if = "crate::is_zero")]
    pub min: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub up_to: Option<EffectValue>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub unchosen: bool,
    /// The same printed bullet may be chosen multiple times (CR 700.2d).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub allow_repeat: bool,
    /// "Choose one that hasn't been chosen this turn" (CR 700.2): the same
    /// record as `unchosen`, forgotten at end of turn.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub unchosen_this_turn: bool,
    /// What a kicked cast (teamwork) does to the choice of bullets.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub when_kicked: Option<WhenKicked>,
    /// Mode costs (CR 700.2h): the additional mana cost of each bullet,
    /// aligned with `modes`; empty for an ordinary modal spell. Tiered
    /// chooses one (CR 702.183); spree is `min` 1 up to every bullet
    /// (CR 702.172).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub costs: Vec<ManaCost>,
    /// CR 702.120a: an additional cost for each chosen mode beyond the first.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub escalate: Option<Box<PaymentCost>>,
    /// CR 700.2i: "choose up to N {P} worth of modes"; the spell's total
    /// pawprints. Each bullet's own {P} count is in `pawprints`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pawprint_budget: Option<u8>,
    /// CR 700.2i: the {P} symbols of each bullet, aligned with `modes`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pawprints: Vec<u8>,
}

/// How a kicked cast changes which bullets a spell chooses.
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    crate::walk::Walk,
)]
pub enum WhenKicked {
    /// "If this spell was cast using teamwork, choose both instead": every
    /// bullet is chosen.
    ChooseAll,
    /// "...instead [do the second thing]": an unkicked cast takes only the
    /// first bullet and a kicked cast only the second. The pair is a
    /// conditional that reuses per-mode targets, not a CR 700.2 mode choice.
    Instead,
    /// CR 702.33a: "If this spell was kicked, choose any number instead": a
    /// kicked cast chooses none through every bullet, each at most once.
    ChooseAnyNumber,
}

impl Modes {
    /// CR 700.2i. No balance for an unweighted spell or an invalid selection.
    pub fn remaining_pawprints(&self, chosen: &[usize]) -> Option<u8> {
        chosen
            .iter()
            .try_fold(self.pawprint_budget?, |left, &mode| {
                left.checked_sub(*self.pawprints.get(mode)?)
            })
    }

    pub fn has_mode_costs(&self) -> bool {
        !self.costs.is_empty() || self.escalate.is_some()
    }

    /// What choosing the bullets reads: the record of earlier choices, how the
    /// source was cast, and the limit on how many are chosen.
    fn header_reads(&self) -> ContextMask {
        let Self {
            modes: _,
            min: _,
            up_to,
            unchosen,
            unchosen_this_turn,
            allow_repeat: _,
            when_kicked,
            costs: _,
            escalate: _,
            pawprint_budget: _,
            pawprints: _,
        } = self;
        ContextMask::SOURCE_RECORDED_STATE.when(*unchosen || *unchosen_this_turn)
            | ContextMask::SOURCE_CAST_PAYMENT.when(when_kicked.is_some())
            | up_to
                .as_ref()
                .map_or(ContextMask::NONE, |limit| limit.context_reads())
    }

    /// The bullets chosen without a choice, when a kicked or unkicked cast
    /// fixes them (`WhenKicked`).
    pub fn fixed_for(&self, kicked: bool) -> Option<Vec<usize>> {
        match (self.when_kicked?, kicked) {
            (WhenKicked::ChooseAll, true) => Some((0..self.modes.len()).collect()),
            (WhenKicked::ChooseAll, false) => None,
            (WhenKicked::ChooseAnyNumber, _) => None,
            (WhenKicked::Instead, kicked) => Some(vec![usize::from(kicked)]),
        }
    }

    pub fn selected<'a, 'm>(
        &'a self,
        chosen: &'m [usize],
    ) -> impl Iterator<Item = &'a Effect> + Clone + use<'a, 'm> {
        self.selected_modes(chosen).flatten()
    }

    /// Each chosen mode's instructions, one slice per mode (CR 700.2).
    pub fn selected_modes<'a, 'm>(
        &'a self,
        chosen: &'m [usize],
    ) -> impl Iterator<Item = &'a [Effect]> + Clone + use<'a, 'm> {
        chosen.iter().map(|&index| self.modes[index].as_slice())
    }
}

pub fn single_mode(chosen: &[usize]) -> Option<usize> {
    match chosen {
        [mode] => Some(*mode),
        _ => None,
    }
}

/// A permission to cast spells while an instruction resolves (CR 608.2g).
/// Its mana value bounds are read once as the instruction begins (CR
/// 608.2h) and every later offer and continuation reads that frozen record.
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    crate::walk::Walk,
)]
pub struct CastWindow {
    /// Where the offered cards are.
    pub from: CastFrom,
    /// Which spells qualify, read as each is offered.
    pub predicate: CardPredicate,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mana_value: Option<CastManaValue>,
    /// "Any number of spells"; otherwise one.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub any_number: bool,
    /// What the spells cost: their own mana cost, nothing, or a stated mana
    /// cost in its place (CR 118.9).
    #[serde(skip_serializing_if = "crate::is_zero")]
    pub cost: PlayCost,
    #[serde(skip_serializing_if = "crate::is_zero")]
    pub leave_stack: LeaveStack,
    /// Instructions that run when the window closes with nothing cast
    /// ("If you don't [cast it], ...").
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub if_none_cast: Vec<Effect>,
    /// Instructions that run once the window closes after a spell was cast
    /// ("If you do", CR 608.2g, 601.2i).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub after_cast: Vec<Effect>,
    /// "Mana of any type can be spent to cast that spell" (CR 609.4b).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spending: Option<ManaSpending>,
    /// Land cards offered may be played instead (CR 305.2): only by their
    /// controller during their own turn with a land play available.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub play_lands: bool,
    /// "Up to N spells": the most casts offered. Unset, `any_number` decides.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_casts: Option<u8>,
    /// The keyword a spell cast this way is recorded with ("if you cast a
    /// creature spell this way", CR 702.62a).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keyword: Option<crate::permission::PlayKeyword>,
    /// "Cast it transformed" (CR 712.8b, 310.11): each card is cast as its
    /// back face, which a transforming card's own front never offers.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub transformed: bool,
}

impl CastWindow {
    /// One spell from `from`, paying its costs.
    pub fn new(from: CastFrom) -> Self {
        Self {
            from,
            predicate: CardPredicate::default(),
            mana_value: None,
            any_number: false,
            cost: PlayCost::Normal,
            leave_stack: LeaveStack::Normal,
            if_none_cast: Vec::new(),
            after_cast: Vec::new(),
            spending: None,
            play_lands: false,
            max_casts: None,
            keyword: None,
            transformed: false,
        }
    }

    /// The same window without paying mana costs.
    pub fn free(self) -> Self {
        Self {
            cost: PlayCost::WithoutPayingManaCost,
            ..self
        }
    }
}

/// Where a [`CastWindow`] finds its cards.
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    crate::walk::Walk,
)]
pub enum CastFrom {
    Hand,
    Graveyard,
    /// The exact cards `what` names, still in a hand, a graveyard or exile.
    Objects(ObjectSelector),
    /// Copies of the exiled cards `what` names, made in exile as the
    /// instruction begins (CR 707.12).
    CopiesOf(ObjectSelector),
    /// Cards exiled with this source's linked ability (CR 607), filtered by owner.
    ExiledWithSource {
        owner: Actor,
    },
    /// Exiled cards `owner` owns that have a `counter` counter (CR 122.1).
    ExiledWithCounter {
        counter: CounterKind,
        owner: Actor,
    },
    /// The top card of your library, which you look at; it stays if not cast.
    LibraryTop,
    /// The top `count` cards of your library, which you look at; each not
    /// cast goes on the bottom in a random order.
    LookLibraryTop(Box<EffectValue>),
    /// The top card of each player's library, exiled.
    EachLibraryTop,
    /// Cards exiled from the top of your library until a nonland card is
    /// exiled; that card goes to your hand unless cast.
    UntilNonland,
    /// Cascade (CR 702.85a): cards exiled from the top of your library until
    /// a nonland card with lesser mana value than the source spell; every
    /// card exiled this way and not cast goes on the bottom in a random order.
    Cascade,
}

/// A mana value bound on a [`CastWindow`]'s spells.
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    crate::walk::Walk,
)]
pub enum CastManaValue {
    /// Each spell's mana value is less than this.
    Below(EffectValue),
    /// The spells' total mana value is at most this.
    TotalAtMost(EffectValue),
}

/// How a spell copy gets its targets (CR 707.10c–e).
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    crate::walk::Walk,
)]
pub enum CopyTargets {
    MayChooseNew,
    /// One copy for each legal permanent named, with every slot aimed at it.
    Each(ObjectSelector),
    /// One copy targeting one legal permanent named, chosen by its controller.
    Set(ObjectSelector),
    /// One copy with the original's targets (CR 707.10). It is made as the
    /// instruction resolves, so a following instruction names it with
    /// `CreatedThisWay` ("the copy gains haste").
    Keep,
}

#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    crate::walk::Walk,
)]
#[author(tag = "effect")]
pub enum Effect {
    /// A continuous effect from this resolution (CR 611): `modification`
    /// for each permanent or player `affected` names,
    /// the set fixed as it resolves (CR 611.2c); amounts are read then.
    ApplyContinuous {
        affected: ObjectSelector,
        modification: Modification<EffectValue>,
        duration: EffectDuration,
    },
    /// Put `amount` counters of `kind` on each permanent or player `on` names,
    /// `amount` read as the instruction resolves.
    PutCounters {
        on: ObjectSelector,
        kind: CounterKind,
        amount: EffectValue,
    },
    /// "Each creature [`among`] gains each of these abilities if any creature
    /// [`among`] has it" until `duration`: the creatures and the shared
    /// abilities are fixed as it resolves (CR 611.2c). `keywords` are shared
    /// as listed; `protection` and `landwalk` share every protection and
    /// landwalk quality individually (CR 702.1c).
    ShareAbilities {
        among: ObjectSelector,
        keywords: Keywords,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        protection: bool,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        landwalk: bool,
        duration: EffectDuration,
    },
    /// Training's instruction (CR 702.149a): put a +1/+1 counter on the
    /// source. Counters it puts there make the source train (CR 702.149c).
    Train,
    /// "Put its counters on [on]": every counter `from` has, or had as it
    /// last existed on the battlefield (CR 603.10a), kind by kind.
    PutCountersFrom {
        from: ObjectSelector,
        on: ObjectSelector,
        /// Only counters of this kind ("double the number of +1/+1
        /// counters"); unset puts every kind.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        kind: Option<CounterKind>,
    },
    /// The players `who` names sacrifice each permanent `what` names that
    /// they control (CR 701.21a), as one event; a `Chosen` selector asks
    /// the resolving player to pick one, and only then may `optional` let
    /// them decline ("you may sacrifice a creature"). What the resolving
    /// player sacrificed is read by a following "if you do"
    /// ([`Condition::Moved`]). An `exploit` sacrifice is the one an exploit
    /// ability makes (CR 702.110b): its source, if still on the battlefield
    /// as the ability resolves, exploits what it sacrifices.
    Sacrifice {
        #[author(default = PlayerSelector::You)]
        #[serde(skip_serializing_if = "PlayerSelector::is_you")]
        who: PlayerSelector,
        what: ObjectSelector,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        optional: bool,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        exploit: bool,
    },
    /// Move each object `what` names to `to`: a permanent, a graveyard or
    /// exiled card, or a spell on the stack (which ceases to be cast). A
    /// card entering the battlefield enters under the resolving player's
    /// control (CR 110.2b) unless `under` names another player, `tapped`
    /// and `with_counters` as stated; one moved to a library is shuffled
    /// into its owner's. `linked` keeps an exiled card linked to the exact
    /// source. A card leaving a graveyard for a hand is revealed. The moved
    /// objects become [`ObjectSelector::Moved`] and answer
    /// [`Condition::Moved`].
    Move {
        /// Move a hidden card into hand without revealing its identity.
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        unrevealed: bool,
        /// Exile face down (CR 406.3): hidden until a play grant reveals it.
        /// Onto the battlefield, a plain face-down 2/2 creature (CR 708.2a)
        /// that no special action turns up for its mana cost.
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        face_down: bool,
        /// Enter the battlefield cloaked (CR 701.58a): face down as a 2/2
        /// with ward {2}, under the resolving player's control (CR 110.2a).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        cloaked: bool,
        /// Put the chosen objects in a random order before moving them
        /// (CR 701.24a), so their order reveals nothing about which is which.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        shuffled: bool,
        /// A stated end replaces the usual shuffle-into-library movement.
        #[serde(skip_serializing_if = "Option::is_none")]
        library_end: Option<LibraryEnd>,
        /// "Just beneath the top X cards" (CR 401.5): overrides `library_end`
        /// with the depth read as the instruction resolves; 0 is the top and
        /// a library with fewer cards takes the bottom.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        library_depth: Option<Box<EffectValue>>,
        what: ObjectSelector,
        to: ZoneType,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        tapped: bool,
        /// Enter with the back face up; a card without one stays where it is.
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        transformed: bool,
        /// Enter the battlefield attacking (CR 508.4): during its
        /// controller's combat it attacks a defender chosen as it enters;
        /// otherwise it simply enters. Independent of `tapped`.
        #[serde(skip_serializing_if = "std::ops::Not::not", default)]
        attacking: bool,
        /// With `attacking`, the entrant attacks this player in particular
        /// ("tapped and attacking that player", CR 508.4): it never chooses
        /// a planeswalker or battle, and enters not attacking when that
        /// player is not a defending player.
        #[serde(skip_serializing_if = "Option::is_none", default)]
        attacking_player: Option<PlayerSelector>,
        #[serde(skip_serializing_if = "Option::is_none")]
        under: Option<EntersUnder>,
        /// Counters the entrant enters with (CR 122.6), all in one entry.
        #[serde(skip_serializing_if = "Vec::is_empty")]
        with_counters: Vec<EntryCounters>,
        /// CR 611.2e: continuous effects that apply to each entrant as it
        /// enters ("They are Food artifacts"), so replacement effects and
        /// entry triggers see the modified permanent. They last
        /// indefinitely, with the entrant's timestamp.
        #[serde(skip_serializing_if = "Vec::is_empty")]
        entry_modifications: Vec<Modification<EffectValue>>,
        #[serde(skip_serializing_if = "Option::is_none")]
        linked: Option<LinkedExile>,
        /// "You may" (CR 608.2d): the resolving player may decline a chosen
        /// object, as `Sacrifice` and `Attach` do.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        optional: bool,
        /// An Aura entering the battlefield enters attached to this player
        /// or permanent ("attached to target opponent", CR 303.4f); when it
        /// cannot legally enchant it, it stays where it is (CR 303.4g).
        #[serde(skip_serializing_if = "Option::is_none")]
        attach_to: Option<AttachHost>,
    },
    /// Tap each permanent `what` names.
    Tap {
        what: ObjectSelector,
    },
    Prepare {
        what: ObjectSelector,
    },
    Unprepare {
        what: ObjectSelector,
    },
    /// Link each card `what` names, in exile, to each permanent `to` names
    /// (CR 607.2a, 702.167b): craft's exiled materials stay linked to the
    /// permanent it returns, for the abilities that read them. They never
    /// return.
    LinkExiled {
        what: ObjectSelector,
        to: ObjectSelector,
    },
    /// Unattach each permanent `what` names from what it is attached to
    /// (CR 701.3d); a permanent attached to nothing is unchanged.
    Unattach {
        what: ObjectSelector,
    },
    /// Set the source Class to level N (CR 717.2a) if it is below N.
    SetClassLevel(u8),
    /// Harness each permanent `what` names (CR 701.64a); one already
    /// harnessed stays so.
    Harness {
        what: ObjectSelector,
    },
    /// Solve each Case `what` names (CR 720.3b); one already solved stays so.
    Solve {
        what: ObjectSelector,
    },
    /// Unlock a locked door of each Room `what` names (CR 709.5e), firing its
    /// unlock triggers. A Room reaches the battlefield with a door unlocked
    /// (CR 709.5a), so a locked Room has one locked door; one with neither
    /// unlocked offers its controller the door to unlock. A fully unlocked Room
    /// stays so.
    UnlockDoor {
        what: ObjectSelector,
        /// CR 709.5e: `Lock` and `LockOrUnlock` change unlocked doors too.
        #[author(default = RoomDoorMode::Unlock)]
        #[serde(default, skip_serializing_if = "RoomDoorMode::is_unlock")]
        mode: RoomDoorMode,
    },
    /// Turn each face-down permanent `what` names face up (CR 701.40g): the
    /// effect, not the special action of CR 702.37e. A face-down instant or
    /// sorcery is revealed and stays face down (CR 701.40g).
    TurnFaceUp {
        what: ObjectSelector,
    },
    /// Suspect each permanent `what` names (CR 701.60a): it gains menace and
    /// can't block; one already suspected stays so.
    Suspect {
        what: ObjectSelector,
    },
    /// Each suspected permanent `what` names is no longer suspected
    /// (CR 701.60a): it loses the menace and "can't block" that came with
    /// the designation and keeps every other source's.
    Unsuspect {
        what: ObjectSelector,
    },
    /// Monstrosity `amount` (CR 701.37a): each non-monstrous permanent `what`
    /// names gets `amount` +1/+1 counters and becomes monstrous; one already
    /// monstrous is unchanged.
    Monstrosity {
        what: ObjectSelector,
        amount: EffectValue,
    },
    /// Phase out each permanent `what` names, with what is attached to it
    /// (CR 702.26); it phases in during its controller's next untap step.
    PhaseOut {
        what: ObjectSelector,
    },
    /// Untap each permanent `what` names.
    Untap {
        what: ObjectSelector,
    },
    /// Remove every counter, or every counter of `kind` ("remove those
    /// bloodline counters"), from each permanent or player (CR 122.1) `from`
    /// names.
    RemoveAllCounters {
        from: ObjectSelector,
        #[serde(skip_serializing_if = "Option::is_none")]
        kind: Option<CounterKind>,
    },
    /// Create a token that's a copy of each object `of` names (CR 707.2,
    /// 111.1): the source (`This`), the target, or every permanent of an
    /// `Each` ("for each creature target player controls, create a token
    /// that's a copy of that creature"), all copied as the instruction
    /// resolves and created simultaneously. The token copies the copiable values: the
    /// definition of the face that's up, including any copy effect already
    /// applied, and never counters, damage, tapped state or non-copy
    /// effects. A copy of a double-faced permanent has both faces and enters
    /// transformed if that permanent is (CR 707.8a). An object that has left
    /// its zone is copied as it last existed there ("a copy of it" after
    /// exiling it). `exceptions` ("except it's not legendary") become part of
    /// the token's own copiable values (CR 707.9b), so a copy of it inherits
    /// them.
    CreateTokenCopy {
        #[author(default = EffectValue::Fixed(1))]
        #[serde(skip_serializing_if = "is_fixed_one")]
        count: EffectValue,
        of: ObjectSelector,
        exceptions: Vec<CopyException<EffectValue>>,
        /// "a tapped token that's a copy".
        #[serde(skip_serializing_if = "std::ops::Not::not", default)]
        tapped: bool,
        /// "a tapped and attacking token that's a copy" (CR 508.4).
        #[serde(skip_serializing_if = "std::ops::Not::not", default)]
        tapped_and_attacking: bool,
    },
    /// Permanents become copies without changing zones (CR 707.4).
    BecomeCopy {
        #[serde(skip_serializing_if = "ObjectSelector::is_this")]
        what: ObjectSelector,
        of: ObjectSelector,
        #[serde(skip_serializing_if = "Vec::is_empty")]
        exceptions: Vec<CopyException<EffectValue>>,
        /// "Except it has this ability": retain the resolving ability as a
        /// copiable value. The stack binds its definition independently.
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        retain_ability: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        duration: Option<EffectDuration>,
    },
    OptionalPayment {
        cost: Box<PaymentCost>,
        /// "Any number of times" (CR 118.12): the controller keeps paying
        /// `cost` until declining or unable; `if_paid` then runs once,
        /// reading the count as `TimesPaid`, and `if_declined` runs if it
        /// was never paid.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        repeat: bool,
        /// "Up to N times": the most payments a repeating mana cost offers.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_times: Option<u8>,
        if_paid: Vec<Effect>,
        if_declined: Vec<Effect>,
    },
    /// Cumulative upkeep's payment (CR 702.24a): sacrifice this unless you
    /// pay `each` for each age counter on it. The age counter is put on by a
    /// preceding instruction.
    CumulativeUpkeep {
        each: ManaCost,
    },
    /// Exchange life totals with the player `with` names (CR 701.12a, 119.5):
    /// the higher total loses and the lower gains the difference, through the
    /// life events. Nothing happens unless both changes can happen (CR
    /// 119.7-119.8). `LifeLostThisWay` is what the controller lost.
    ExchangeLifeTotals {
        with: PlayerSelector,
    },
    /// The selected players' life totals become `amount`: each gains or
    /// loses the difference as one event, and nothing happens to a player
    /// who can't make that change (CR 119.5, 119.7-119.8).
    SetLifeTotal {
        #[author(default = PlayerSelector::You)]
        #[serde(skip_serializing_if = "PlayerSelector::is_you")]
        who: PlayerSelector,
        amount: EffectValue,
    },
    /// Each named player reveals the top card of their library at once
    /// (CR 701.20a), then loses life equal to the mana value of the card the
    /// other revealed (CR 119.3; no card is mana value 0). The revealed cards
    /// are `CardsThisWay`, left in place for a following instruction.
    RevealTopCrossLoseLife {
        players: PlayerSelector,
    },
    /// Each opponent loses `amount` life and you gain that much.
    DrainLife {
        amount: EffectValue,
    },
    /// Each selected player mills `count` cards in one simultaneous batch
    /// (CR 701.17a). Its public arrivals bind `CardsThisWay` (CR 701.17c).
    MillCards {
        #[author(default = PlayerSelector::You)]
        #[serde(skip_serializing_if = "PlayerSelector::is_you")]
        player: PlayerSelector,
        count: EffectValue,
    },
    /// Choose a subset of exact objects from `from`, then run `effects` in
    /// a child scope where `Selected` names them and `Unselected` names the
    /// remaining live objects of `from`. An empty selection runs
    /// `if_declined`; the caller retains its earlier results and suffix.
    /// With `random`, nobody chooses: the engine draws `max` of the eligible
    /// cards uniformly ("discard a card at random", "a random creature card
    /// from among them"; CR 701.9a).
    #[serde(rename = "SelectCards")]
    #[author(rename = "SelectCards")]
    SelectObjects {
        from: ObjectSelector,
        predicate: Box<CardPredicate>,
        #[serde(skip_serializing_if = "Option::is_none")]
        max_mana_value: Option<Box<EffectValue>>,
        /// The chosen cards' mana values sum to at most this (CR 608.2c;
        /// `{X}` counts as 0 off the stack, CR 202.3e).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_total_mana_value: Option<Box<EffectValue>>,
        /// "With mana value equal to X", read once at resolution like
        /// `max_mana_value` and folded into the offered predicate.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        exact_mana_value: Option<Box<EffectValue>>,
        /// "A creature card and/or a land card": when nonempty, each chosen
        /// card fills a distinct slot it matches (a dual-type card fills
        /// either, never both) and `predicate` is unused (CR 608.2c).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        slots: Vec<CardPredicate>,
        /// "For each of those colors, a card of that color" (CR 105.2): one
        /// slot per color among permanents you control, read as the
        /// selection is made, in place of `slots`.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        slot_per_color: bool,
        /// Minimum count, or [`SELECT_EXACTLY_MAX`] for a dynamic exact count.
        min: usize,
        max: EffectValue,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        may: bool,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        distinct_names: bool,
        /// Each pick must have a power the earlier picks lack (CR 208.3).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        distinct_powers: bool,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        random: bool,
        effects: Vec<Effect>,
        if_declined: Vec<Effect>,
    },
    /// A distinct targeting clause at the top level of the placed program,
    /// after mode selection. Its effects refer to the same chosen objects.
    /// Different clauses may choose the same object.
    TargetClause {
        requirement: Box<TargetRequirement>,
        effects: Vec<Effect>,
    },
    /// Internal cursor emitted when clauses are lowered into a frame queue.
    SelectTargetRequirement {
        index: usize,
    },
    /// The player `who` names discards `count` cards, chosen by them.
    Discard {
        #[author(default = PlayerSelector::You)]
        #[serde(skip_serializing_if = "PlayerSelector::is_you")]
        who: PlayerSelector,
        #[author(default = EffectValue::Fixed(1))]
        #[serde(skip_serializing_if = "is_fixed_one")]
        count: EffectValue,
    },
    /// Discard the already chosen cards `what` names, whoever holds them, as
    /// one event. Only cards in a hand can be discarded (CR 701.9a).
    DiscardCards {
        what: ObjectSelector,
    },
    /// Discard the selected hands as one simultaneous event.
    DiscardHand {
        who: PlayerSelector,
    },
    /// Destroy each permanent `what` names (CR 701.8), as one simultaneous
    /// event: leave-the-battlefield abilities look back at the permanents
    /// as they all were before (CR 603.10a).
    Destroy {
        what: ObjectSelector,
        /// "It can't be regenerated": no regeneration shield applies to this
        /// destruction (CR 701.19c). Shield counters still do.
        #[author(default = false)]
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        cant_regenerate: bool,
    },
    /// Airbend (CR 701.65) each permanent `what` names: exile it; its owner
    /// may cast that exact exiled card for {2} rather than its mana cost.
    Airbend {
        what: ObjectSelector,
    },
    /// "After this phase, there is an additional combat phase [in which
    /// only `attackers` can attack]" (CR 500.8).
    AdditionalCombatPhase {
        #[serde(skip_serializing_if = "Option::is_none")]
        attackers: Option<Box<CardPredicate>>,
        /// "...followed by an additional main phase" (Waves of Aggression):
        /// the combat begins after the current main phase.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        followed_by_main: bool,
        /// "After this main phase" with no main phase between the added
        /// combats (Full Throttle); outside a main phase it adds nothing.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        after_main: bool,
    },
    /// Repeat a step (CR 500.9) or add upkeep-only beginning phases (CR 500.10).
    AdditionalStep {
        step: AdditionalStep,
        #[author(default = EffectValue::Fixed(1))]
        #[serde(skip_serializing_if = "is_fixed_one")]
        count: EffectValue,
    },
    /// Ask all players in APNAP order, then run the program for those accepting.
    EachPlayerMay {
        effects: Vec<Effect>,
    },
    /// Plague of Vermin: starting with the controller, each player in turn
    /// may pay any amount of life; bidding ends after every player passes
    /// in a row, then each creates that many `token` creatures at once.
    PayLifeBid {
        token: String,
    },
    ChooseValue {
        #[author(default)]
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        secret: bool,
        #[author(default)]
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        random: bool,
        kind: crate::card::ValueChoiceKind,
        effects: Vec<Effect>,
    },
    /// The permanents `on` names remember the value the enclosing
    /// `ChooseValue` chose, as the chosen value their own abilities refer to
    /// (CR 607.2d).
    RememberChoice {
        on: ObjectSelector,
    },
    /// Reveal the `from` cards; an opponent chooses `count` of them (all of
    /// them when fewer). `effects` run in a child scope where `Selected`
    /// names the opponent's choice and `Unselected` the rest (Extrapolate the
    /// Impossible, Elemental Teachings).
    OpponentChoosesRevealed {
        from: ObjectSelector,
        count: usize,
        effects: Vec<Effect>,
    },
    /// Public voting in turn order from the controller (CR 701.38).
    /// All objects tied for most votes become Selected together.
    Vote {
        candidates: ObjectSelector,
        effects: Vec<Effect>,
    },
    /// "Each player chooses …" (CR 101.4): in turn order from the active
    /// player, or from the resolving player when `starting_with_you`, each
    /// player chooses `min` to `max` (any number when `None`) of the objects
    /// `from` names for the resolving player, only those they control when
    /// `own`, with total power at most `max_total_power`. An `own` choice
    /// from `Zone(Hand)` reads each chooser's hand, and later choosers do not
    /// see earlier picks (CR 101.4a). A player with no
    /// more than `min` eligible objects chooses them all. Then `effects` run
    /// once, in a child scope where `Selected` names every player's choices
    /// and `Unselected` the rest of what they chose from, so the instruction
    /// over them is one event (Destined Confrontation, The Legend of
    /// Yangchen, "each player sacrifices a creature"). `min` and `max` are
    /// read once for the resolving player, or for each chooser just before
    /// they choose when `per_chooser` ("half the creatures they control",
    /// Zodiark, Umbral God).
    EachPlayerChooses {
        from: ObjectSelector,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        own: bool,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        starting_with_you: bool,
        /// Only these players choose ("target player chooses cards from
        /// their hand"); `EachPlayer` is everyone.
        #[serde(skip_serializing_if = "PlayerSelector::is_each_player")]
        chooser: PlayerSelector,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        per_chooser: bool,
        /// "For each player, you choose": the resolving player makes every
        /// choice, still one player's objects at a time.
        #[author(default)]
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        by_you: bool,
        min: EffectValue,
        #[serde(skip_serializing_if = "Option::is_none")]
        max: Option<EffectValue>,
        #[serde(skip_serializing_if = "Option::is_none")]
        max_total_power: Option<i32>,
        /// Keep all ties for the greatest value in each chooser's pool (CR 101.4, 608.2d).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        greatest: Option<GreatestProperty>,
        /// CR 101.4: each chooser makes a separate choice for each listed type.
        /// The same object may satisfy multiple choices.
        #[serde(default, skip_serializing_if = "<[CardType]>::is_empty")]
        card_types: Box<[CardType]>,
        /// CR 101.4, 205.3i: the same, for each listed subtype (Sundering
        /// Titan's basic land types). The same object may satisfy several.
        #[author(default)]
        /// Boxed cold field: keeps `Effect` under its size ceiling.
        #[allow(clippy::box_collection)]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        subtypes: Option<Box<Vec<String>>>,
        effects: Vec<Effect>,
    },
    /// Name a card, then search the target player's graveyard, hand and
    /// library for cards with that name to exile. An absent bound means all.
    NameAndExileFromTargetPlayer {
        player: PlayerSelector,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        count: Option<usize>,
        #[serde(default, skip_serializing_if = "crate::card::NameFilter::is_any")]
        filter: crate::card::NameFilter,
        /// CR 121.1: after the shuffle, the searched player draws a card for
        /// each card exiled from their hand this way (The Stone Brain).
        #[author(default = false)]
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        draw_for_hand_exiled: bool,
    },
    /// The named search continuation after choosing a name.
    ExileNamed {
        name: String,
        player: PlayerSelector,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        count: Option<usize>,
        #[author(default = false)]
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        draw_for_hand_exiled: bool,
    },
    /// Search a player's graveyard, hand and library for all cards sharing
    /// the name of the selected object. A departed target uses its last
    /// known name. An undefined name still searches and shuffles.
    SearchAndExileNamed {
        player: PlayerSelector,
        named: ObjectSelector,
        /// "Any number of cards with that name" (CR 701.23b): the searcher
        /// may stop at any time rather than exiling every match.
        #[author(default = false)]
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        any_number: bool,
        /// After the shuffle, the searched player draws a card for each card
        /// exiled from their hand this way (Deadly Cover-Up).
        #[author(default = false)]
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        draw_for_hand_exiled: bool,
    },
    /// Choose X and optionally pay that much generic mana during resolution.
    /// The paid branch reads X from the frame; `WhenYouDo` retains it.
    OptionalManaPaymentX {
        /// "Pay {1} one to N times": the smallest X offered (default 0).
        #[serde(default, skip_serializing_if = "crate::is_zero")]
        min: u8,
        /// "Pay {1} up to N times": the largest X offered.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max: Option<u8>,
        if_paid: Vec<Effect>,
    },
    /// "You may exile it": the card the triggering creature became in its
    /// graveyard, exiled with this ability's source (CR 607.2a).
    MayExileTriggeringWithSource,
    /// "Choose a [predicate] card exiled with [this]": one mode per such
    /// card, each `HaveAbilitiesOf` it.
    ChooseExiledWithSource {
        predicate: Box<CardPredicate>,
    },
    /// The source permanent has all activated and triggered abilities of
    /// `definition` from now on, until a later choice (CR 613.1f).
    HaveAbilitiesOf {
        definition: crate::card::CardDefId,
    },
    /// "Take an extra turn after this one" (CR 500.7): the resolving
    /// player's, before any extra turn created earlier. `during` is what the
    /// instruction arranges for that turn alone ("during that turn, damage
    /// can't be prevented", "at the beginning of that turn's end step"): it
    /// runs from this source as that turn begins, so its end-of-turn effects
    /// and this-turn delayed triggers belong to that turn and no other.
    TakeExtraTurn {
        /// Who takes the turn ("target player takes an extra turn").
        #[author(default = PlayerSelector::You)]
        #[serde(skip_serializing_if = "PlayerSelector::is_you")]
        who: PlayerSelector,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        during: Vec<Effect>,
    },
    /// "End the turn" (CR 723.1): every object on the stack is exiled,
    /// waiting triggered abilities cease to exist, and the turn skips to its
    /// cleanup step, which proceeds as usual.
    EndTheTurn,
    LoseGame,
    WinGame,
    /// Control the selected player during their next actual turn or combat.
    /// This changes decision authority, never ownership of their resources.
    ControlPlayer {
        player: PlayerSelector,
        duration: PlayerControlDuration,
        /// "That player takes an extra turn after this one" (CR 500.7): the
        /// controlled player's extra turn is queued when the control begins.
        #[author(default = false)]
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        extra_turn_after: bool,
    },
    /// "Transform [what]" (CR 701.27): each selected permanent turns over and
    /// stays the same object (CR 701.27a). Nothing happens to a permanent that
    /// isn't a double-faced card (CR 701.27c). With `may`, the controller is
    /// asked, and only when some selected permanent can transform.
    Transform {
        what: ObjectSelector,
        may: bool,
    },
    /// "It becomes day" / "It becomes night" (CR 732.2).
    SetDayNight(DayNight),
    ExileMeldPair {
        partner: String,
    },
    MeldExiled {
        fronts: [String; 2],
        result: String,
    },
    /// "[player] gains control of [what]" for `duration` (CR 613.1b).
    GainControl {
        player: PlayerSelector,
        what: ObjectSelector,
        duration: EffectDuration,
    },
    /// Exchange control of the two permanents `what` names (CR 701.12b):
    /// each comes under the other's controller indefinitely. Nothing happens
    /// unless both remain and have different controllers (CR 701.12a).
    ExchangeControl {
        what: ObjectSelector,
    },
    /// Grant the resolving player permission to cast — or with `play_lands`,
    /// play — each card `what` names for `until`. `LeaveStack::Exile` exiles the
    /// spell when it leaves the stack (CR 702.34); `spending` relaxes the
    /// mana it takes (CR 609.4b); `condition` must hold for the player
    /// to use it (Flameshape).
    GrantPlay {
        what: ObjectSelector,
        until: PlayDuration,
        terms: Box<PlayTerms>,
        /// "Its owner may play it": each card's owner is permitted instead
        /// of the resolving player (CR 108.3), and "your next turn" is
        /// that owner's.
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        to_owner: bool,
        /// The keyword the permission gives the card: "gains harmonize"
        /// (CR 702.180a).
        #[serde(skip_serializing_if = "Option::is_none")]
        keyword: Option<crate::permission::PlayKeyword>,
    },
    /// Let the designated player look at each face-down exiled card `what`
    /// names (CR 406.3), until it leaves exile (or `until` ends, CR 514.2),
    /// while `condition` holds.
    MayLookAtWhileExiled {
        what: ObjectSelector,
        #[serde(skip_serializing_if = "ExileViewer::is_you")]
        viewer: ExileViewer,
        #[serde(skip_serializing_if = "Option::is_none")]
        condition: Option<Box<Condition>>,
        #[serde(skip_serializing_if = "LookDuration::while_exiled")]
        until: LookDuration,
    },
    /// Append the live objects `what` names to this frame's `remembered`
    /// bindings (deduplicated by exact object), for later exclusion or use.
    Remember {
        what: ObjectSelector,
    },
    /// Record the live objects `what` names as the source permanent's choice,
    /// for its linked abilities (CR 607.2). A departed source records nothing.
    RecordSourceChoice {
        what: ObjectSelector,
    },
    /// A player exiles a matching card; its controller may cast it as linked.
    ExileLinked {
        chooser: LinkedChooser,
        zone: ZoneType,
        predicate: Box<CardPredicate>,
        up_to: bool,
        until: PlayDuration,
        terms: Box<PlayTerms>,
        player: PlayerSelector,
    },
    /// "You may cast ..." while this instruction resolves (CR 608.2g): the
    /// instruction itself permits casting from `window.from` now, ignoring
    /// timing permissions (CR 601.2), under one frozen window.
    MayCast(Box<CastWindow>),
    /// Shuffle your graveyard into your library.
    ShuffleGraveyardIntoLibrary,
    /// The target's owner chooses where in their library it goes: second
    /// from the top or the bottom, or with `top`, the top or the bottom.
    /// Each mode is an [`Effect::Move`] to the chosen [`LibraryEnd`].
    OwnerPutsIntoLibrary {
        /// Declares the implicit targeting clause when no `TargetClause` does.
        #[serde(skip_serializing_if = "Option::is_none")]
        target: Option<Box<TargetSpec>>,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        top: bool,
        /// A further instruction only if a proposed top placement arrives there.
        #[serde(skip_serializing_if = "Vec::is_empty")]
        if_top: Vec<Effect>,
    },
    /// Reveal each object `what` names (CR 701.20): its definition becomes
    /// public, and a later library placement in this resolution keeps that
    /// knowledge ("reveal it, then shuffle and put that card on top"). A
    /// card revealed in its library makes its position public only where
    /// the instruction names it: `LibraryTop`, or `Selected` from a
    /// selection of exactly the top card. A card chosen from several
    /// looked-at cards keeps its offset private. The revealed objects are
    /// bound as `CardsThisWay` ("if a creature card is revealed this way").
    Reveal {
        what: ObjectSelector,
    },
    /// "Reveal cards from the top of your library until you reveal a
    /// [predicate] card" (CR 701.20a), then run `effects` with the matching
    /// card bound as `Selected` and the cards revealed before it as
    /// `Unselected`. The cards stay in the library while revealed, at public
    /// positions; with no match, every card is revealed and `Selected` is
    /// empty. `Effect::reveal_until_to` writes the common "put that card
    /// [there] and the rest on the bottom in a random order".
    RevealUntil {
        predicate: Box<CardPredicate>,
        /// "until you reveal two land cards": that many matches are bound as
        /// `Selected`, or fewer if the library runs out.
        /// X is read once, as the instruction starts (CR 608.2h).
        #[author(default = EffectValue::Fixed(1))]
        #[serde(skip_serializing_if = "is_fixed_one")]
        count: EffectValue,
        effects: Vec<Effect>,
    },
    /// "[Player] exiles cards from the top of their library until they
    /// exile [`until`]": each player `player` names exiles in turn, then
    /// `effects` run. Under [`ExileStop::Card`] the matching card is bound as
    /// `Selected` and the cards exiled before it as `Unselected` (with no
    /// match the whole library is exiled and `Selected` is empty). Under
    /// [`ExileStop::TotalManaValue`] every card exiled this way is `Selected`.
    /// With `linked`, every card exiled stays "exiled with" the source
    /// (CR 607.2a), found later by `CastFrom::ExiledWithSource`.
    ExileUntil {
        player: PlayerSelector,
        until: Box<ExileStop>,
        /// An `ExileStop::Card` match also has at most this mana value (CR
        /// 202.3), read as each card is exiled. A negative value matches
        /// nothing.
        #[serde(skip_serializing_if = "Option::is_none")]
        max_mana_value: Option<Box<EffectValue>>,
        effects: Vec<Effect>,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        linked: bool,
    },
    /// The target player reveals their hand (it becomes public knowledge);
    /// the effect's controller chooses a matching card and that player
    /// discards it. With `optional` ("you may choose"), the controller may
    /// choose none; the discard binds `Condition::Moved` ("if you do").
    RevealHandDiscardChosen {
        player: PlayerSelector,
        predicate: Box<CardPredicate>,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        optional: bool,
    },
    /// "Look at" cards (CR 701.20 distinguishes it from revealing): only the
    /// effect's controller learns them, and nothing is revealed. Cards in
    /// another player's hand become known to the controller as definition
    /// minima; the controller's own cards teach nobody anything.
    LookAt {
        what: ObjectSelector,
    },
    /// "You may [effects]. Do this only once each turn." Offered only while
    /// the exact source has not taken this ability's option this turn; only
    /// accepting spends it. If it is the whole triggered program, accepting
    /// stops further triggers and leaves already stacked options unavailable.
    MayOnceEachTurn {
        effects: Vec<Effect>,
    },
    /// A reflexive trigger (CR 603.12): "When you do, [effects]." It
    /// triggers where it appears, so it only runs if the instruction before
    /// it happened; its targets are chosen as it is put on the stack.
    WhenYouDo {
        /// CR 603.12: trigger once per token of this definition actually
        /// created by the preceding instruction, after replacements.
        #[serde(skip_serializing_if = "Option::is_none")]
        per_created_token: Option<String>,
        /// CR 603.4: checked when the occurrence fires and when it resolves.
        #[serde(skip_serializing_if = "Option::is_none")]
        intervening_if: Option<Box<Condition>>,
        /// A reflexive trigger can capture an instruction result for its own X.
        #[serde(skip_serializing_if = "Option::is_none")]
        x: Option<Box<EffectValue>>,
        #[serde(rename = "effects")]
        program: Program,
    },
    /// "If [condition], [then]; otherwise, [otherwise]", asked as this
    /// instruction resolves (CR 608.2c), of the resolving player and frame.
    If {
        condition: Box<Condition>,
        then: Vec<Effect>,
        #[serde(skip_serializing_if = "Vec::is_empty")]
        otherwise: Vec<Effect>,
    },
    /// Perform `effects` once, then repeat while `condition` holds after
    /// each pass. Each pass is a scope of the resolution sharing its
    /// targets; its results, including what a selection in it moved, are
    /// that pass's own.
    RepeatWhile {
        effects: Vec<Effect>,
        condition: Box<Condition>,
        /// "You may repeat this process" (CR 107.1c, 608.2c): after a pass
        /// that leaves `condition` true, the controller chooses whether to
        /// perform another.
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        optional: bool,
    },
    /// The source deals `amount` damage to each creature, permanent or
    /// player `what` names (a `Target` selector may name a player),
    /// `amount` read as the instruction resolves; the excess dealt to the
    /// last creature is kept for a following "the excess damage". `by`
    /// names another object as the source of the damage (CR 120.2: "it deals
    /// damage equal to its power"), as it is or last existed.
    DealDamage {
        amount: EffectValue,
        what: ObjectSelector,
        #[serde(skip_serializing_if = "Option::is_none")]
        by: Option<ObjectSelector>,
        /// "Excess damage is dealt to that creature's controller instead"
        /// (CR 120.4a): each creature, planeswalker or battle recipient takes
        /// at most its lethal amount (CR 120.10, computed before replacement
        /// and prevention) and the rest goes to its controller in the same
        /// batch.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        excess_to_controller: bool,
        /// This damage cannot be prevented (CR 615.12).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        cant_be_prevented: bool,
    },
    /// Counter each spell or ability `what` names (CR 701.6): a countered
    /// spell goes to its owner's graveyard (or exile); a countered ability
    /// leaves the stack and does nothing (CR 701.6b). A stack ability is no
    /// card object, so it is reached through a chosen target or the
    /// triggering object; the target spec says what may be countered.
    Counter {
        what: ObjectSelector,
        /// "If [a matching] spell is countered this way, exile it instead
        /// of putting it into its owner's graveyard" (CR 614.1a). Read
        /// against the spell on the stack; `None` keeps the graveyard.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        exile_if: Option<Box<CardPredicate>>,
        /// "If that spell is countered this way, put it [into its owner's
        /// hand / on top of its owner's library] instead of into that
        /// player's graveyard" (CR 701.6a, 614.1a). A spell that is not
        /// countered stays on the stack.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to: Option<CounterDestination>,
    },
    /// The selected players draw in APNAP order (CR 121.2c).
    DrawCards {
        #[author(default = PlayerSelector::You)]
        #[serde(skip_serializing_if = "PlayerSelector::is_you")]
        who: PlayerSelector,
        count: EffectValue,
    },
    /// Each creature connives once (CR 701.50): draw count, discard count,
    /// then put a +1/+1 counter on it per nonland discarded this way.
    /// Replacements see one event per creature (CR 614.1a). A creature off the
    /// battlefield still connives for its last controller (CR 701.50b).
    Connive {
        what: ObjectSelector,
        #[author(default = EffectValue::Fixed(1))]
        #[serde(skip_serializing_if = "is_fixed_one")]
        count: EffectValue,
    },
    /// The selected permanent explores (CR 701.44a): its controller reveals
    /// the top card of their library, puts it into their hand if it is a land
    /// card, and otherwise puts a +1/+1 counter on the permanent and may put
    /// the card into their graveyard. An empty library still earns the
    /// counter (CR 701.44b); a permanent that has left the battlefield gets
    /// none (CR 701.44c).
    Explore {
        what: ObjectSelector,
    },
    /// The selected players lose `amount` life (not damage, CR 119.3).
    LoseLife {
        player: PlayerSelector,
        amount: EffectValue,
    },
    /// Create the emblem with these catalog abilities in your command zone.
    CreateEmblem {
        #[serde(rename = "emblem_key")]
        key: String,
    },
    /// CR 702.174b, 702.174d: the promised opponent receives the gift, and
    /// the giver (the resolving controller) gave a gift once, whatever
    /// replaces or prevents the reward itself.
    GiveGift {
        to: PlayerSelector,
        gift: GiftKind,
    },
    /// Investigate (CR 701.16a). The definition identifies the Clue token.
    Investigate {
        #[serde(rename = "token_name")]
        token: String,
    },
    /// Create `count` tokens from the token definition keyed `token`
    /// (`token.<name>`), under the resolving player's control, `count` read
    /// as the instruction resolves. Serialized as `token_name`, the learning
    /// schema's field for the created token's definition reference.
    CreateToken {
        #[serde(rename = "token_name")]
        token: String,
        count: EffectValue,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        tapped_and_attacking: bool,
        /// "create a tapped [token]": enters tapped, not attacking.
        #[serde(skip_serializing_if = "std::ops::Not::not", default)]
        tapped: bool,
        /// "an X/X [token]": base power and toughness the creating effect
        /// defines, read as it resolves. They replace the definition's and are
        /// part of the token's copiable values (CR 111.3, 707.2).
        #[serde(skip_serializing_if = "Option::is_none", default)]
        base_pt: Option<Box<(EffectValue, EffectValue)>>,
        /// "Create a [Role] token attached to [what]" (CR 303.7): the Aura
        /// token enters attached, and isn't created when it can't legally
        /// enchant that object or player (CR 303.4g).
        #[serde(skip_serializing_if = "Option::is_none", default)]
        attach_to: Option<AttachHost>,
        /// "create a [token] that's attacking" (CR 508.4): enters attacking,
        /// untapped unless `tapped` is also set; its controller chooses the
        /// defender and it triggers no "whenever attacks" abilities.
        #[serde(skip_serializing_if = "std::ops::Not::not", default)]
        attacking: bool,
        /// "create a [token] that's blocking [that creature]" (CR 509.3g):
        /// enters blocking the named attacker; still created, not blocking,
        /// when that creature is no longer attacking.
        #[serde(skip_serializing_if = "Option::is_none", default)]
        blocking: Option<ObjectSelector>,
    },
    /// "[what] endures N" (CR 701.63a): its controller puts N +1/+1
    /// counters on it, or else creates an N/N white Spirit `token`. N is read
    /// once. Enduring 0 does nothing (CR 701.63b). A permanent that can't
    /// get the counters, including one that has left, leaves only the token.
    Endure {
        what: ObjectSelector,
        count: EffectValue,
        #[serde(rename = "token_name")]
        token: String,
    },
    /// Fabricate N (CR 702.123a): put N +1/+1 counters on the source
    /// or create N Servo artifact creature tokens.
    Fabricate {
        count: EffectValue,
        #[serde(rename = "token_name")]
        token: String,
    },
    /// "Incubate N" (CR 701.53a): create an Incubator token (CR 111.10i)
    /// that enters with N +1/+1 counters, N read once as the instruction
    /// resolves. Incubate 0 creates it with no counters.
    Incubate {
        count: EffectValue,
        #[serde(rename = "token_name")]
        token: String,
    },
    /// "Amass [subtype] N" (CR 701.47): if the resolving player controls no
    /// Army creature, they create the `token` Army first; they then choose an
    /// Army creature they control, put N +1/+1 counters on it, and it becomes
    /// a [subtype] in addition to its other types. N is read once, as the
    /// instruction begins. The chosen Army is the scope's
    /// `ObjectSelector::Amassed`, nothing if no Army exists.
    Amass {
        subtype: String,
        #[serde(rename = "token_name")]
        token: String,
        count: EffectValue,
    },
    /// Attach `attachment` (the source unless stated) to the object `what`
    /// names (CR 701.3). A resolving Aura spell attaching itself instead
    /// enters attached to it (CR 303.4f).
    Attach {
        #[serde(
            default = "ObjectSelector::this",
            skip_serializing_if = "ObjectSelector::is_this"
        )]
        attachment: ObjectSelector,
        #[author(default = ObjectSelector::This)]
        #[serde(
            default = "ObjectSelector::this",
            skip_serializing_if = "ObjectSelector::is_this"
        )]
        what: ObjectSelector,
        /// "You may attach": a `Chosen` attachment may be declined.
        #[serde(skip_serializing_if = "std::ops::Not::not", default)]
        optional: bool,
        /// "Attach this Aura to [player]" without targeting (CR 303.4d):
        /// the source Aura moves to the player if it can enchant them,
        /// ignoring hexproof, instead of attaching to `what`. Attaching to
        /// the player it already enchants does nothing (CR 701.3b).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to_player: Option<PlayerSelector>,
    },
    /// "Distribute `count` [kind] counters among any number of tapped
    /// creatures your opponents control": the controller places them one
    /// at a time, choosing among the eligible creatures at each placement.
    DistributeCountersToTappedOpponentCreatures {
        kind: CounterKind,
        count: usize,
    },
    /// Run effects with the selected player as "you", as in "Its controller
    /// may search their library". Each selected player runs the effects in
    /// selector order, then the original "you" is restored.
    ForPlayer {
        player: PlayerSelector,
        effects: Vec<Effect>,
    },
    /// "For each color, ..." (CR 105.1, 608.2c): the instructions once per
    /// color in WUBRG order, each reading that color as the chosen one. What
    /// counters were put on accumulates across the colors.
    ForEachColor {
        effects: Vec<Effect>,
    },
    // compatibility: remove in 0.5.0 (engine)
    /// Retained for v61 color-loop projections.
    #[author(runtime)]
    BindColor {
        color: Option<Color>,
        iterating: bool,
    },
    // compatibility: remove in 0.5.0 (engine)
    /// Retained for v61 player-block projections.
    #[author(runtime)]
    RestoreController(PlayerId),
    /// Create a delayed triggered ability (CR 603.7): when `event` occurs,
    /// `effects` trigger from this spell or ability's source. Their targets
    /// are chosen as the delayed ability is put on the stack.
    CreateDelayedTrigger {
        /// Checked when the watcher would trigger and again on resolution
        /// (CR 603.4); a false check at trigger time leaves a `Once`
        /// watcher waiting.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        intervening_if: Option<Box<Condition>>,
        event: DelayedEvent,
        frequency: DelayedFrequency,
        expiry: DelayedExpiry,
        /// Resolve this selector now, not when the delayed ability resolves.
        /// Its exact objects become `ObjectSelector::Remembered` there.
        #[serde(skip_serializing_if = "Option::is_none")]
        remember: Option<ObjectSelector>,
        /// A value read now that the delayed ability uses as its X ("for
        /// each creature returned to your hand this way", CR 603.7c).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        x: Option<Box<EffectValue>>,
        #[serde(rename = "effects")]
        program: Program,
    },
    /// Paradigm (CR 702.192a): if this is the first spell with its name you
    /// have resolved this game, at the beginning of each of your first main
    /// phases you may cast a copy of it from exile without paying its mana
    /// cost. The spell's program exiles it in the next instruction.
    Paradigm,
    /// The selected players (default you) gain `amount` life (CR 119.3),
    /// read as the instruction resolves.
    GainLife {
        #[author(default = PlayerSelector::You)]
        #[serde(skip_serializing_if = "PlayerSelector::is_you")]
        who: PlayerSelector,
        amount: EffectValue,
    },
    /// CR 726.3
    BecomeMonarch {
        #[author(default = PlayerSelector::You)]
        #[serde(skip_serializing_if = "PlayerSelector::is_you")]
        player: PlayerSelector,
    },
    /// Change a player's speed (CR 702.179b-c): an increase gives a player
    /// with no speed `delta`, capped at 4; a decrease stops at `floor` and
    /// does nothing to a player already at or below it.
    ChangeSpeed {
        player: PlayerSelector,
        delta: i8,
        floor: u8,
    },
    /// CR 701.49a: venture into the dungeon. The controller moves their marker
    /// to the entry room of a dungeon they choose, or down an arrow from the
    /// room it is on.
    VentureIntoTheDungeon,
    /// CR 701.49b-c: put the venture marker on `room` of `dungeon`, then the
    /// room's ability triggers (CR 309.4). Produced by venturing as the option
    /// the player picks.
    #[author(runtime)]
    EnterRoom {
        dungeon: crate::dungeon::DungeonId,
        room: u8,
    },
    /// Evaluate the count once, then perform the instruction that many times.
    Repeat {
        count: EffectValue,
        #[author(rename = "then")]
        effect: Box<Effect>,
    },
    /// Execute the inner effect only if this is the `n`th time this
    /// ability has resolved this turn ("if this is the second time this
    /// ability has resolved this turn, ...").
    OnNthResolutionThisTurn {
        n: u32,
        #[author(rename = "then")]
        effect: Box<Effect>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        otherwise: Vec<Effect>,
    },
    /// Scry `count` (CR 701.22), with arbitrary top and bottom ordering.
    Scry {
        #[serde(serialize_with = "serialize_fixed_as_count")]
        count: EffectValue,
    },
    ManifestDread,
    /// Discover `value` (CR 701.57a): exile cards from the top of the library
    /// until a nonland card with mana value `value` or less is exiled, cast it
    /// without paying its mana cost or put it into hand, then put the rest on
    /// the bottom in a random order. Completes with `GameEvent::Discovered`
    /// (CR 701.57b) even when parts were impossible.
    Discover {
        #[serde(serialize_with = "serialize_fixed_as_count")]
        value: EffectValue,
    },
    /// Put the top card of the controller's library onto the battlefield
    /// face down as a 2/2 creature with ward {2} (CR 701.58a). The permanent
    /// is `Moved` for what follows.
    Cloak,
    /// The controller privately splits their library prefix, or reveals it
    /// for an opponent to split. The other player chooses a pile for the
    /// controller's hand. The rest go to the controller's graveyard.
    ///
    /// With `permanents_of`, the controller instead separates all permanents
    /// that player controls into two piles and that player sacrifices every
    /// permanent in the pile of their choice (CR 700.3).
    SeparatePiles {
        look: usize,
        #[serde(default, skip_serializing_if = "crate::is_zero")]
        public: bool,
        /// The controller separates the revealed cards (CR 700.3) and an
        /// opponent chooses the pile, rather than the other way around.
        #[serde(default, skip_serializing_if = "crate::is_zero")]
        controller_splits: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        permanents_of: Option<PlayerSelector>,
    },
    /// Exile the top `per_pile` cards of the controller's library face down
    /// as a pile, then another `per_pile` as a second pile (CR 406.3, 608.2c:
    /// two sequential exile batches, each looked at by the controller). The
    /// controller turns one pile face up, then an opponent chooses a pile for
    /// the controller's hand (CR 700.3); the other goes to their graveyard.
    ///
    /// Resolution runs the verb once per batch and once more for the pile
    /// choice, carrying the settled piles in the scope's `exile_piles`.
    ExileFaceDownPiles {
        per_pile: usize,
    },
    /// Surveil `count` (CR 701.25): look at the top cards and put any
    /// number of them into the graveyard, then order the kept cards on top.
    Surveil {
        #[serde(serialize_with = "serialize_fixed_as_count")]
        count: EffectValue,
    },
    /// "Choose a source of damage" (CR 609.7a), which does not target.
    /// `effects` run with the choice as `Selected`.
    ChooseDamageSource {
        effects: Vec<Effect>,
    },
    /// Choose any subset of permanents and players with counters (CR 701.34).
    Proliferate,
    /// Put another counter of each existing kind on each permanent or player
    /// `what` names (CR 122.1). Does not announce `KeywordAction::Proliferate`
    /// (CR 701.34).
    AddCounterOfEachKind {
        what: ObjectSelector,
    },
    /// The controller flips `count` coins as one instruction (CR 705.1,
    /// 705.3), each one fair draw from the game's random source. A following
    /// `EffectValue::CoinsHeads` counts the heads. Calling a flip is
    /// symmetric, so `Condition::WonFlip` reads heads as the won flip
    /// (CR 705.2).
    FlipCoins {
        count: u8,
    },
    /// The controller rolls a `sides`-sided die (CR 706.2), a fair draw from
    /// the game's random source. A following `EffectValue::DieResult` reads
    /// the result.
    RollDie {
        sides: u8,
    },
    /// Reveal the top card and bind it as a card revealed this way.
    RevealLibraryTop,
    /// Put the top `count` cards of the controller's library into their
    /// hand (not a draw — no draw triggers).
    PutTopCardsInHand {
        count: usize,
    },
    /// Copy the spell or ability the trigger names (its context): "copy it",
    /// "copy that ability" (CR 707.10). The copy may get new targets.
    CopyTriggeringObject,
    /// Copy a spell, or a targeted ability, with its announced choices
    /// (CR 707.10). Prescribed copy targets apply to spells only.
    CopySpell {
        what: ObjectSelector,
        #[serde(skip_serializing_if = "Vec::is_empty")]
        exceptions: Vec<CopyException<EffectValue>>,
        targets: CopyTargets,
    },
    /// "Change the target of target spell or ability with a single target"
    /// (CR 115.7): to another legal target, if there is one. `what` is a
    /// `Target` spec or the `Triggering` spell ("you may choose new targets
    /// for that spell").
    ChangeTarget {
        what: ObjectSelector,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        may_keep: bool,
    },
    /// Learn, without a sideboard (1v1 constructed): "You may discard a
    /// card. If you do, draw a card."
    Learn,
    /// The resolving player picks one option as the instruction is followed
    /// (CR 608.2d) or as a mana ability resolves (CR 605.3b). These are not
    /// CR 700.2 modes, which live on [`Program::Modes`].
    ChooseOne {
        options: Vec<Vec<Effect>>,
    },
    /// "Counter [the spell or ability] unless its controller pays [cost]."
    /// `what` names the one spell or ability acted on: a `Target` spec
    /// (It'll Quench Ya!, whose target requirement is inferred from it) or
    /// `Triggering` (ward). An empty or multi-object selection does nothing.
    /// An {X} in `cost` is the value announced for X (CR 107.3a), or `x`
    /// read as the instruction resolves ("{1} for each card in your
    /// graveyard", after any earlier instruction of the spell; CR 608.2h).
    CounterUnlessPays {
        what: ObjectSelector,
        cost: Box<PaymentCost>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        x: Option<Box<EffectValue>>,
        /// "If that spell is countered this way, exile it instead of
        /// putting it into its owner's graveyard." (Syncopate)
        #[serde(default, skip_serializing_if = "Option::is_none")]
        exile_if: Option<Box<CardPredicate>>,
        /// "If they do, ...": run by the resolving spell's controller once
        /// the cost is paid (CR 608.2c, 118.12).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        if_paid: Vec<Effect>,
    },
    /// Earthbend N: each land `what` names becomes a 0/0
    /// creature with haste that's still a land; put `count` +1/+1 counters
    /// on it. A delayed trigger returns it to the battlefield tapped when
    /// it dies or is exiled.
    Earthbend {
        count: EffectValue,
        what: ObjectSelector,
    },
    /// Add `mana` to the resolving player's pool `amount` times, `amount`
    /// read at resolution (firebending X). `until_end_of_combat` routes it
    /// to the combat pool (firebending — persists across combat steps,
    /// empties at end of combat).
    AddMana {
        mana: Mana,
        #[author(default = EffectValue::Fixed(1))]
        #[serde(skip_serializing_if = "is_fixed_one")]
        amount: EffectValue,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        until_end_of_combat: bool,
    },
    /// "Add X mana of any one color", X read as the mana ability resolves.
    AddOneColorManaValue {
        amount: EffectValue,
        /// Use the color chosen on entry; otherwise its controller picks the color now.
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        chosen_color: bool,
        /// CR 106.6 spending restriction. ChosenSubtype binds to the source's entry choice.
        #[serde(skip_serializing_if = "Option::is_none")]
        restriction: Option<crate::mana::ManaRestriction>,
        /// Additional effect when this mana is spent (CR 106.6).
        #[serde(skip_serializing_if = "Option::is_none")]
        spend_effect: Option<crate::mana::SpendEffect>,
        /// CR 106.4: "you don't lose this mana as steps and phases end".
        #[author(default)]
        #[serde(default, skip_serializing_if = "crate::mana::ManaExpiry::is_step")]
        expiry: crate::mana::ManaExpiry,
    },

    /// "Add X mana in any combination of [colors]" (CR 106.1, 605.1a), X
    /// read as the mana ability resolves. The controller chooses how many of
    /// each listed color, totalling X.
    AddManaCombination {
        amount: EffectValue,
        colors: crate::mana::Colors,
        /// A fixed spend restriction on the mana (CR 106.6).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        restriction: Option<crate::mana::ManaRestriction>,
    },

    /// `first` fights `second` (CR 701.14); records the excess damage dealt to
    /// `second`. Neither deals damage if either is absent or not a creature.
    Fight {
        first: ObjectSelector,
        second: ObjectSelector,
    },
    /// Note the types of mana spent to pay this ability's activation cost on
    /// its source, replacing any earlier note (CR 607.2a, 106.1b). Nothing
    /// happens once the source has left the battlefield (CR 400.7).
    NoteManaTypeSpent,
    /// Shuffle the resolving player's library (CR 701.24).
    ShuffleLibrary,
    /// "Then shuffle and put that card on top": shuffle the resolving
    /// player's library except `what`, then put `what` at `end` (CR 701.24b).
    /// One instruction, so no continuous effect sees the shuffled
    /// remainder's top before the placement.
    ShuffleAndPlace {
        what: ObjectSelector,
        end: LibraryEnd,
    },
    /// The named player shuffles these objects into their library even when
    /// specific objects are missing or the selected set is empty (CR 701.24c–d).
    ShuffleIntoLibrary {
        player: PlayerSelector,
        what: ObjectSelector,
        /// "Shuffle them into their owners' libraries": each owner of a
        /// selected object shuffles, in APNAP order, and nobody does when
        /// nothing is selected (CR 701.24c, 101.4).
        #[author(default = false)]
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        into_owners_libraries: bool,
    },
    /// "Remove [count] counters from [from]", or with `optional` "up to
    /// [count]". `count` is read once as the instruction begins. With
    /// `chosen` unset the controller picks a present kind on the one
    /// permanent, or stops when `optional`; with it set, one counter of that
    /// kind is removed from each permanent `from` names ("a lore counter from
    /// each of any number of Sagas") and, for one permanent, the choice
    /// repeats for the remaining `count - 1`. Removal ends early once the
    /// permanent has no counters. The scope's total actual removals are
    /// `EffectValue::CountersRemovedThisWay`.
    RemoveCounters {
        from: ObjectSelector,
        count: EffectValue,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        optional: bool,
        chosen: Option<CounterKind>,
    },
    /// Run the inner effects once per chosen target, with that target as
    /// the primary target (Fancy Footwork: "untap one or two target
    /// creatures; they each get +2/+2"). Children may suspend.
    ForEachTarget {
        effects: Vec<Effect>,
    },
    /// The inner instructions happen at once, as one event (CR 608.2c:
    /// Drakuseth "deals 4 damage to any target and 3 damage to each of up
    /// to two other targets"). Each inner instruction proposes its events
    /// without a decision, and all share an event binding.
    Simultaneously {
        effects: Vec<Effect>,
    },
    /// Perform `effects` one after another as a single instruction (CR 608.2c),
    /// so a `Repeat` body can hold more than one step.
    Sequence {
        effects: Vec<Effect>,
    },
    /// Add one mana of each color among matching permanents the controller
    /// controls, using their current colors (CR 105.2, 613.1e).
    ///
    /// With `of`, one mana of each type that source names instead (CR 105.2,
    /// 607.2a, 702.167b): Sunbird Effigy adds one mana of each color among
    /// the cards exiled with it; colorless adds nothing.
    AddManaPerColor {
        // compatibility: remove in 0.5.0 (fold predicate into of: ManaTypeSource)
        predicate: Box<CardPredicate>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        of: Option<ManaTypeSource>,
    },
    /// Add one mana whose type is read from permanents as the mana is
    /// produced (CR 106.1b, 605.3b): Meteor Crater, Reflecting Pool. No
    /// readable type adds nothing (CR 106.5).
    AddManaOfType {
        of: ManaTypeSource,
    },
    /// Grant `amount` additional entry counters of `kind` to the resolving
    /// permanent spell(s) `spell` names (e.g., Wildgrowth Archaic). Non-copiable
    /// (CR 707.10) and dropped if the spell leaves the stack (CR 400.7).
    AddSpellEntryCounters {
        spell: ObjectSelector,
        kind: CounterKind,
        amount: EffectValue,
    },
    /// Move `count` `kind` counters from `from` onto `to` (CR 122.5, 609.3).
    /// With `kind` unset the controller picks a kind on `from` as the effect
    /// resolves (CR 608.2d). Moving removes up to the available count from `from` and puts that many
    /// onto `to`; if either permanent is absent or both are the same object,
    /// nothing happens.
    MoveCounters {
        from: ObjectSelector,
        to: ObjectSelector,
        kind: Option<CounterKind>,
        count: EffectValue,
    },
    /// "Choose a counter on [what]. Put another counter of that kind on it"
    /// (CR 122.1, 608.2d): the controller picks among the kinds `what` has,
    /// no choice when it has one, and nothing happens when it has none.
    AddAnotherCounter {
        what: ObjectSelector,
        #[serde(skip_serializing_if = "Option::is_none")]
        kind: Option<CounterKind>,
    },
    /// The resolving player may perform these instructions.
    May {
        effects: Vec<Effect>,
    },
    /// CR 702.170c–d: each exiled card becomes plotted.
    BecomePlotted {
        what: ObjectSelector,
    },
    /// Open and reveal a sealed booster, then choose one card for hand.
    OpenSealedPack,
    /// Wizards MB2 rulings: create each named card (CR 108.2) as a real card
    /// owned by the resolving player and put it into their library.
    Conjure {
        cards: Vec<String>,
        #[author(default = ZoneType::Library)]
        #[serde(default, skip_serializing_if = "is_library_zone")]
        zone: ZoneType,
    },
    /// CR 701.54. Advance the emblem, then choose a bearer if possible.
    RingTemptsYou,
    #[author(runtime)]
    ChooseRingBearer {
        what: ObjectSelector,
    },
    /// CR 702.154a: the source attacker taps the chosen creature as its
    /// enlist cost. Only an enlist choice (`Decision::ChooseObject`) carries it.
    #[author(runtime)]
    Enlist,
}

/// When "exile cards from the top of your library until ..." stops (CR 701.13a).
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    crate::walk::Walk,
)]
pub enum ExileStop {
    /// "Until you exile a [predicate] card."
    Card(CardPredicate),
    /// "Until you exile cards with total mana value N or greater" (CR 202.3).
    TotalManaValue(u32),
}

/// The event a delayed triggered ability created by
/// [`Effect::CreateDelayedTrigger`] waits for (CR 603.7).
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    crate::walk::Walk,
)]
pub enum DelayedEvent {
    /// Watch each captured object's death during that exact battlefield stint.
    Dies,
    /// [`Self::Dies`], matched only if the object's last controller is this
    /// actor, relative to the watcher's controller ("when it dies under your
    /// control", CR 603.7).
    DiesUnderControl(Actor),
    /// A [`TriggerCondition`] matched only during the controller's next turn
    /// ("at the beginning of the end step on your next turn", CR 603.7): the
    /// current turn doesn't count, and a next turn without the event ends the
    /// wait.
    OnYourNextTurn(Box<TriggerCondition>),
    /// A [`TriggerCondition`] matched only during the very next turn, whoever
    /// takes it ("at the beginning of the next turn's upkeep", CR 603.7): the
    /// current turn doesn't count, and a next turn without the event ends the
    /// wait.
    OnNextTurn(Box<TriggerCondition>),
    /// Any ordinary [`TriggerCondition`], matched by the shared trigger matcher.
    /// The event supplies context, separate from captured subjects.
    Whenever(Box<TriggerCondition>),
}

/// Printed timing and predicate shared by authored and waiting triggers.
/// Scene programs use the same enum and variant names as the owned rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename = "DelayedEvent")]
pub enum DelayedEventRef<'a> {
    Dies,
    DiesUnderControl(Actor),
    OnYourNextTurn(&'a TriggerCondition),
    OnNextTurn(&'a TriggerCondition),
    Whenever(&'a TriggerCondition),
}

impl DelayedEvent {
    pub fn as_ref(&self) -> DelayedEventRef<'_> {
        match self {
            Self::Dies => DelayedEventRef::Dies,
            Self::DiesUnderControl(actor) => DelayedEventRef::DiesUnderControl(*actor),
            Self::OnYourNextTurn(condition) => DelayedEventRef::OnYourNextTurn(condition),
            Self::OnNextTurn(condition) => DelayedEventRef::OnNextTurn(condition),
            Self::Whenever(condition) => DelayedEventRef::Whenever(condition),
        }
    }
}

/// Whether a matching event consumes the watcher, independently of resolution.
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    crate::walk::Walk,
)]
pub enum DelayedFrequency {
    Once,
    EachMatch,
}

/// When to stop waiting. Expiry never removes an already-created occurrence.
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    crate::walk::Walk,
)]
pub enum DelayedExpiry {
    ThisTurn,
    /// "Until your next turn": ends as the watcher's controller's next turn
    /// begins (CR 502.1).
    UntilYourNextTurn,
    /// No stated expiry; exact-object watchers still retire when that object leaves.
    Never,
    /// "Until the end of your next turn": becomes `ThisTurn` as the
    /// controller's next turn begins (CR 603.7b, 514.2).
    UntilEndOfYourNextTurn,
}

impl Modification<EffectValue> {
    /// Fixed base power and/or toughness (layer 7b).
    pub fn base_pt(power: Option<i32>, toughness: Option<i32>) -> Self {
        Modification::SetBasePt {
            power: power.map(EffectValue::Fixed),
            toughness: toughness.map(EffectValue::Fixed),
        }
    }
}

/// The target spec of [`BoundController::TargetPlayer`].
static TARGET_PLAYER: LazyLock<TargetSpec> = LazyLock::new(TargetSpec::player);

/// Which kind of ability on the stack a target names (CR 113.3b-c).
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    Hash,
    serde::Serialize,
    serde::Deserialize,
    crate::walk::Walk,
)]
pub enum StackAbilityKind {
    Activated,
    Triggered,
}

/// The characteristics and zone of a card object, independent of targeting.
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Debug,
    Default,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    crate::walk::Walk,
)]
#[serde(default)]
#[author(default)]
pub struct ObjectClause {
    #[serde(skip_serializing_if = "ZoneSet::is_empty")]
    pub zones: ZoneSet,
    /// Owner and controller relative to the reader's "you".
    #[serde(skip_serializing_if = "Whose::is_any")]
    pub whose: Whose,
    /// Exclude spells cast from their owner's hand.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub not_cast_from_owners_hand: bool,
    #[serde(skip_serializing_if = "CardPredicate::is_default")]
    #[author(flatten)]
    pub predicate: CardPredicate,
    /// Flat alternatives whose conditions differ by object.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[author(rename = "any_clause_of")]
    pub any_of: Vec<Self>,
}

impl ObjectClause {
    pub fn new(zones: ZoneSet, predicate: CardPredicate) -> Self {
        Self {
            zones,
            predicate,
            ..Self::default()
        }
    }

    pub fn permanent(predicate: CardPredicate) -> Self {
        Self::new(ZoneSet::single(ZoneType::Battlefield), predicate)
    }

    pub fn permanent_you_control(predicate: CardPredicate) -> Self {
        Self {
            whose: Whose::controlled_by(Actor::You),
            ..Self::permanent(predicate)
        }
    }

    pub fn permanent_opponent_controls(predicate: CardPredicate) -> Self {
        Self {
            whose: Whose::controlled_by(Actor::Opponent),
            ..Self::permanent(predicate)
        }
    }

    pub fn creature() -> Self {
        Self::permanent(CardPredicate::creature())
    }

    pub fn creature_you_control() -> Self {
        Self::permanent_you_control(CardPredicate::creature())
    }

    pub fn creature_opponent_controls() -> Self {
        Self::permanent_opponent_controls(CardPredicate::creature())
    }

    pub fn graveyard_card_by(owner: Actor, predicate: CardPredicate) -> Self {
        Self {
            whose: Whose::owned_by(owner),
            ..Self::new(ZoneSet::single(ZoneType::Graveyard), predicate)
        }
    }

    pub fn graveyard_card_you_own(predicate: CardPredicate) -> Self {
        Self::graveyard_card_by(Actor::You, predicate)
    }

    pub fn spell_matching(predicate: CardPredicate) -> Self {
        Self::new(ZoneSet::single(ZoneType::Stack), predicate)
    }

    pub fn any_of(branches: Vec<Self>) -> Self {
        assert!(
            branches.iter().all(|branch| branch.any_of.is_empty()),
            "object alternatives must be flat"
        );
        Self {
            any_of: branches,
            ..Self::default()
        }
    }

    pub fn branches(&self) -> impl Iterator<Item = &Self> {
        std::iter::once(self).chain(&self.any_of)
    }

    pub fn is_empty(&self) -> bool {
        self.branches().all(|branch| branch.zones.is_empty())
    }

    pub fn only_battlefield(&self) -> bool {
        self.branches().all(|branch| {
            branch.zones.is_empty() || branch.zones == ZoneSet::single(ZoneType::Battlefield)
        })
    }

    /// Zone admission for this branch alone, ignoring its alternatives.
    pub fn branch_admits_zone(&self, zone: ZoneType) -> bool {
        self.zones.contains(zone)
            && (matches!(zone, ZoneType::Battlefield | ZoneType::Stack)
                || self.whose.controlled_by.is_any())
    }

    pub fn branches_in(&self, zone: ZoneType) -> impl Iterator<Item = &Self> {
        self.branches()
            .filter(move |branch| branch.branch_admits_zone(zone))
    }

    pub fn accepts_zone(&self, zone: ZoneType) -> bool {
        self.branches_in(zone).next().is_some()
    }

    pub fn battlefield_seats(&self, you: PlayerId) -> impl Iterator<Item = PlayerId> + '_ {
        [PlayerId(0), PlayerId(1)].into_iter().filter(move |&seat| {
            self.branches_in(ZoneType::Battlefield)
                .any(|branch| branch.whose.controlled_by.includes(you, seat))
        })
    }

    pub fn permanent_predicates(
        &self,
        you: PlayerId,
        controller: PlayerId,
        owner: PlayerId,
    ) -> impl Iterator<Item = &CardPredicate> {
        self.branches_in(ZoneType::Battlefield)
            .filter(move |branch| branch.whose.matches(you, controller, || Some(owner)))
            .map(|branch| &branch.predicate)
    }

    pub fn public_zone_seats(
        &self,
        you: PlayerId,
    ) -> impl Iterator<Item = (ZoneType, PlayerId)> + '_ {
        [ZoneType::Graveyard, ZoneType::Exile]
            .into_iter()
            .flat_map(move |zone| {
                [PlayerId(0), PlayerId(1)]
                    .into_iter()
                    .filter(move |&owner| self.zone_predicates(zone, you, owner).next().is_some())
                    .map(move |owner| (zone, owner))
            })
    }

    pub fn zone_predicates(
        &self,
        zone: ZoneType,
        you: PlayerId,
        owner: PlayerId,
    ) -> impl Iterator<Item = &CardPredicate> {
        self.branches()
            .filter(move |branch| {
                branch.zones.contains(zone)
                    && branch.whose.controlled_by.is_any()
                    && branch.whose.matches_owner(you, || Some(owner))
            })
            .map(|branch| &branch.predicate)
    }

    pub const BATCH_ZONES: [ZoneType; 4] = [
        ZoneType::Battlefield,
        ZoneType::Graveyard,
        ZoneType::Exile,
        ZoneType::Stack,
    ];

    /// Zones an entering card may copy from: the battlefield and graveyards.
    pub fn only_entry_copy_zones(&self) -> bool {
        self.branches().all(|branch| {
            branch
                .zones
                .iter()
                .all(|zone| matches!(zone, ZoneType::Battlefield | ZoneType::Graveyard))
        })
    }

    pub fn only_batch_zones(&self) -> bool {
        self.branches().all(|branch| {
            branch
                .zones
                .iter()
                .all(|zone| Self::BATCH_ZONES.contains(&zone))
        })
    }

    pub fn sole_battlefield_predicate(&self, whose: Whose) -> Option<&CardPredicate> {
        (self.zones == ZoneSet::single(ZoneType::Battlefield)
            && self.any_of.is_empty()
            && self.whose == whose)
            .then_some(&self.predicate)
    }

    pub fn sole_zone_owner_predicate(&self, zone: ZoneType) -> Option<(Actor, &CardPredicate)> {
        (self.zones == ZoneSet::single(zone)
            && self.any_of.is_empty()
            && self.whose.controlled_by.is_any())
        .then_some((self.whose.owned_by, &self.predicate))
    }

    pub fn spell_predicates(
        &self,
        you: PlayerId,
        controller: PlayerId,
        owner: PlayerId,
        cast_from_owners_hand: Option<bool>,
    ) -> impl Iterator<Item = &CardPredicate> {
        self.branches_in(ZoneType::Stack)
            .filter(move |branch| {
                branch.whose.matches(you, controller, || Some(owner))
                    && !(branch.not_cast_from_owners_hand && cast_from_owners_hand == Some(true))
            })
            .map(|branch| &branch.predicate)
    }

    fn needs(&self) -> ValueNeeds {
        self.branches()
            .map(|branch| ValueNeeds::predicate(&branch.predicate))
            .fold(ValueNeeds::default(), ValueNeeds::union)
    }
}

/// A stack ability has a controller but no owner (CR 112.2).
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Debug,
    Default,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    crate::walk::Walk,
)]
#[serde(default)]
#[author(default)]
pub struct AbilityTarget {
    #[serde(skip_serializing_if = "Actor::is_any")]
    pub controller: Actor,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<StackAbilityKind>,
    /// The ability's source as it is now, or as it last existed (CR 113.7a).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<Box<CardPredicate>>,
    /// Only loyalty abilities (CR 606.2): activated abilities whose cost put
    /// or removed loyalty counters.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub loyalty: bool,
}

/// The admissible players, objects and stack abilities of one targeting clause.
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Debug,
    Default,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    crate::walk::Walk,
)]
#[serde(default)]
#[author(default)]
pub struct TargetSpec {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub players: Option<Actor>,
    #[serde(skip_serializing_if = "ObjectClause::is_empty")]
    #[author(flatten)]
    pub objects: ObjectClause,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub abilities: Option<AbilityTarget>,
    /// Require a stack object with exactly one target.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub single_target: bool,
    /// Admit only exile cards exiled with the targeting ability's source
    /// (CR 607.2a); the exile branch of `objects` carries their predicate.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub exiled_with_source: bool,
    /// Admit a stack spell only if at least one of its current targets is a
    /// battlefield permanent matching this clause ("spell that targets an
    /// artifact or creature you control"). Reads live presence and control,
    /// not whether the target is still legal for the spell itself.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub targets_permanent: Option<Box<ObjectClause>>,
    /// Admit a stack spell only if at least one of its current targets is a
    /// player this actor includes ("spell that targets you", CR 115.1); other
    /// targets of a multi-target spell don't matter.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub targets_player: Option<Actor>,
}

impl From<ObjectClause> for TargetSpec {
    fn from(objects: ObjectClause) -> Self {
        Self {
            objects,
            ..Self::default()
        }
    }
}

impl TargetSpec {
    pub fn permanent(predicate: CardPredicate) -> Self {
        ObjectClause::permanent(predicate).into()
    }

    pub fn permanent_you_control(predicate: CardPredicate) -> Self {
        ObjectClause::permanent_you_control(predicate).into()
    }

    pub fn permanent_opponent_controls(predicate: CardPredicate) -> Self {
        ObjectClause::permanent_opponent_controls(predicate).into()
    }

    pub fn permanent_you_own(predicate: CardPredicate) -> Self {
        ObjectClause {
            whose: Whose::owned_by(Actor::You),
            ..ObjectClause::permanent(predicate)
        }
        .into()
    }

    pub fn creature() -> Self {
        ObjectClause::creature().into()
    }

    pub fn creature_you_control() -> Self {
        ObjectClause::creature_you_control().into()
    }

    pub fn creature_opponent_controls() -> Self {
        ObjectClause::creature_opponent_controls().into()
    }

    pub fn land_you_control() -> Self {
        Self::permanent_you_control(CardPredicate::card_type(CardType::Land))
    }

    pub fn graveyard_card(predicate: CardPredicate) -> Self {
        ObjectClause::graveyard_card_by(Actor::AnyPlayer, predicate).into()
    }

    pub fn graveyard_card_you_own(predicate: CardPredicate) -> Self {
        ObjectClause::graveyard_card_you_own(predicate).into()
    }

    pub fn graveyard_card_opponent_owns(predicate: CardPredicate) -> Self {
        ObjectClause::graveyard_card_by(Actor::Opponent, predicate).into()
    }

    /// "Target card exiled with this permanent" (CR 607.2a).
    pub fn exiled_with_source(predicate: CardPredicate) -> Self {
        Self {
            objects: ObjectClause::new(ZoneSet::single(ZoneType::Exile), predicate),
            exiled_with_source: true,
            ..Self::default()
        }
    }

    pub fn exile_predicates(
        &self,
        you: PlayerId,
        owner: PlayerId,
    ) -> impl Iterator<Item = &CardPredicate> {
        self.object_clause(ZoneType::Exile)
            .into_iter()
            .flat_map(move |clause| clause.zone_predicates(ZoneType::Exile, you, owner))
    }

    pub fn player() -> Self {
        Self {
            players: Some(Actor::AnyPlayer),
            ..Self::default()
        }
    }

    pub fn opponent() -> Self {
        Self {
            players: Some(Actor::Opponent),
            ..Self::default()
        }
    }

    /// Creature, player, planeswalker or battle (CR 115.4).
    pub fn any_target() -> Self {
        Self {
            players: Some(Actor::AnyPlayer),
            ..Self::permanent(CardPredicate::default().with(|fields| {
                fields.card_types_any =
                    vec![CardType::Creature, CardType::Planeswalker, CardType::Battle]
            }))
        }
    }

    /// "Target permanent or player."
    pub fn permanent_or_player() -> Self {
        Self {
            players: Some(Actor::AnyPlayer),
            ..Self::permanent(CardPredicate::default())
        }
    }

    pub fn player_or_planeswalker() -> Self {
        Self {
            players: Some(Actor::AnyPlayer),
            ..Self::permanent(CardPredicate::card_type(CardType::Planeswalker))
        }
    }

    pub fn opponent_or_planeswalker() -> Self {
        Self {
            players: Some(Actor::Opponent),
            ..Self::player_or_planeswalker()
        }
    }

    pub fn spell() -> Self {
        Self::spell_matching(CardPredicate::default())
    }

    pub fn spell_matching(predicate: CardPredicate) -> Self {
        ObjectClause::spell_matching(predicate).into()
    }

    pub fn ability() -> Self {
        Self {
            abilities: Some(AbilityTarget::default()),
            ..Self::default()
        }
    }

    pub fn ability_matching(kind: StackAbilityKind) -> Self {
        Self {
            abilities: Some(AbilityTarget {
                kind: Some(kind),
                ..AbilityTarget::default()
            }),
            ..Self::default()
        }
    }

    pub fn spell_or_ability() -> Self {
        Self {
            abilities: Some(AbilityTarget::default()),
            ..Self::spell()
        }
    }

    pub fn spell_or_ability_with_single_target() -> Self {
        Self {
            single_target: true,
            ..Self::spell_or_ability()
        }
    }

    pub fn spell_or_permanent(predicate: CardPredicate) -> Self {
        ObjectClause::new(
            ZoneSet::of(&[ZoneType::Stack, ZoneType::Battlefield]),
            predicate,
        )
        .into()
    }

    pub fn permanent_or_graveyard_card(predicate: CardPredicate) -> Self {
        ObjectClause::new(
            ZoneSet::of(&[ZoneType::Battlefield, ZoneType::Graveyard]),
            predicate,
        )
        .into()
    }

    pub fn creature_or_spell() -> Self {
        ObjectClause::any_of(vec![
            ObjectClause::creature(),
            ObjectClause::spell_matching(CardPredicate::default()),
        ])
        .into()
    }

    pub fn player_selector(&self) -> Option<Actor> {
        self.players.filter(|_| !self.single_target)
    }

    pub fn accepts_players(&self) -> bool {
        self.player_selector().is_some()
    }

    pub fn matches_player(&self, you: PlayerId, player: PlayerId) -> bool {
        self.player_selector()
            .is_some_and(|actor| actor.includes(you, player))
    }

    fn object_clause(&self, zone: ZoneType) -> Option<&ObjectClause> {
        (zone == ZoneType::Stack || !self.single_target).then_some(&self.objects)
    }

    pub fn accepts_zone(&self, zone: ZoneType) -> bool {
        self.object_clause(zone)
            .is_some_and(|clause| clause.accepts_zone(zone))
    }

    pub fn accepts_abilities(&self) -> bool {
        self.abilities.is_some()
    }

    pub fn permanent_clause(&self) -> Option<&ObjectClause> {
        self.object_clause(ZoneType::Battlefield)
    }

    pub fn graveyard_predicates(
        &self,
        you: PlayerId,
        owner: PlayerId,
    ) -> impl Iterator<Item = &CardPredicate> {
        self.object_clause(ZoneType::Graveyard)
            .into_iter()
            .flat_map(move |clause| clause.zone_predicates(ZoneType::Graveyard, you, owner))
    }

    pub fn spell_predicates(
        &self,
        you: PlayerId,
        controller: PlayerId,
        owner: PlayerId,
        targets: usize,
        cast_from_owners_hand: Option<bool>,
    ) -> impl Iterator<Item = &CardPredicate> {
        self.matches_stack_target_count(targets)
            .then_some(&self.objects)
            .into_iter()
            .flat_map(move |clause| {
                clause.spell_predicates(you, controller, owner, cast_from_owners_hand)
            })
    }

    pub fn admits_ability(
        &self,
        you: PlayerId,
        controller: PlayerId,
        kind: StackAbilityKind,
        loyalty: bool,
        targets: usize,
    ) -> bool {
        self.matches_stack_target_count(targets)
            && self.abilities.as_ref().is_some_and(|ability| {
                (loyalty || !ability.loyalty)
                    && ability.kind.is_none_or(|required| required == kind)
                    && ability.controller.includes(you, controller)
            })
    }

    fn matches_stack_target_count(&self, targets: usize) -> bool {
        !self.single_target || targets == 1
    }

    /// The shared actor across target kinds, preferring control for objects.
    pub fn preferred_actor(&self) -> Option<Actor> {
        let object_actors = self.objects.branches().filter_map(|branch| {
            branch
                .zones
                .iter()
                .any(|zone| self.object_clause(zone).is_some() && branch.branch_admits_zone(zone))
                .then_some(if branch.whose.controlled_by.is_any() {
                    branch.whose.owned_by
                } else {
                    branch.whose.controlled_by
                })
        });
        let mut actors = self
            .player_selector()
            .into_iter()
            .chain(object_actors)
            .chain(self.abilities.as_ref().map(|ability| ability.controller));
        let actor = actors.next()?;
        (!actor.is_any() && actors.all(|other| other == actor)).then_some(actor)
    }

    pub fn is_any_target(&self) -> bool {
        static ANY_TARGET: LazyLock<TargetSpec> = LazyLock::new(TargetSpec::any_target);
        self == &*ANY_TARGET
    }
}

/// What an Aura entering the battlefield is attached to (CR 303.4f).
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    crate::walk::Walk,
)]
pub enum AttachHost {
    Player(PlayerSelector),
    Permanent(Box<ObjectSelector>),
}

/// How the targets of one clause must stand to each other as a group
/// (CR 115.1, 608.2b). Each kind is checked as targets are announced and
/// again, against the clause as a whole, on resolution.
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    crate::walk::Walk,
)]
pub enum TargetsTogether {
    /// "[N] target creatures that share a creature type": one creature type
    /// common to every target.
    ShareCreatureType,
    /// "[N] target permanents that share a card type": one card type common
    /// to every target.
    ShareCardType,
    /// Each targeted card is assigned a different card type it has.
    DistinctCardTypes,
    /// All targeted graveyard cards come from a single graveyard.
    SameGraveyard,
    /// No two targets share a name (CR 201.2); a target with no name shares
    /// none.
    DistinctNames,
}

impl TargetsTogether {
    /// Whether one target alone cannot satisfy the relation, so a first
    /// target with no possible partner is not a legal start.
    pub fn needs_partner(self) -> bool {
        matches!(self, Self::ShareCreatureType | Self::ShareCardType)
    }
}

#[derive(
    managym_state_derive::CatalogBin,
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    serde::Serialize,
    crate::walk::Walk,
)]
pub enum TargetChooser {
    #[default]
    Controller,
    Opponent,
    TriggeringPlayer,
}

/// One targeting clause of a spell: "[up to] N target [spec]".
/// `min == 0` encodes "up to"; `max` bounds how many may be chosen.
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Debug,
    PartialEq,
    Eq,
    crate::walk::Walk,
)]
pub struct TargetRequirement {
    /// How this clause's chosen targets must stand to each other.
    pub together: Option<TargetsTogether>,
    pub spec: TargetSpec,
    pub min: usize,
    pub max: usize,
    /// "other target": the ability's own source object is not a candidate.
    pub another: bool,
    /// The announced X replaces `max` (CR 601.2c): "up to X targets" with
    /// `min` 0, or "X targets", exactly X, with any other `min`.
    pub max_x: bool,
    /// "Up to X targets" where X, or a trigger's "that much", is read as the
    /// clause is announced (CR 601.2c, 603.3d): caps `max` and is not re-read
    /// at resolution.
    pub max_value: Option<Box<EffectValue>>,
    /// Kicker replaces the ordinary bound with “up to N”, including zero.
    pub up_to_if_kicked: Option<u32>,
    /// "With total mana value N or less": bounds the combined mana value of
    /// this clause's targets (CR 601.2c, 608.2b). Read from the controller
    /// and the announced X alone.
    pub total_mana_value_at_most: Option<Box<EffectValue>>,
    /// Choice authority is independent of the targeting source (CR 115.4).
    #[author(flatten)]
    pub chooser: TargetChooser,
    /// Evaluated with the candidate player as primary target (CR 608.2b).
    pub condition: Option<Box<Condition>>,
    /// CR 601.2d / 602.2b: total amount divided among this clause's chosen
    /// targets during announcement (at least 1 per target).
    pub division: Option<Box<EffectValue>>,
    /// How each target of this clause must stand to the targets of an
    /// earlier clause ("other targets", "attached to that creature",
    /// "controlled by different players").
    pub relation: Option<TargetRelation>,
    /// "With mana value less than or equal to [value]", read whenever
    /// legality is checked: at announcement and again on resolution
    /// (CR 601.2c, 608.2b).
    pub max_mana_value: Option<Box<EffectValue>>,
    /// "With mana value X" (exactly), read like `max_mana_value`.
    pub exact_mana_value: Option<Box<EffectValue>>,
    /// CR 601.2c, 702.166a: the clause names targets only when this optional
    /// additional cost was paid (Brave the Wilds); unpaid, it has none and
    /// its effects are skipped.
    pub only_if_paid: Option<AdditionalCostKind>,
}

// The token encoder needs a named struct. Serde flatten would emit a map
// and lose the TargetRequirement boundary in every existing card program.
impl serde::Serialize for TargetRequirement {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let Self {
            together,
            spec,
            min,
            max,
            another,
            max_x,
            max_value,
            up_to_if_kicked,
            total_mana_value_at_most,
            chooser,
            condition,
            division,
            relation,
            max_mana_value,
            exact_mana_value,
            only_if_paid,
        } = self;
        macro_rules! fields {
            ($($name:literal => $value:expr),+ $(,)?) => {{
                let count = 0 $(+ usize::from(($value).is_some()))+;
                let mut out = serializer.serialize_struct("TargetRequirement", count)?;
                $(if let Some(value) = $value { out.serialize_field($name, value)?; })+
                out.end()
            }};
        }
        fields! {
            "together" => together.as_ref(),
            "spec" => Some(spec),
            "min" => Some(min),
            "max" => Some(max),
            "another" => another.then_some(another),
            "max_x" => max_x.then_some(max_x),
            "max_value" => max_value.as_ref(),
            "up_to_if_kicked" => up_to_if_kicked.as_ref(),
            "total_mana_value_at_most" => total_mana_value_at_most.as_ref(),
            "opponent_chooses" => (*chooser == TargetChooser::Opponent).then_some(&true),
            "chooser" => (*chooser == TargetChooser::TriggeringPlayer).then_some(chooser),
            "condition" => condition.as_ref(),
            "division" => division.as_ref(),
            "relation" => relation.as_ref(),
            "max_mana_value" => max_mana_value.as_ref(),
            "exact_mana_value" => exact_mana_value.as_ref(),
            "only_if_paid" => only_if_paid.as_ref(),
        }
    }
}

/// A rule joining a clause's targets to an earlier clause's (CR 115.3).
/// Clauses otherwise admit the same object twice, once per word "target"
/// (CR 115.3); a relation is how a card says otherwise. The clause index
/// counts the program's targeting clauses from zero and is always earlier
/// than the clause that carries the relation. Choosing targets, changing
/// them (CR 115.7) and resolution (CR 608.2b) all check it.
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    crate::walk::Walk,
)]
pub enum TargetRelation {
    /// "Other targets": no object chosen for any earlier clause.
    DistinctFromEarlier,
    /// "Target Equipment attached to that creature": attached to the
    /// clause's target; illegal at resolution once that target is.
    AttachedToEarlier(usize),
    /// "Target creatures controlled by different players": a controller
    /// other than that of the clause's targets. At resolution both sides
    /// become illegal together, read from last known information.
    DifferentControllerFrom(usize),
    /// A permanent controlled by the earlier target player or by the
    /// current or last known controller of the earlier target permanent.
    SameControllerAs(usize),
    /// A card owned by the player targeted by the earlier clause.
    OwnedByEarlier(usize),
    /// A card owned by the current or last known controller of the earlier
    /// target permanent (CR 115.3). Owner and controller differ for a
    /// stolen permanent.
    OwnedByControllerOf(usize),
    /// "Other than enchanted creature": not the permanent the ability's
    /// source Aura or Equipment is attached to. Read from the source, so
    /// it names no earlier clause.
    OtherThanHost,
    /// "Other than that creature" on a becomes-targeted trigger (CR 115.1,
    /// 603.3d): not the permanent whose targeting fired the trigger, which
    /// the occurrence remembers.
    OtherThanTargeted,
    /// "Another target creature card" on a death trigger (CR 115.1, 603.3d,
    /// 400.7): not the triggering object, nor the card it became in the
    /// graveyard. Read from the trigger's context, not the ability's source.
    OtherThanTriggering,
}

impl ObjectSelector {
    pub fn needs(&self) -> ValueNeeds {
        use ValueNeeds as Needs;
        let exclusion = |except: &Option<Except>| match except {
            None => Needs::default(),
            Some(Except::This) => Needs::SOURCE,
            Some(Except::Triggering) => Needs::TRIGGERING,
            Some(Except::Matching { predicate, .. }) => Needs::predicate(predicate),
            Some(
                Except::Moved
                | Except::Target
                | Except::CreatedThisWay
                | Except::Selected
                | Except::SelectedAndKin,
            ) => Needs::FRAME,
            Some(Except::Remembered) => Needs::REMEMBERED,
        };
        match self {
            Self::This | Self::Attached => Needs::SOURCE,
            Self::Affected => Needs::AFFECTED,
            Self::Triggering | Self::TriggeringSpellTargets => Needs::TRIGGERING,
            Self::TriggeringDamageRecipient | Self::AttackedDefender => Needs::FRAME,
            Self::CountersPutThisWay => Needs::FRAME,
            Self::Remembered => Needs::REMEMBERED,
            Self::Players(who) => Needs::FRAME.union(who.needs()),
            Self::Zone(_) => Needs::default(),
            Self::Matching { of, predicate, .. } => of.needs().union(Needs::predicate(predicate)),
            Self::AttachedTo(of) => of.needs(),
            Self::Union(members) => members.iter().fold(Needs::default(), |needs, member| {
                needs.union(member.needs())
            }),
            Self::CanEquip { equipment, hosts } => {
                Needs::FRAME.union(equipment.needs()).union(hosts.needs())
            }
            Self::Each(each) => {
                let EachSelector {
                    clause,
                    controller,
                    except,
                    exact_mana_value,
                    max_mana_value,
                    max_toughness,
                    min_power,
                    same_name_as_target,
                } = &**each;
                let binding = match controller {
                    None | Some(BoundController::ChosenPlayer) => Needs::default(),
                    Some(BoundController::AffectedPlayer) => Needs::AFFECTED,
                    Some(
                        BoundController::TargetPlayer
                        | BoundController::TargetClause(_)
                        | BoundController::TargetController,
                    ) => Needs::FRAME,
                    Some(BoundController::TriggeringPlayer) => {
                        Needs::FRAME.union(Needs::TRIGGERING)
                    }
                    Some(BoundController::DamagedBySourceInCombat) => {
                        Needs::FRAME.union(Needs::SOURCE)
                    }
                };
                let binding = if *same_name_as_target {
                    binding.union(Needs::FRAME)
                } else {
                    binding
                };
                [exact_mana_value, max_mana_value, max_toughness, min_power]
                    .into_iter()
                    .flatten()
                    .map(|value| value.needs())
                    .fold(
                        binding.union(exclusion(except)).union(clause.needs()),
                        Needs::union,
                    )
            }
            Self::ZoneOf { player, .. } => Needs::FRAME.union(player.needs()),
            Self::GraveyardTopMatching { owner, predicate } => Needs::FRAME
                .union(owner.needs())
                .union(Needs::predicate(predicate)),
            Self::LibraryTop(count) | Self::LibraryBottom(count) => {
                Needs::FRAME.union(count.needs())
            }
            Self::LibraryTopOf { player, count } => {
                Needs::FRAME.union(player.needs()).union(count.needs())
            }
            Self::Chosen { clause, except } => {
                Needs::FRAME.union(exclusion(except)).union(clause.needs())
            }
            Self::ExiledWithSource => Needs::SOURCE,
            Self::Stack { .. } => Needs::FRAME,
            Self::Target(_)
            | Self::ClauseTarget(_)
            | Self::Targets
            | Self::AllTargets
            | Self::TargetAndSameName(_)
            | Self::LibraryExceptBottom
            | Self::CreatedThisWay
            | Self::Amassed
            | Self::Grantor
            | Self::Moved
            | Self::Departed
            | Self::CardsThisWay
            | Self::Selected
            | Self::Unselected
            | Self::DrawnThisTurn
            | Self::Paid(_)
            | Self::PaidToward(_)
            | Self::OutsideGame
            | Self::DamagedThisWay
            | Self::NextSpellOfType(_)
            | Self::CounteredAbilitySources
            | Self::NextSpellYouCast => Needs::FRAME,
        }
    }

    fn context_reads(&self) -> ContextMask {
        match self {
            Self::Triggering | Self::TriggeringSpellTargets => ContextMask::TRIGGERING_OBJECT,
            Self::Players(who) => who.context_reads(),
            Self::Attached => ContextMask::SOURCE_ATTACHMENT,
            Self::ExiledWithSource => ContextMask::SOURCE_RECORDED_STATE,
            Self::Target(spec) | Self::TargetAndSameName(spec) => {
                ContextMask::SOURCE_RECORDED_STATE
                    .when(spec.as_ref().is_some_and(|spec| spec.exiled_with_source))
            }
            Self::This => ContextMask::SOURCE_OBJECT,
            Self::Remembered | Self::TriggeringDamageRecipient => ContextMask::REMEMBERED,
            Self::Selected => ContextMask::SELECTED,
            Self::Paid(_) | Self::PaidToward(_) => ContextMask::PAID_COST,
            Self::Matching { of, .. } | Self::AttachedTo(of) => of.context_reads(),
            Self::Union(members) => members
                .iter()
                .map(|member| member.context_reads())
                .collect::<ContextMask>(),
            Self::CanEquip { equipment, hosts } => {
                equipment.context_reads() | hosts.context_reads()
            }
            Self::ZoneOf { player, .. } => player.context_reads(),
            Self::GraveyardTopMatching { owner, .. } => owner.context_reads(),
            Self::LibraryTop(count) | Self::LibraryBottom(count) => count.context_reads(),
            Self::LibraryTopOf { player, count } => player.context_reads() | count.context_reads(),
            Self::Each(each) => {
                let EachSelector {
                    clause: _,
                    controller,
                    except,
                    exact_mana_value,
                    max_mana_value,
                    max_toughness,
                    min_power,
                    same_name_as_target: _,
                } = &**each;
                controller.map_or(ContextMask::NONE, |controller| controller.context_reads())
                    | except
                        .as_ref()
                        .map_or(ContextMask::NONE, |except| except.context_reads())
                    | [exact_mana_value, max_mana_value, max_toughness, min_power]
                        .into_iter()
                        .flatten()
                        .map(|value| value.context_reads())
                        .collect::<ContextMask>()
            }
            Self::Chosen { clause: _, except } => except
                .as_ref()
                .map_or(ContextMask::NONE, |except| except.context_reads()),
            Self::ClauseTarget(_)
            | Self::Targets
            | Self::AllTargets
            | Self::LibraryExceptBottom
            | Self::CreatedThisWay
            | Self::Amassed
            | Self::Grantor
            | Self::Moved
            | Self::Departed
            | Self::CountersPutThisWay
            | Self::CardsThisWay
            | Self::DamagedThisWay
            | Self::Unselected
            | Self::DrawnThisTurn
            | Self::Zone(_)
            | Self::OutsideGame
            | Self::NextSpellOfType(_)
            | Self::CounteredAbilitySources
            | Self::NextSpellYouCast
            | Self::Stack { .. }
            | Self::AttackedDefender
            | Self::Affected => ContextMask::NONE,
        }
    }
}

impl BoundController {
    fn context_reads(self) -> ContextMask {
        match self {
            Self::ChosenPlayer | Self::DamagedBySourceInCombat => {
                ContextMask::SOURCE_RECORDED_STATE
            }
            Self::TargetPlayer
            | Self::AffectedPlayer
            | Self::TargetClause(_)
            | Self::TargetController => ContextMask::NONE,
            Self::TriggeringPlayer => ContextMask::TRIGGERING_EVENT_VALUE,
        }
    }
}

impl Except {
    fn context_reads(&self) -> ContextMask {
        match self {
            Self::This => ContextMask::SOURCE_OBJECT,
            Self::Triggering => ContextMask::TRIGGERING_OBJECT,
            Self::Remembered => ContextMask::REMEMBERED,
            Self::Selected | Self::SelectedAndKin => ContextMask::SELECTED,
            Self::Moved | Self::Target | Self::CreatedThisWay | Self::Matching { .. } => {
                ContextMask::NONE
            }
        }
    }
}

impl PaymentCost {
    pub(crate) fn context_reads(&self) -> ContextMask {
        match self {
            Self::LifeValue(value)
            | Self::GenericMana(value)
            | Self::CollectEvidenceValue(value) => value.context_reads(),
            Self::ObjectManaCost { of, .. } => of.context_reads(),
            Self::RemoveCountersValue { from, count, .. } => {
                from.context_reads() | count.context_reads()
            }
            Self::All(parts) | Self::AnyOf(parts) => parts
                .iter()
                .map(|part| part.context_reads())
                .collect::<ContextMask>(),
            Self::RemoveCounters { from: what, .. }
            | Self::RemoveCountersX { from: what, .. }
            | Self::Exile { what, .. }
            | Self::Object { what, .. } => what.context_reads(),
            // A bare ObjectClause has no controller, exclusion or value bounds.
            Self::Choose(_) => ContextMask::NONE,
            Self::Sacrifice(cost)
            | Self::SacrificeX(cost)
            | Self::SacrificeManaValueX(cost)
            | Self::SacrificePowerX(cost)
            | Self::ReturnToHand(cost) => {
                ContextMask::SOURCE_OBJECT.when(cost.another || cost.attached_to_source)
            }
            Self::ExileTotalManaValueX { another, .. }
            | Self::ExileTotalManaValue { another, .. } => {
                ContextMask::SOURCE_OBJECT.when(*another)
            }
            Self::AddCounters { .. } | Self::Loyalty(_) | Self::TapPower { .. } => {
                ContextMask::SOURCE_OBJECT
            }
            Self::TapX(cost) => ContextMask::SOURCE_OBJECT.when(cost.another),
            Self::Tap(cost, toward) => {
                ContextMask::SOURCE_OBJECT.when(cost.another || *toward == Toward::Station)
            }
            Self::Mana(_)
            | Self::Waterbend { .. }
            | Self::Life(_)
            | Self::OpponentGainsLife(_)
            | Self::GetCounters { .. }
            | Self::Discard
            | Self::DiscardAtRandom
            | Self::DiscardHand
            | Self::RevealChosen
            | Self::DiscardMatching(_)
            | Self::Reveal(_)
            | Self::ExileFromHand(_)
            | Self::ExileFromHandManaValueX(_)
            | Self::Unattach(_)
            | Self::Forage
            | Self::Behold { .. }
            | Self::Blight(_)
            | Self::BlightX { .. }
            | Self::BeholdChosenType { .. }
            | Self::ExileFromGraveyard { .. }
            | Self::ExileFromGraveyardX { .. }
            | Self::DiscardX
            | Self::SacrificePower { .. }
            | Self::ExileFromGraveyardSymbols { .. }
            | Self::ExileFromGraveyardCardTypes { .. }
            | Self::Craft { .. }
            | Self::CollectEvidence(_)
            | Self::CollectEvidenceX
            | Self::CollectEvidenceLinked(_) => ContextMask::NONE,
        }
    }

    /// Whether this cost owes mana {X}, filled by the announced X.
    fn has_x(&self) -> bool {
        match self {
            Self::Mana(cost) => cost.x > 0,
            Self::All(parts) | Self::AnyOf(parts) => parts.iter().any(Self::has_x),
            Self::Waterbend { .. }
            | Self::Life(_)
            | Self::OpponentGainsLife(_)
            | Self::GetCounters { .. }
            | Self::ObjectManaCost { .. }
            | Self::LifeValue(_)
            | Self::GenericMana(_)
            | Self::RemoveCountersValue { .. }
            | Self::Discard
            | Self::DiscardMatching(_)
            | Self::Reveal(_)
            | Self::ExileFromHand(_)
            | Self::ExileFromHandManaValueX(_)
            | Self::Unattach(_)
            | Self::Forage
            | Self::Sacrifice(_)
            | Self::SacrificeX(_)
            | Self::SacrificeManaValueX(_)
            | Self::SacrificePowerX(_)
            | Self::TapX(_)
            | Self::ReturnToHand(_)
            | Self::RemoveCounters { .. }
            | Self::Exile { .. }
            | Self::RemoveCountersX { .. }
            | Self::ExileFromGraveyardX { .. }
            | Self::DiscardX
            | Self::Behold { .. }
            | Self::Blight(_)
            | Self::BlightX { .. }
            | Self::BeholdChosenType { .. }
            | Self::Choose(_)
            | Self::DiscardAtRandom
            | Self::DiscardHand
            | Self::RevealChosen
            | Self::Object { .. }
            | Self::Tap(..)
            | Self::TapPower { .. }
            | Self::SacrificePower { .. }
            | Self::AddCounters { .. }
            | Self::Loyalty(_)
            | Self::ExileFromGraveyard { .. }
            | Self::ExileFromGraveyardSymbols { .. }
            | Self::ExileFromGraveyardCardTypes { .. }
            | Self::Craft { .. }
            | Self::CollectEvidence(_)
            | Self::CollectEvidenceValue(_)
            | Self::CollectEvidenceX
            | Self::ExileTotalManaValueX { .. }
            | Self::ExileTotalManaValue { .. }
            | Self::CollectEvidenceLinked(_) => false,
        }
    }
}

impl CastWindow {
    fn context_reads(&self) -> ContextMask {
        (match &self.from {
            CastFrom::ExiledWithSource { .. } => ContextMask::SOURCE_RECORDED_STATE,
            CastFrom::LookLibraryTop(count) => count.context_reads(),
            CastFrom::Cascade => ContextMask::SOURCE_LKI,
            CastFrom::Objects(what) | CastFrom::CopiesOf(what) => what.context_reads(),
            CastFrom::Hand
            | CastFrom::Graveyard
            | CastFrom::ExiledWithCounter { .. }
            | CastFrom::LibraryTop
            | CastFrom::EachLibraryTop
            | CastFrom::UntilNonland => ContextMask::NONE,
        }) | match &self.mana_value {
            Some(CastManaValue::Below(v) | CastManaValue::TotalAtMost(v)) => v.context_reads(),
            None => ContextMask::NONE,
        }
    }
}

impl TargetRelation {
    fn context_reads(&self) -> ContextMask {
        match self {
            Self::OtherThanHost => ContextMask::SOURCE_ATTACHMENT,
            Self::OtherThanTargeted => ContextMask::REMEMBERED,
            Self::OtherThanTriggering => ContextMask::TRIGGERING_OBJECT,
            Self::DistinctFromEarlier
            | Self::AttachedToEarlier(_)
            | Self::DifferentControllerFrom(_)
            | Self::SameControllerAs(_)
            | Self::OwnedByEarlier(_)
            | Self::OwnedByControllerOf(_) => ContextMask::NONE,
        }
    }
}

impl TargetRequirement {
    fn context_reads(&self) -> ContextMask {
        let Self {
            together: _,
            spec,
            min: _,
            max: _,
            another,
            max_x,
            max_value,
            up_to_if_kicked,
            total_mana_value_at_most,
            chooser,
            condition,
            division,
            relation,
            max_mana_value,
            exact_mana_value,
            only_if_paid,
        } = self;
        ContextMask::TRIGGERING_EVENT_VALUE.when(*chooser == TargetChooser::TriggeringPlayer)
            | condition
                .as_ref()
                .map_or(ContextMask::NONE, |c| c.context_reads())
            | ContextMask::SOURCE_RECORDED_STATE.when(spec.exiled_with_source)
            | ContextMask::ANNOUNCED_X.when(*max_x)
            | ContextMask::SOURCE_OBJECT.when(*another)
            | ContextMask::SOURCE_CAST_PAYMENT
                .when(up_to_if_kicked.is_some() || only_if_paid.is_some())
            | relation
                .as_ref()
                .map_or(ContextMask::NONE, |r| r.context_reads())
            | division
                .as_ref()
                .map_or(ContextMask::NONE, |v| v.context_reads())
            | total_mana_value_at_most
                .as_ref()
                .map_or(ContextMask::NONE, |v| v.context_reads())
            | [
                max_value.as_deref(),
                max_mana_value.as_deref(),
                exact_mana_value.as_deref(),
            ]
            .into_iter()
            .flatten()
            .map(EffectValue::context_reads)
            .collect::<ContextMask>()
    }

    /// `max` for "any number of targets" (CR 601.2c): the legal candidates
    /// bound the choice; the value stays within the learning tokens' i32.
    pub const ANY_NUMBER: usize = i32::MAX as usize;

    pub fn one(spec: TargetSpec) -> Self {
        Self {
            together: None,
            spec,
            min: 1,
            max: 1,
            another: false,
            max_x: false,
            max_value: None,
            up_to_if_kicked: None,
            total_mana_value_at_most: None,
            chooser: TargetChooser::Controller,
            condition: None,
            division: None,
            relation: None,
            max_mana_value: None,
            exact_mana_value: None,
            only_if_paid: None,
        }
    }

    /// "Another target" excludes the source or its immediate graveyard successor.
    pub fn another(spec: TargetSpec) -> Self {
        Self {
            another: true,
            ..Self::one(spec)
        }
    }

    /// Whether each target must share a trait with every other one, so a
    /// first target with no possible partner is not a legal start.
    pub fn needs_partner(&self) -> bool {
        self.together.is_some_and(TargetsTogether::needs_partner)
    }

    /// Whether X must equal the number of targets ("X targets").
    pub fn exact_x(&self) -> bool {
        self.max_x && self.min > 0
    }

    /// Whether this clause's gating additional cost went unpaid (CR 601.2c).
    pub fn unpaid(&self, costs: &AnnouncedCosts) -> bool {
        self.only_if_paid
            .is_some_and(|kind| costs.paid_count(kind) == 0)
    }

    /// The fewest targets this requirement allows with X announced as `x`.
    pub fn min_for(&self, x: i32, costs: &AnnouncedCosts) -> usize {
        if self.unpaid(costs)
            || (costs.has_optional_additional_cost() && self.up_to_if_kicked.is_some())
        {
            0
        } else if self.exact_x() {
            usize::try_from(x).unwrap_or(0)
        } else {
            self.min
        }
    }

    /// The most targets this requirement allows with X announced as `x`.
    pub fn max_for(&self, x: i32, costs: &AnnouncedCosts) -> usize {
        if self.unpaid(costs) {
            return 0;
        }
        let kicked = costs.has_optional_additional_cost();
        let max = if let Some(max) = self.up_to_if_kicked.filter(|_| kicked) {
            max as usize
        } else if self.max_x {
            return usize::try_from(x).unwrap_or(0);
        } else {
            self.max
        };
        if max == Self::ANY_NUMBER {
            usize::MAX
        } else {
            max
        }
    }

    pub fn up_to(max: usize, spec: TargetSpec) -> Self {
        Self {
            min: 0,
            max,
            ..Self::one(spec)
        }
    }
}

fn is_fixed_one(value: &EffectValue) -> bool {
    *value == EffectValue::Fixed(1)
}

impl Default for Effect {
    fn default() -> Self {
        Self::draw_cards(0.into())
    }
}

impl Effect {
    /// "Transform this" (CR 701.27).
    pub fn transform_this() -> Self {
        Self::Transform {
            what: ObjectSelector::This,
            may: false,
        }
    }

    pub fn draw_cards(count: EffectValue) -> Self {
        Self::DrawCards {
            who: PlayerSelector::You,
            count,
        }
    }

    pub fn mill(count: impl Into<EffectValue>) -> Self {
        Self::MillCards {
            player: PlayerSelector::You,
            count: count.into(),
        }
    }

    pub fn retains_copy_ability(&self) -> bool {
        matches!(
            self,
            Self::BecomeCopy {
                retain_ability: true,
                ..
            }
        ) || self.any_child_effect(Self::retains_copy_ability)
    }

    pub fn context_reads(&self) -> ContextMask {
        let mut reads = self.direct_reads();
        let mut include = |mask| {
            reads = reads | mask;
            None::<()>
        };
        self.find_selector(|s| include(s.context_reads()));
        self.find_player_selector(|s| include(s.context_reads()));
        self.find_value(|v| include(v.context_reads()));
        self.find_child_effect(|e| include(e.context_reads()));
        reads
    }

    /// What this instruction reads from its context beyond the selectors,
    /// values and child instructions it holds.
    fn direct_reads(&self) -> ContextMask {
        match self {
            Self::AddManaOfType {
                of: ManaTypeSource::PaidCouldProduce,
            }
            | Self::AddManaPerColor {
                of: Some(ManaTypeSource::PaidCouldProduce),
                ..
            } => ContextMask::PAID_COST,
            Self::Train
            | Self::SetClassLevel(_)
            | Self::CumulativeUpkeep { .. }
            | Self::ExileMeldPair { .. }
            | Self::RecordSourceChoice { .. } => ContextMask::SOURCE_OBJECT,
            Self::ApplyContinuous { duration, .. }
            | Self::ShareAbilities { duration, .. }
            | Self::GainControl { duration, .. } => duration.source_reads(),
            Self::BecomeCopy { duration, .. } => duration
                .as_ref()
                .map_or(ContextMask::NONE, |duration| duration.source_reads()),
            Self::Sacrifice { exploit, .. } => ContextMask::SOURCE_OBJECT.when(*exploit),
            Self::Move { linked, .. } => ContextMask::SOURCE_OBJECT.when(linked.is_some()),
            Self::ExileUntil { linked, .. } => ContextMask::SOURCE_OBJECT.when(*linked),
            Self::ExileLinked { until, terms, .. } => {
                ContextMask::SOURCE_OBJECT | until.source_reads() | terms.context_reads()
            }
            Self::GrantPlay { until, terms, .. } => until.source_reads() | terms.context_reads(),
            Self::MayLookAtWhileExiled {
                viewer, condition, ..
            } => {
                ContextMask::SOURCE_OBJECT.when(*viewer == ExileViewer::SourceController)
                    | condition
                        .as_ref()
                        .map_or(ContextMask::NONE, |condition| condition.context_reads())
            }
            Self::MayExileTriggeringWithSource => {
                ContextMask::TRIGGERING_OBJECT | ContextMask::SOURCE_OBJECT
            }
            Self::CopyTriggeringObject => ContextMask::TRIGGERING_OBJECT,
            Self::ChooseExiledWithSource { .. }
            | Self::HaveAbilitiesOf { .. }
            | Self::MayOnceEachTurn { .. }
            | Self::OnNthResolutionThisTurn { .. } => ContextMask::SOURCE_RECORDED_STATE,
            Self::OwnerPutsIntoLibrary { target, .. } => ContextMask::SOURCE_RECORDED_STATE
                .when(target.as_ref().is_some_and(|spec| spec.exiled_with_source)),
            Self::AddOneColorManaValue {
                chosen_color,
                restriction,
                ..
            } => ContextMask::SOURCE_RECORDED_STATE.when(
                *chosen_color
                    || restriction
                        .as_ref()
                        .is_some_and(crate::mana::ManaRestriction::reads_chosen_subtype),
            ),
            Self::TargetClause { requirement, .. } => requirement.context_reads(),
            Self::OptionalPayment { cost, .. } => cost.context_reads(),
            Self::CounterUnlessPays { cost, x, .. } => {
                cost.context_reads() | ContextMask::ANNOUNCED_X.when(x.is_none() && cost.has_x())
            }
            Self::MayCast(window) => window.context_reads(),
            Self::If { condition, .. } | Self::RepeatWhile { condition, .. } => {
                condition.context_reads()
            }
            Self::Fabricate { .. } => ContextMask::SOURCE_OBJECT,
            Self::DealDamage { by, .. } => ContextMask::SOURCE_OBJECT.when(by.is_none()),
            // The reflexive program resolves later with its own selection;
            // it keeps this resolution's other context, and an announced X
            // only when it captures none of its own.
            Self::WhenYouDo {
                x,
                program,
                intervening_if,
                ..
            } => {
                let reads = program.context_reads()
                    | intervening_if
                        .as_deref()
                        .map_or(ContextMask::NONE, Condition::context_reads);
                let local = ContextMask::SELECTED | ContextMask::ANNOUNCED_X.when(x.is_some());
                ContextMask(reads.0 & !local.0)
            }
            // Deferred programs run later from this source.
            Self::CreateDelayedTrigger {
                intervening_if,
                program,
                ..
            } => (intervening_if
                .as_ref()
                .map_or(ContextMask::NONE, |c| c.context_reads())
                | program.context_reads())
            .source_only(),
            Self::TakeExtraTurn { during, .. } => ContextMask::effects(during).source_only(),
            Self::PutCounters { .. }
            | Self::PutCountersFrom { .. }
            | Self::Tap { .. }
            | Self::Prepare { .. }
            | Self::Unprepare { .. }
            | Self::LinkExiled { .. }
            | Self::Unattach { .. }
            | Self::ChooseRingBearer { .. }
            | Self::Harness { .. }
            | Self::Solve { .. }
            | Self::UnlockDoor { .. }
            | Self::TurnFaceUp { .. }
            | Self::Suspect { .. }
            | Self::Unsuspect { .. }
            | Self::Monstrosity { .. }
            | Self::PhaseOut { .. }
            | Self::Untap { .. }
            | Self::RemoveAllCounters { .. }
            | Self::CreateTokenCopy { .. }
            | Self::ExchangeLifeTotals { .. }
            | Self::RevealTopCrossLoseLife { .. }
            | Self::DrainLife { .. }
            | Self::MillCards { .. }
            | Self::SelectObjects { .. }
            | Self::SelectTargetRequirement { .. }
            | Self::Discard { .. }
            | Self::DiscardCards { .. }
            | Self::DiscardHand { .. }
            | Self::Destroy { .. }
            | Self::Airbend { .. }
            | Self::BecomePlotted { .. }
            | Self::AdditionalCombatPhase { .. }
            | Self::AdditionalStep { .. }
            | Self::Paradigm
            | Self::EachPlayerMay { .. }
            | Self::PayLifeBid { .. }
            | Self::ChooseValue { .. }
            | Self::ChooseDamageSource { .. }
            | Self::OpponentChoosesRevealed { .. }
            | Self::Vote { .. }
            | Self::EachPlayerChooses { .. }
            | Self::NameAndExileFromTargetPlayer { .. }
            | Self::ExileNamed { .. }
            | Self::SearchAndExileNamed { .. }
            | Self::OptionalManaPaymentX { .. }
            | Self::EndTheTurn
            | Self::LoseGame
            | Self::WinGame
            | Self::ControlPlayer { .. }
            | Self::Transform { .. }
            | Self::SetDayNight(_)
            | Self::MeldExiled { .. }
            | Self::ExchangeControl { .. }
            | Self::Remember { .. }
            | Self::ShuffleGraveyardIntoLibrary
            | Self::Reveal { .. }
            | Self::RevealUntil { .. }
            | Self::RevealHandDiscardChosen { .. }
            | Self::LookAt { .. }
            | Self::Counter { .. }
            | Self::DrawCards { .. }
            | Self::Connive { .. }
            | Self::Explore { .. }
            | Self::LoseLife { .. }
            | Self::SetLifeTotal { .. }
            | Self::RingTemptsYou
            | Self::Enlist
            | Self::CreateEmblem { .. }
            | Self::CreateToken { .. }
            | Self::Amass { .. }
            | Self::Incubate { .. }
            | Self::Endure { .. }
            | Self::Attach { .. }
            | Self::DistributeCountersToTappedOpponentCreatures { .. }
            | Self::ForPlayer { .. }
            | Self::ForEachColor { .. }
            | Self::RestoreController(_)
            | Self::BindColor { .. }
            | Self::GainLife { .. }
            | Self::BecomeMonarch { .. }
            | Self::ChangeSpeed { .. }
            | Self::VentureIntoTheDungeon
            | Self::EnterRoom { .. }
            | Self::Repeat { .. }
            | Self::Scry { .. }
            | Self::Discover { .. }
            | Self::ManifestDread
            | Self::Cloak
            | Self::SeparatePiles { .. }
            | Self::ExileFaceDownPiles { .. }
            | Self::Surveil { .. }
            | Self::Investigate { .. }
            | Self::GiveGift { .. }
            | Self::Proliferate
            | Self::AddCounterOfEachKind { .. }
            | Self::RememberChoice { .. }
            | Self::FlipCoins { .. }
            | Self::RollDie { .. }
            | Self::RevealLibraryTop
            | Self::PutTopCardsInHand { .. }
            | Self::CopySpell { .. }
            | Self::ChangeTarget { .. }
            | Self::OpenSealedPack
            | Self::Conjure { .. }
            | Self::Learn
            | Self::Earthbend { .. }
            | Self::AddMana { .. }
            | Self::AddManaCombination { .. }
            | Self::Fight { .. }
            | Self::ShuffleLibrary
            | Self::NoteManaTypeSpent
            | Self::ShuffleAndPlace { .. }
            | Self::ShuffleIntoLibrary { .. }
            | Self::RemoveCounters { .. }
            | Self::ForEachTarget { .. }
            | Self::Simultaneously { .. }
            | Self::Sequence { .. }
            | Self::AddManaPerColor { .. }
            | Self::AddManaOfType { .. }
            | Self::AddSpellEntryCounters { .. }
            | Self::MoveCounters { .. }
            | Self::AddAnotherCounter { .. }
            | Self::May { .. }
            | Self::ChooseOne { .. } => ContextMask::NONE,
        }
    }

    /// The first `Some` among the values this instruction acts by ("deals N
    /// damage", "an X/X token", "that many times"), in field order.
    fn find_value<'a, T>(&'a self, mut f: impl FnMut(&'a EffectValue) -> Option<T>) -> Option<T> {
        match self {
            Self::ExileUntil { max_mana_value, .. } => max_mana_value.as_deref().and_then(f),
            Self::ApplyContinuous { modification, .. } => modification.find_amount(f),
            Self::Move {
                with_counters,
                entry_modifications,
                ..
            } => with_counters
                .iter()
                .find_map(|counters| f(&counters.count))
                .or_else(|| {
                    entry_modifications
                        .iter()
                        .find_map(|modification| modification.find_amount(&mut f))
                }),
            Self::CreateTokenCopy {
                count, exceptions, ..
            } => f(count).or_else(|| {
                exceptions
                    .iter()
                    .find_map(|exception| exception.find_amount(&mut f))
            }),
            Self::BecomeCopy { exceptions, .. } | Self::CopySpell { exceptions, .. } => exceptions
                .iter()
                .find_map(|exception| exception.find_amount(&mut f)),
            Self::SelectObjects {
                max_mana_value,
                max_total_mana_value,
                max,
                ..
            } => [max_mana_value, max_total_mana_value]
                .into_iter()
                .flatten()
                .find_map(|value| f(value))
                .or_else(|| f(max)),
            Self::EachPlayerChooses { min, max, .. } => f(min).or_else(|| max.as_ref().and_then(f)),
            Self::CreateToken { count, base_pt, .. } => f(count).or_else(|| {
                base_pt
                    .as_deref()
                    .and_then(|(power, toughness)| f(power).or_else(|| f(toughness)))
            }),
            Self::WhenYouDo { x, .. }
            | Self::CreateDelayedTrigger { x, .. }
            | Self::CounterUnlessPays { x, .. } => x.as_deref().and_then(f),
            Self::PutCounters { amount, .. }
            | Self::Monstrosity { amount, .. }
            | Self::DealDamage { amount, .. }
            | Self::LoseLife { amount, .. }
            | Self::SetLifeTotal { amount, .. }
            | Self::GainLife { amount, .. }
            | Self::DrainLife { amount }
            | Self::AddMana { amount, .. }
            | Self::AddOneColorManaValue { amount, .. }
            | Self::AddManaCombination { amount, .. }
            | Self::AddSpellEntryCounters { amount, .. }
            | Self::MoveCounters { count: amount, .. }
            | Self::AdditionalStep { count: amount, .. }
            | Self::DrawCards { count: amount, .. }
            | Self::Discard { count: amount, .. }
            | Self::MillCards { count: amount, .. }
            | Self::Earthbend { count: amount, .. }
            | Self::Amass { count: amount, .. }
            | Self::Incubate { count: amount, .. }
            | Self::Endure { count: amount, .. }
            | Self::Fabricate { count: amount, .. }
            | Self::Scry { count: amount }
            | Self::Discover { value: amount }
            | Self::Surveil { count: amount }
            | Self::RemoveCounters { count: amount, .. }
            | Self::Connive { count: amount, .. }
            | Self::Repeat { count: amount, .. } => f(amount),
            Self::Train
            | Self::AddAnotherCounter { .. }
            | Self::ShareAbilities { .. }
            | Self::PutCountersFrom { .. }
            | Self::Sacrifice { .. }
            | Self::Tap { .. }
            | Self::Prepare { .. }
            | Self::Unprepare { .. }
            | Self::LinkExiled { .. }
            | Self::Unattach { .. }
            | Self::SetClassLevel(_)
            | Self::ChooseRingBearer { .. }
            | Self::Harness { .. }
            | Self::Solve { .. }
            | Self::UnlockDoor { .. }
            | Self::TurnFaceUp { .. }
            | Self::Suspect { .. }
            | Self::Unsuspect { .. }
            | Self::PhaseOut { .. }
            | Self::Untap { .. }
            | Self::RemoveAllCounters { .. }
            | Self::OptionalPayment { .. }
            | Self::CumulativeUpkeep { .. }
            | Self::ExchangeLifeTotals { .. }
            | Self::RevealTopCrossLoseLife { .. }
            | Self::TargetClause { .. }
            | Self::SelectTargetRequirement { .. }
            | Self::DiscardHand { .. }
            | Self::Destroy { .. }
            | Self::Airbend { .. }
            | Self::BecomePlotted { .. }
            | Self::AdditionalCombatPhase { .. }
            | Self::Paradigm
            | Self::Vote { .. }
            | Self::EachPlayerMay { .. }
            | Self::PayLifeBid { .. }
            | Self::ChooseValue { .. }
            | Self::ChooseDamageSource { .. }
            | Self::OpponentChoosesRevealed { .. }
            | Self::NameAndExileFromTargetPlayer { .. }
            | Self::ExileNamed { .. }
            | Self::SearchAndExileNamed { .. }
            | Self::OptionalManaPaymentX { .. }
            | Self::MayExileTriggeringWithSource
            | Self::ChooseExiledWithSource { .. }
            | Self::HaveAbilitiesOf { .. }
            | Self::TakeExtraTurn { .. }
            | Self::EndTheTurn
            | Self::LoseGame
            | Self::WinGame
            | Self::ControlPlayer { .. }
            | Self::Transform { .. }
            | Self::SetDayNight(_)
            | Self::ExileMeldPair { .. }
            | Self::MeldExiled { .. }
            | Self::GainControl { .. }
            | Self::ExchangeControl { .. }
            | Self::GrantPlay { .. }
            | Self::MayLookAtWhileExiled { .. }
            | Self::Remember { .. }
            | Self::RecordSourceChoice { .. }
            | Self::ExileLinked { .. }
            | Self::MayCast(_)
            | Self::ShuffleGraveyardIntoLibrary
            | Self::OwnerPutsIntoLibrary { .. }
            | Self::Reveal { .. }
            | Self::RevealUntil { .. }
            | Self::RevealHandDiscardChosen { .. }
            | Self::LookAt { .. }
            | Self::MayOnceEachTurn { .. }
            | Self::If { .. }
            | Self::RepeatWhile { .. }
            | Self::Counter { .. }
            | Self::RingTemptsYou
            | Self::Explore { .. }
            | Self::Enlist
            | Self::CreateEmblem { .. }
            | Self::Attach { .. }
            | Self::DistributeCountersToTappedOpponentCreatures { .. }
            | Self::ForPlayer { .. }
            | Self::ForEachColor { .. }
            | Self::RestoreController(_)
            | Self::BindColor { .. }
            | Self::BecomeMonarch { .. }
            | Self::ChangeSpeed { .. }
            | Self::VentureIntoTheDungeon
            | Self::EnterRoom { .. }
            | Self::OnNthResolutionThisTurn { .. }
            | Self::ManifestDread
            | Self::Cloak
            | Self::SeparatePiles { .. }
            | Self::ExileFaceDownPiles { .. }
            | Self::Investigate { .. }
            | Self::GiveGift { .. }
            | Self::Proliferate
            | Self::AddCounterOfEachKind { .. }
            | Self::RememberChoice { .. }
            | Self::FlipCoins { .. }
            | Self::RollDie { .. }
            | Self::RevealLibraryTop
            | Self::PutTopCardsInHand { .. }
            | Self::CopyTriggeringObject
            | Self::ChangeTarget { .. }
            | Self::OpenSealedPack
            | Self::Conjure { .. }
            | Self::Learn
            | Self::Fight { .. }
            | Self::ShuffleLibrary
            | Self::NoteManaTypeSpent
            | Self::ShuffleAndPlace { .. }
            | Self::ShuffleIntoLibrary { .. }
            | Self::ForEachTarget { .. }
            | Self::Simultaneously { .. }
            | Self::Sequence { .. }
            | Self::AddManaPerColor { .. }
            | Self::AddManaOfType { .. }
            | Self::DiscardCards { .. }
            | Self::May { .. }
            | Self::ChooseOne { .. } => None,
        }
    }

    /// The first amount in this program read from the objects that paid its
    /// cost. A pending ability publishes the current value, using last known
    /// information for a payer that has left the battlefield (CR 608.2h).
    pub fn paid_cost_amount(&self) -> Option<EffectValue> {
        if let Some(amount) =
            self.find_value(|v| v.context_reads().reads(ContextMask::PAID_COST).then_some(v))
        {
            return Some(amount.clone());
        }
        self.find_child_effect(Self::paid_cost_amount)
    }

    /// Whether this program reads its enclosing ability's resolution ordinal.
    pub fn reads_resolution_count(&self) -> bool {
        matches!(self, Self::OnNthResolutionThisTurn { .. })
            || self.any_child_effect(Self::reads_resolution_count)
    }

    /// Whether this program can make a permanent a creature.
    pub fn may_become_creature(&self) -> bool {
        match self {
            Self::ApplyContinuous { modification, .. } => modification.grants_creature_type(),
            Self::Move {
                entry_modifications,
                ..
            } => entry_modifications
                .iter()
                .any(Modification::grants_creature_type),
            _ => self.any_child_effect(Self::may_become_creature),
        }
    }

    /// Instructions within this resolution. Delayed and reflexive triggers
    /// inspect their programs when those abilities resolve.
    fn any_child_effect(&self, mut test: impl FnMut(&Effect) -> bool) -> bool {
        self.find_child_effect(|effect| test(effect).then_some(()))
            .is_some()
    }

    /// The first `Some` among this resolution's own instructions, in order.
    fn find_child_effect<'a, T>(&'a self, mut f: impl FnMut(&'a Effect) -> Option<T>) -> Option<T> {
        match self {
            Self::MayCast(window) => window
                .if_none_cast
                .iter()
                .chain(&window.after_cast)
                .find_map(f),
            Self::Repeat { effect, .. } | Self::OnNthResolutionThisTurn { effect, .. } => f(effect),
            Self::If {
                then, otherwise, ..
            }
            | Self::OptionalPayment {
                if_paid: then,
                if_declined: otherwise,
                ..
            }
            | Self::SelectObjects {
                effects: then,
                if_declined: otherwise,
                ..
            } => then.iter().chain(otherwise).find_map(f),
            Self::OptionalManaPaymentX {
                if_paid: effects, ..
            }
            | Self::ForEachTarget { effects }
            | Self::RepeatWhile { effects, .. }
            | Self::Simultaneously { effects }
            | Self::Sequence { effects }
            | Self::TargetClause { effects, .. }
            | Self::OwnerPutsIntoLibrary {
                if_top: effects, ..
            }
            | Self::ChooseDamageSource { effects }
            | Self::ForPlayer { effects, .. }
            | Self::ForEachColor { effects }
            | Self::EachPlayerMay { effects }
            | Self::Vote { effects, .. }
            | Self::EachPlayerChooses { effects, .. }
            | Self::OpponentChoosesRevealed { effects, .. }
            | Self::RevealUntil { effects, .. }
            | Self::ExileUntil { effects, .. }
            | Self::ChooseValue { effects, .. }
            | Self::May { effects }
            | Self::MayOnceEachTurn { effects } => effects.iter().find_map(f),
            Self::ChooseOne { options } => options.iter().flatten().find_map(f),
            // Delayed and reflexive programs resolve as their own abilities.
            Self::ApplyContinuous { .. }
            | Self::PutCounters { .. }
            | Self::Train
            | Self::ShareAbilities { .. }
            | Self::PutCountersFrom { .. }
            | Self::Sacrifice { .. }
            | Self::Move { .. }
            | Self::Tap { .. }
            | Self::Prepare { .. }
            | Self::Unprepare { .. }
            | Self::LinkExiled { .. }
            | Self::Unattach { .. }
            | Self::SetClassLevel(_)
            | Self::ChooseRingBearer { .. }
            | Self::Harness { .. }
            | Self::Solve { .. }
            | Self::UnlockDoor { .. }
            | Self::TurnFaceUp { .. }
            | Self::Suspect { .. }
            | Self::Unsuspect { .. }
            | Self::Monstrosity { .. }
            | Self::PhaseOut { .. }
            | Self::Untap { .. }
            | Self::RemoveAllCounters { .. }
            | Self::CreateTokenCopy { .. }
            | Self::BecomeCopy { .. }
            | Self::CumulativeUpkeep { .. }
            | Self::ExchangeLifeTotals { .. }
            | Self::RevealTopCrossLoseLife { .. }
            | Self::DrainLife { .. }
            | Self::MillCards { .. }
            | Self::SelectTargetRequirement { .. }
            | Self::Discard { .. }
            | Self::DiscardCards { .. }
            | Self::DiscardHand { .. }
            | Self::Destroy { .. }
            | Self::Airbend { .. }
            | Self::BecomePlotted { .. }
            | Self::AdditionalCombatPhase { .. }
            | Self::AdditionalStep { .. }
            | Self::Paradigm
            | Self::PayLifeBid { .. }
            | Self::NameAndExileFromTargetPlayer { .. }
            | Self::ExileNamed { .. }
            | Self::SearchAndExileNamed { .. }
            | Self::MayExileTriggeringWithSource
            | Self::ChooseExiledWithSource { .. }
            | Self::HaveAbilitiesOf { .. }
            | Self::TakeExtraTurn { .. }
            | Self::EndTheTurn
            | Self::LoseGame
            | Self::WinGame
            | Self::ControlPlayer { .. }
            | Self::Transform { .. }
            | Self::SetDayNight(_)
            | Self::ExileMeldPair { .. }
            | Self::MeldExiled { .. }
            | Self::GainControl { .. }
            | Self::ExchangeControl { .. }
            | Self::GrantPlay { .. }
            | Self::MayLookAtWhileExiled { .. }
            | Self::Remember { .. }
            | Self::RecordSourceChoice { .. }
            | Self::ExileLinked { .. }
            | Self::ShuffleGraveyardIntoLibrary
            | Self::Reveal { .. }
            | Self::RevealHandDiscardChosen { .. }
            | Self::LookAt { .. }
            | Self::WhenYouDo { .. }
            | Self::DealDamage { .. }
            | Self::Counter { .. }
            | Self::DrawCards { .. }
            | Self::Connive { .. }
            | Self::Explore { .. }
            | Self::LoseLife { .. }
            | Self::SetLifeTotal { .. }
            | Self::RingTemptsYou
            | Self::Enlist
            | Self::CreateEmblem { .. }
            | Self::CreateToken { .. }
            | Self::Amass { .. }
            | Self::Incubate { .. }
            | Self::Endure { .. }
            | Self::Fabricate { .. }
            | Self::Attach { .. }
            | Self::DistributeCountersToTappedOpponentCreatures { .. }
            | Self::RestoreController(_)
            | Self::BindColor { .. }
            | Self::CreateDelayedTrigger { .. }
            | Self::GainLife { .. }
            | Self::BecomeMonarch { .. }
            | Self::ChangeSpeed { .. }
            | Self::VentureIntoTheDungeon
            | Self::EnterRoom { .. }
            | Self::Scry { .. }
            | Self::Discover { .. }
            | Self::ManifestDread
            | Self::Cloak
            | Self::SeparatePiles { .. }
            | Self::ExileFaceDownPiles { .. }
            | Self::Surveil { .. }
            | Self::Investigate { .. }
            | Self::GiveGift { .. }
            | Self::Proliferate
            | Self::AddCounterOfEachKind { .. }
            | Self::RememberChoice { .. }
            | Self::FlipCoins { .. }
            | Self::RollDie { .. }
            | Self::RevealLibraryTop
            | Self::PutTopCardsInHand { .. }
            | Self::CopyTriggeringObject
            | Self::CopySpell { .. }
            | Self::ChangeTarget { .. }
            | Self::OpenSealedPack
            | Self::Conjure { .. }
            | Self::Learn
            | Self::CounterUnlessPays { .. }
            | Self::Earthbend { .. }
            | Self::AddMana { .. }
            | Self::AddOneColorManaValue { .. }
            | Self::AddManaCombination { .. }
            | Self::Fight { .. }
            | Self::ShuffleLibrary
            | Self::NoteManaTypeSpent
            | Self::ShuffleAndPlace { .. }
            | Self::ShuffleIntoLibrary { .. }
            | Self::RemoveCounters { .. }
            | Self::AddManaPerColor { .. }
            | Self::AddManaOfType { .. }
            | Self::AddSpellEntryCounters { .. }
            | Self::MoveCounters { .. }
            | Self::AddAnotherCounter { .. } => None,
        }
    }

    /// Walk the selectors a verb acts through, in field order, without allocating.
    fn find_selector<'a, T>(
        &'a self,
        mut f: impl FnMut(&'a ObjectSelector) -> Option<T>,
    ) -> Option<T> {
        match self {
            Effect::CreateDelayedTrigger { remember, .. } => remember.iter().find_map(f),
            Effect::MayCast(window) => match &window.from {
                CastFrom::Objects(selector) | CastFrom::CopiesOf(selector) => f(selector),
                _ => None,
            },
            Effect::PutCountersFrom { from, on, .. }
            | Effect::MoveCounters { from, to: on, .. }
            | Effect::Fight {
                first: from,
                second: on,
            } => f(from).or_else(|| f(on)),
            Effect::BecomeCopy { what, of, .. } => f(what).or_else(|| f(of)),
            Effect::Attach {
                attachment, what, ..
            } => f(attachment).or_else(|| f(what)),
            Effect::DealDamage { what, by, .. } => f(what).or_else(|| by.as_ref().and_then(f)),
            Effect::CopySpell { what, targets, .. } => f(what).or_else(|| match targets {
                CopyTargets::Each(selector) | CopyTargets::Set(selector) => f(selector),
                CopyTargets::MayChooseNew | CopyTargets::Keep => None,
            }),
            Effect::SelectObjects { from: selector, .. }
            | Effect::PutCounters { on: selector, .. }
            | Effect::AddCounterOfEachKind { what: selector }
            | Effect::AddAnotherCounter { what: selector, .. }
            | Effect::RememberChoice { on: selector }
            | Effect::AddSpellEntryCounters {
                spell: selector, ..
            }
            | Effect::Connive { what: selector, .. }
            | Effect::Explore { what: selector }
            | Effect::Endure { what: selector, .. }
            | Effect::CreateTokenCopy { of: selector, .. }
            | Effect::OpponentChoosesRevealed { from: selector, .. }
            | Effect::Vote {
                candidates: selector,
                ..
            }
            | Effect::EachPlayerChooses { from: selector, .. }
            | Effect::SearchAndExileNamed {
                named: selector, ..
            }
            | Effect::ApplyContinuous {
                affected: selector, ..
            }
            | Effect::ShareAbilities {
                among: selector, ..
            }
            | Effect::Sacrifice { what: selector, .. }
            | Effect::Transform { what: selector, .. }
            | Effect::ChangeTarget { what: selector, .. }
            | Effect::ShuffleAndPlace { what: selector, .. }
            | Effect::ShuffleIntoLibrary { what: selector, .. }
            | Effect::GrantPlay { what: selector, .. }
            | Effect::Prepare { what: selector }
            | Effect::Unprepare { what: selector }
            | Effect::LinkExiled { what: selector, .. }
            | Effect::ChooseRingBearer { what: selector }
            | Effect::Harness { what: selector }
            | Effect::Solve { what: selector }
            | Effect::UnlockDoor { what: selector, .. }
            | Effect::TurnFaceUp { what: selector }
            | Effect::Suspect { what: selector }
            | Effect::Unsuspect { what: selector }
            | Effect::Monstrosity { what: selector, .. }
            | Effect::PhaseOut { what: selector }
            | Effect::Tap { what: selector }
            | Effect::Untap { what: selector }
            | Effect::Unattach { what: selector }
            | Effect::Destroy { what: selector, .. }
            | Effect::Airbend { what: selector }
            | Effect::BecomePlotted { what: selector }
            | Effect::GainControl { what: selector, .. }
            | Effect::ExchangeControl { what: selector }
            | Effect::Counter { what: selector, .. }
            | Effect::CounterUnlessPays { what: selector, .. }
            | Effect::Earthbend { what: selector, .. }
            | Effect::DiscardCards { what: selector }
            | Effect::Reveal { what: selector }
            | Effect::LookAt { what: selector }
            | Effect::Remember { what: selector }
            | Effect::RecordSourceChoice { what: selector }
            | Effect::MayLookAtWhileExiled { what: selector, .. }
            | Effect::RemoveCounters { from: selector, .. }
            | Effect::RemoveAllCounters { from: selector, .. } => f(selector),
            Effect::CreateToken {
                attach_to,
                blocking,
                ..
            } => match attach_to {
                Some(AttachHost::Permanent(host)) => f(host),
                _ => None,
            }
            .or_else(|| blocking.as_ref().and_then(&mut f)),
            Effect::Move {
                what, attach_to, ..
            } => f(what).or_else(|| match attach_to {
                Some(AttachHost::Permanent(host)) => f(host),
                _ => None,
            }),
            Self::Train
            | Self::SetClassLevel(_)
            | Self::OptionalPayment { .. }
            | Self::CumulativeUpkeep { .. }
            | Self::ExchangeLifeTotals { .. }
            | Self::RevealTopCrossLoseLife { .. }
            | Self::DrainLife { .. }
            | Self::MillCards { .. }
            | Self::TargetClause { .. }
            | Self::SelectTargetRequirement { .. }
            | Self::DiscardHand { .. }
            | Self::AdditionalCombatPhase { .. }
            | Self::AdditionalStep { .. }
            | Self::Paradigm
            | Self::EachPlayerMay { .. }
            | Self::PayLifeBid { .. }
            | Self::ChooseValue { .. }
            | Self::ChooseDamageSource { .. }
            | Self::NameAndExileFromTargetPlayer { .. }
            | Self::ExileNamed { .. }
            | Self::OptionalManaPaymentX { .. }
            | Self::MayExileTriggeringWithSource
            | Self::ChooseExiledWithSource { .. }
            | Self::HaveAbilitiesOf { .. }
            | Self::TakeExtraTurn { .. }
            | Self::EndTheTurn
            | Self::LoseGame
            | Self::WinGame
            | Self::ControlPlayer { .. }
            | Self::SetDayNight(_)
            | Self::ExileMeldPair { .. }
            | Self::MeldExiled { .. }
            | Self::ExileLinked { .. }
            | Self::ShuffleGraveyardIntoLibrary
            | Self::OwnerPutsIntoLibrary { .. }
            | Self::RevealUntil { .. }
            | Self::ExileUntil { .. }
            | Self::RevealHandDiscardChosen { .. }
            | Self::MayOnceEachTurn { .. }
            | Self::WhenYouDo { .. }
            | Self::If { .. }
            | Self::RepeatWhile { .. }
            | Self::DrawCards { .. }
            | Self::LoseLife { .. }
            | Self::SetLifeTotal { .. }
            | Self::RingTemptsYou
            | Self::Enlist
            | Self::CreateEmblem { .. }
            | Self::Amass { .. }
            | Self::Incubate { .. }
            | Self::Fabricate { .. }
            | Self::DistributeCountersToTappedOpponentCreatures { .. }
            | Self::ForPlayer { .. }
            | Self::ForEachColor { .. }
            | Self::RestoreController(_)
            | Self::BindColor { .. }
            | Self::GainLife { .. }
            | Self::BecomeMonarch { .. }
            | Self::ChangeSpeed { .. }
            | Self::VentureIntoTheDungeon
            | Self::EnterRoom { .. }
            | Self::Repeat { .. }
            | Self::OnNthResolutionThisTurn { .. }
            | Self::Scry { .. }
            | Self::Discover { .. }
            | Self::ManifestDread
            | Self::Cloak
            | Self::SeparatePiles { .. }
            | Self::ExileFaceDownPiles { .. }
            | Self::Surveil { .. }
            | Self::Investigate { .. }
            | Self::GiveGift { .. }
            | Self::Proliferate
            | Self::FlipCoins { .. }
            | Self::RollDie { .. }
            | Self::RevealLibraryTop
            | Self::PutTopCardsInHand { .. }
            | Self::CopyTriggeringObject
            | Self::OpenSealedPack
            | Self::Conjure { .. }
            | Self::Learn
            | Self::May { .. }
            | Self::ChooseOne { .. }
            | Self::AddMana { .. }
            | Self::AddOneColorManaValue { .. }
            | Self::AddManaCombination { .. }
            | Self::ShuffleLibrary
            | Self::NoteManaTypeSpent
            | Self::ForEachTarget { .. }
            | Self::Simultaneously { .. }
            | Self::Sequence { .. }
            | Self::AddManaPerColor { .. }
            | Self::AddManaOfType { .. }
            | Self::Discard { .. } => None,
        }
    }

    fn find_player_selector<'a, T>(
        &'a self,
        mut f: impl FnMut(&'a PlayerSelector) -> Option<T>,
    ) -> Option<T> {
        match self {
            Self::Discard { who, .. }
            | Self::DiscardHand { who }
            | Self::DrawCards { who, .. }
            | Self::TakeExtraTurn { who, .. }
            | Self::Sacrifice { who, .. }
            | Self::ExchangeLifeTotals { with: who }
            | Self::RevealTopCrossLoseLife { players: who }
            | Self::MillCards { player: who, .. }
            | Self::ExileUntil { player: who, .. }
            | Self::LoseLife { player: who, .. }
            | Self::GainLife { who, .. }
            | Self::SetLifeTotal { who, .. }
            | Self::BecomeMonarch { player: who, .. }
            | Self::Attach {
                to_player: Some(who),
                ..
            }
            | Self::ChangeSpeed { player: who, .. }
            | Self::ForPlayer { player: who, .. }
            | Self::GainControl { player: who, .. }
            | Self::SearchAndExileNamed { player: who, .. }
            | Self::ShuffleIntoLibrary { player: who, .. }
            | Self::ControlPlayer { player: who, .. }
            | Self::EachPlayerChooses { chooser: who, .. }
            | Self::ExileLinked { player: who, .. }
            | Self::RevealHandDiscardChosen { player: who, .. }
            | Self::NameAndExileFromTargetPlayer { player: who, .. }
            | Self::ExileNamed { player: who, .. } => f(who),
            Self::CreateToken {
                attach_to: Some(AttachHost::Player(player)),
                ..
            } => f(player),
            Self::Move {
                attacking_player,
                under,
                attach_to,
                ..
            } => attacking_player
                .iter()
                .chain(match under {
                    Some(EntersUnder::Player(who)) => Some(who),
                    Some(EntersUnder::Owner) | None => None,
                })
                .find_map(&mut f)
                .or_else(|| match attach_to {
                    Some(AttachHost::Player(player)) => f(player),
                    _ => None,
                }),
            Self::ApplyContinuous {
                modification: Modification::AttackRequirement(defender),
                ..
            } => match defender.as_ref() {
                crate::effect::RequiredDefender::Player(who) => f(who),
                crate::effect::RequiredDefender::Object(_)
                | crate::effect::RequiredDefender::Exact(_) => None,
            },
            Self::ApplyContinuous { .. }
            | Self::PutCounters { .. }
            | Self::Train
            | Self::VentureIntoTheDungeon
            | Self::EnterRoom { .. }
            | Self::ShareAbilities { .. }
            | Self::PutCountersFrom { .. }
            | Self::Tap { .. }
            | Self::Prepare { .. }
            | Self::Unprepare { .. }
            | Self::LinkExiled { .. }
            | Self::Unattach { .. }
            | Self::SetClassLevel(_)
            | Self::ChooseRingBearer { .. }
            | Self::Harness { .. }
            | Self::Solve { .. }
            | Self::UnlockDoor { .. }
            | Self::TurnFaceUp { .. }
            | Self::Suspect { .. }
            | Self::Unsuspect { .. }
            | Self::Monstrosity { .. }
            | Self::PhaseOut { .. }
            | Self::Untap { .. }
            | Self::RemoveAllCounters { .. }
            | Self::CreateTokenCopy { .. }
            | Self::BecomeCopy { .. }
            | Self::OptionalPayment { .. }
            | Self::CumulativeUpkeep { .. }
            | Self::DrainLife { .. }
            | Self::SelectObjects { .. }
            | Self::TargetClause { .. }
            | Self::SelectTargetRequirement { .. }
            | Self::DiscardCards { .. }
            | Self::Destroy { .. }
            | Self::Airbend { .. }
            | Self::BecomePlotted { .. }
            | Self::AdditionalCombatPhase { .. }
            | Self::AdditionalStep { .. }
            | Self::Paradigm
            | Self::EachPlayerMay { .. }
            | Self::PayLifeBid { .. }
            | Self::ChooseValue { .. }
            | Self::ChooseDamageSource { .. }
            | Self::OpponentChoosesRevealed { .. }
            | Self::OptionalManaPaymentX { .. }
            | Self::MayExileTriggeringWithSource
            | Self::ChooseExiledWithSource { .. }
            | Self::HaveAbilitiesOf { .. }
            | Self::EndTheTurn
            | Self::ForEachColor { .. }
            | Self::LoseGame
            | Self::WinGame
            | Self::Transform { .. }
            | Self::SetDayNight(_)
            | Self::ExileMeldPair { .. }
            | Self::MeldExiled { .. }
            | Self::ExchangeControl { .. }
            | Self::GrantPlay { .. }
            | Self::MayLookAtWhileExiled { .. }
            | Self::Remember { .. }
            | Self::RecordSourceChoice { .. }
            | Self::MayCast(_)
            | Self::ShuffleGraveyardIntoLibrary
            | Self::OwnerPutsIntoLibrary { .. }
            | Self::Reveal { .. }
            | Self::LookAt { .. }
            | Self::RevealUntil { .. }
            | Self::MayOnceEachTurn { .. }
            | Self::WhenYouDo { .. }
            | Self::If { .. }
            | Self::RepeatWhile { .. }
            | Self::DealDamage { .. }
            | Self::Counter { .. }
            | Self::Connive { .. }
            | Self::RingTemptsYou
            | Self::Explore { .. }
            | Self::Enlist
            | Self::CreateEmblem { .. }
            | Self::CreateToken { .. }
            | Self::Amass { .. }
            | Self::Incubate { .. }
            | Self::Endure { .. }
            | Self::Fabricate { .. }
            | Self::Attach { .. }
            | Self::DistributeCountersToTappedOpponentCreatures { .. }
            | Self::RestoreController(_)
            | Self::BindColor { .. }
            | Self::CreateDelayedTrigger { .. }
            | Self::Repeat { .. }
            | Self::OnNthResolutionThisTurn { .. }
            | Self::Scry { .. }
            | Self::Discover { .. }
            | Self::ManifestDread
            | Self::Cloak
            | Self::SeparatePiles { .. }
            | Self::ExileFaceDownPiles { .. }
            | Self::Surveil { .. }
            | Self::Investigate { .. }
            | Self::GiveGift { .. }
            | Self::Proliferate
            | Self::AddCounterOfEachKind { .. }
            | Self::RememberChoice { .. }
            | Self::FlipCoins { .. }
            | Self::RollDie { .. }
            | Self::RevealLibraryTop
            | Self::PutTopCardsInHand { .. }
            | Self::CopyTriggeringObject
            | Self::CopySpell { .. }
            | Self::ChangeTarget { .. }
            | Self::OpenSealedPack
            | Self::Conjure { .. }
            | Self::Learn
            | Self::May { .. }
            | Self::ChooseOne { .. }
            | Self::CounterUnlessPays { .. }
            | Self::Earthbend { .. }
            | Self::AddMana { .. }
            | Self::AddOneColorManaValue { .. }
            | Self::AddManaCombination { .. }
            | Self::Fight { .. }
            | Self::ShuffleLibrary
            | Self::NoteManaTypeSpent
            | Self::ShuffleAndPlace { .. }
            | Self::RemoveCounters { .. }
            | Self::ForEachTarget { .. }
            | Self::Simultaneously { .. }
            | Self::Sequence { .. }
            | Self::AddManaPerColor { .. }
            | Self::AddManaOfType { .. }
            | Self::AddSpellEntryCounters { .. }
            | Self::MoveCounters { .. }
            | Self::Vote { .. }
            | Self::AddAnotherCounter { .. } => None,
        }
    }

    /// The choice a `Chosen` selector asks of the resolving player, if the
    /// verb has one; an optional `Sacrifice` or `Attach` lets them decline.
    pub fn chosen(&self) -> Option<(&ObjectClause, Option<&Except>, bool)> {
        fn chosen(selector: &ObjectSelector) -> Option<(&ObjectClause, Option<&Except>)> {
            match selector {
                ObjectSelector::Chosen { clause, except } => Some((clause, except.as_ref())),
                _ => None,
            }
        }
        // A `Move`'s `attach_to` host is chosen as the card enters (CR 303.4f,
        // 301.5c), not before the move, so only `what` is chosen first.
        let (clause, except) = match self {
            Effect::Move { what, .. } => chosen(what)?,
            _ => self.find_selector(chosen)?,
        };
        let optional = matches!(
            self,
            Effect::Sacrifice { optional: true, .. }
                | Effect::Attach { optional: true, .. }
                | Effect::Move { optional: true, .. }
        );
        Some((clause, except, optional))
    }

    /// One immediate mana output per option, preserving the authored color order.
    pub fn mana_choice(outputs: impl IntoIterator<Item = Mana>) -> Self {
        Self::ChooseOne {
            options: outputs
                .into_iter()
                .map(|mana| vec![Self::add_mana(mana)])
                .collect(),
        }
    }

    pub fn any_color_mana() -> Self {
        Self::mana_choice(["W", "U", "B", "R", "G"].map(Mana::parse))
    }

    /// "Add one mana of any color": one option per color, W through G, each
    /// restricted to `spend` when set (CR 106.6).
    pub fn one_mana_of_any_color(spend: Option<ManaRestriction>) -> Self {
        Self::mana_choice((0..5).map(|slot| {
            let mut amounts = [0; 6];
            amounts[slot] = 1;
            match &spend {
                Some(spend) => Mana::restricted_to(spend.clone(), amounts),
                None => Mana {
                    mana: amounts,
                    ..Mana::default()
                },
            }
        }))
    }

    /// A clause that only chooses its target; later instructions read it.
    pub fn declare_target(requirement: TargetRequirement) -> Self {
        Effect::TargetClause {
            requirement: Box::new(requirement),
            effects: Vec::new(),
        }
    }

    /// "another target [spec]": one target other than the source.
    pub fn another_target(spec: TargetSpec, effects: Vec<Effect>) -> Self {
        Effect::TargetClause {
            requirement: Box::new(TargetRequirement {
                another: true,
                ..TargetRequirement::one(spec)
            }),
            effects,
        }
    }

    /// "[affected] [modification] until end of turn."
    pub fn until_end_of_turn(
        affected: ObjectSelector,
        modification: Modification<EffectValue>,
    ) -> Self {
        Effect::ApplyContinuous {
            affected,
            modification,
            duration: EffectDuration::EndOfTurn,
        }
    }

    /// "[Affected] gets +P/+T and gains [keyword] until end of turn."
    pub fn pump_and_grant_until_end_of_turn(
        affected: ObjectSelector,
        power: i32,
        toughness: i32,
        keyword: Keyword,
    ) -> Vec<Self> {
        vec![
            Self::until_end_of_turn(affected.clone(), Modification::pump(power, toughness)),
            Self::until_end_of_turn(
                affected,
                Modification::AddKeywords(Keywords::of(&[keyword])),
            ),
        ]
    }

    /// Gain control of target creature until end of turn, untap it, and
    /// grant it haste until end of turn (Act of Treason).
    pub fn gain_control_untap_and_grant_haste() -> Vec<Self> {
        let creature = ObjectSelector::target(TargetSpec::creature());
        vec![
            Self::GainControl {
                player: PlayerSelector::You,
                what: creature.clone(),
                duration: EffectDuration::EndOfTurn,
            },
            Self::untap(creature.clone()),
            Self::until_end_of_turn(
                creature,
                Modification::AddKeywords(Keywords::of(&[Keyword::Haste])),
            ),
        ]
    }

    /// A continuous effect with no stated duration.
    pub fn indefinitely(affected: ObjectSelector, modification: Modification<EffectValue>) -> Self {
        Effect::ApplyContinuous {
            affected,
            modification,
            duration: EffectDuration::Indefinite,
        }
    }

    /// Whether this instruction could add mana as it resolves (CR 605.1a).
    /// Delayed and reflexive programs are their own abilities.
    pub(crate) fn could_add_mana(&self) -> bool {
        matches!(
            self,
            Self::AddMana { .. }
                | Self::AddOneColorManaValue { .. }
                | Self::AddManaCombination { .. }
                | Self::AddManaPerColor { .. }
                | Self::AddManaOfType { .. }
        ) || self
            .find_child_effect(|effect| effect.could_add_mana().then_some(()))
            .is_some()
    }

    /// Whether this instruction or a child could move a card to or from a
    /// library (CR 605.1a). `selected_in_library` says what `Selected` and
    /// `Unselected` name here. Exhaustive so a new variant must be classified.
    pub(crate) fn moves_library_card(&self, selected_in_library: bool) -> bool {
        let in_library = |what: &ObjectSelector| what.names_library(selected_in_library);
        let (moves, selected_in_library) = match self {
            Self::MillCards { .. }
            | Self::DrawCards { .. }
            | Self::Connive { .. }
            | Self::Explore { .. }
            | Self::Learn
            | Self::ManifestDread
            | Self::Cloak
            | Self::SeparatePiles { .. }
            | Self::ExileFaceDownPiles { .. }
            | Self::Surveil { .. }
            | Self::PutTopCardsInHand { .. }
            | Self::NameAndExileFromTargetPlayer { .. }
            | Self::ExileNamed { .. }
            | Self::SearchAndExileNamed { .. }
            | Self::ShuffleGraveyardIntoLibrary
            | Self::OwnerPutsIntoLibrary { .. }
            | Self::ShuffleAndPlace { .. }
            | Self::ShuffleIntoLibrary { .. }
            | Self::ExileUntil { .. } => (true, selected_in_library),
            Self::Move { what, to, .. } => (
                *to == ZoneType::Library || in_library(what),
                selected_in_library,
            ),
            Self::ExileLinked { zone, .. } => (*zone == ZoneType::Library, selected_in_library),
            Self::MayCast(window) => (
                match &window.from {
                    CastFrom::LibraryTop
                    | CastFrom::LookLibraryTop(_)
                    | CastFrom::EachLibraryTop
                    | CastFrom::UntilNonland
                    | CastFrom::Cascade => true,
                    CastFrom::Objects(what) | CastFrom::CopiesOf(what) => in_library(what),
                    CastFrom::Hand
                    | CastFrom::Graveyard
                    | CastFrom::ExiledWithCounter { .. }
                    | CastFrom::ExiledWithSource { .. } => false,
                },
                selected_in_library,
            ),
            Self::SelectObjects { from, .. } => (false, in_library(from)),
            // Revealed cards stay in the library until a child moves them.
            Self::RevealUntil { .. } => (false, true),
            Self::OptionalPayment { cost, .. } => (cost.moves_library_card(), selected_in_library),
            Self::CounterUnlessPays { cost, .. } => {
                (cost.moves_library_card(), selected_in_library)
            }
            Self::ApplyContinuous { .. }
            | Self::PutCounters { .. }
            | Self::Train
            | Self::ShareAbilities { .. }
            | Self::PutCountersFrom { .. }
            | Self::Sacrifice { .. }
            | Self::Tap { .. }
            | Self::Prepare { .. }
            | Self::Unprepare { .. }
            | Self::LinkExiled { .. }
            | Self::Unattach { .. }
            | Self::SetClassLevel(_)
            | Self::ChooseRingBearer { .. }
            | Self::Harness { .. }
            | Self::Solve { .. }
            | Self::UnlockDoor { .. }
            | Self::TurnFaceUp { .. }
            | Self::Suspect { .. }
            | Self::Unsuspect { .. }
            | Self::Monstrosity { .. }
            | Self::PhaseOut { .. }
            | Self::Untap { .. }
            | Self::RemoveAllCounters { .. }
            | Self::CreateTokenCopy { .. }
            | Self::BecomeCopy { .. }
            | Self::CumulativeUpkeep { .. }
            | Self::ExchangeLifeTotals { .. }
            | Self::RevealTopCrossLoseLife { .. }
            | Self::DrainLife { .. }
            | Self::TargetClause { .. }
            | Self::SelectTargetRequirement { .. }
            | Self::Discard { .. }
            | Self::DiscardCards { .. }
            | Self::DiscardHand { .. }
            | Self::Destroy { .. }
            | Self::Airbend { .. }
            | Self::OpenSealedPack
            | Self::Conjure { .. }
            | Self::BecomePlotted { .. }
            | Self::AdditionalCombatPhase { .. }
            | Self::AdditionalStep { .. }
            | Self::Paradigm
            | Self::EachPlayerMay { .. }
            | Self::PayLifeBid { .. }
            | Self::ChooseValue { .. }
            | Self::ChooseDamageSource { .. }
            | Self::OpponentChoosesRevealed { .. }
            | Self::Vote { .. }
            | Self::EachPlayerChooses { .. }
            | Self::OptionalManaPaymentX { .. }
            | Self::MayExileTriggeringWithSource
            | Self::ChooseExiledWithSource { .. }
            | Self::HaveAbilitiesOf { .. }
            | Self::TakeExtraTurn { .. }
            | Self::EndTheTurn
            | Self::LoseGame
            | Self::WinGame
            | Self::ControlPlayer { .. }
            | Self::Transform { .. }
            | Self::SetDayNight(_)
            | Self::ExileMeldPair { .. }
            | Self::MeldExiled { .. }
            | Self::GainControl { .. }
            | Self::ExchangeControl { .. }
            | Self::GrantPlay { .. }
            | Self::MayLookAtWhileExiled { .. }
            | Self::Remember { .. }
            | Self::RecordSourceChoice { .. }
            | Self::Reveal { .. }
            | Self::RevealHandDiscardChosen { .. }
            | Self::LookAt { .. }
            | Self::MayOnceEachTurn { .. }
            | Self::WhenYouDo { .. }
            | Self::If { .. }
            | Self::RepeatWhile { .. }
            | Self::DealDamage { .. }
            | Self::Counter { .. }
            | Self::LoseLife { .. }
            | Self::SetLifeTotal { .. }
            | Self::RingTemptsYou
            | Self::Enlist
            | Self::CreateEmblem { .. }
            | Self::CreateToken { .. }
            | Self::Amass { .. }
            | Self::Incubate { .. }
            | Self::Endure { .. }
            | Self::Fabricate { .. }
            | Self::Attach { .. }
            | Self::DistributeCountersToTappedOpponentCreatures { .. }
            | Self::ForPlayer { .. }
            | Self::ForEachColor { .. }
            | Self::RestoreController(_)
            | Self::BindColor { .. }
            | Self::CreateDelayedTrigger { .. }
            | Self::GainLife { .. }
            | Self::BecomeMonarch { .. }
            | Self::ChangeSpeed { .. }
            | Self::VentureIntoTheDungeon
            | Self::EnterRoom { .. }
            | Self::Repeat { .. }
            | Self::OnNthResolutionThisTurn { .. }
            | Self::Scry { .. }
            | Self::Discover { .. }
            | Self::Investigate { .. }
            | Self::GiveGift { .. }
            | Self::Proliferate
            | Self::AddCounterOfEachKind { .. }
            | Self::RememberChoice { .. }
            | Self::FlipCoins { .. }
            | Self::RollDie { .. }
            | Self::RevealLibraryTop
            | Self::CopyTriggeringObject
            | Self::CopySpell { .. }
            | Self::ChangeTarget { .. }
            | Self::May { .. }
            | Self::ChooseOne { .. }
            | Self::Earthbend { .. }
            | Self::AddMana { .. }
            | Self::AddOneColorManaValue { .. }
            | Self::AddManaCombination { .. }
            | Self::Fight { .. }
            | Self::ShuffleLibrary
            | Self::NoteManaTypeSpent
            | Self::RemoveCounters { .. }
            | Self::ForEachTarget { .. }
            | Self::Simultaneously { .. }
            | Self::Sequence { .. }
            | Self::AddManaPerColor { .. }
            | Self::AddManaOfType { .. }
            | Self::AddSpellEntryCounters { .. }
            | Self::MoveCounters { .. }
            | Self::AddAnotherCounter { .. } => (false, selected_in_library),
        };
        moves
            || self
                .find_child_effect(|effect| {
                    effect.moves_library_card(selected_in_library).then_some(())
                })
                .is_some()
    }

    /// The spec of this instruction's targeting clause: its own, or the one
    /// its first declaring selector states.
    pub fn declared_target(&self) -> Option<&TargetSpec> {
        if let Some(spec) = self
            .find_selector(ObjectSelector::declared_target)
            .or_else(|| self.find_player_selector(PlayerSelector::declared_target))
        {
            return Some(spec);
        }
        match self {
            Effect::TargetClause { requirement, .. } => Some(&requirement.spec),
            Effect::OwnerPutsIntoLibrary { target, .. } => target.as_deref(),
            _ => self.find_child_effect(Effect::declared_target),
        }
    }

    /// Whether this instruction or a child acts on a chosen target.
    pub fn reads_target(&self) -> bool {
        if self
            .find_selector(|selector| selector.reads_target().then_some(()))
            .or_else(|| self.find_player_selector(|player| player.reads_target().then_some(())))
            .is_some()
        {
            return true;
        }
        match self {
            Effect::TargetClause { .. } | Effect::OwnerPutsIntoLibrary { .. } => true,
            _ => self
                .find_child_effect(|effect| effect.reads_target().then_some(()))
                .is_some(),
        }
    }

    // -----------------------------------------------------------------------
    // Constructors that keep card definitions readable.

    /// "Put `amount` [kind] counters on [on]."
    pub fn put_counters(
        on: ObjectSelector,
        kind: CounterKind,
        amount: impl Into<EffectValue>,
    ) -> Self {
        Effect::PutCounters {
            on,
            kind,
            amount: amount.into(),
        }
    }

    /// "Remove [count] counters from [from]" (any kinds), or with
    /// `optional` "remove up to [count]".
    pub fn remove_counters(
        from: ObjectSelector,
        count: impl Into<EffectValue>,
        optional: bool,
    ) -> Self {
        Effect::RemoveCounters {
            from,
            count: count.into(),
            optional,
            chosen: None,
        }
    }

    /// "Remove a [kind] counter from [from]."
    pub fn remove_counter(from: ObjectSelector, kind: CounterKind) -> Self {
        Effect::RemoveCounters {
            from,
            count: EffectValue::Fixed(1),
            optional: false,
            chosen: Some(kind),
        }
    }

    /// "Double the number of each kind of counter on [on]."
    pub fn double_counters(on: ObjectSelector) -> Self {
        Effect::PutCountersFrom {
            from: on.clone(),
            on,
            kind: None,
        }
    }

    /// The creatures targeted by the first and second clauses fight.
    pub fn fight_last_target() -> Self {
        Self::Fight {
            first: ObjectSelector::ClauseTarget(0),
            second: ObjectSelector::ClauseTarget(1),
        }
    }

    /// "Each player sacrifices `count` [predicate] permanents of their
    /// choice", then `then`, whose "if you do" reads what the resolving
    /// player sacrificed.
    pub fn each_player_sacrifices(
        predicate: CardPredicate,
        count: impl Into<EffectValue>,
        then: Vec<Effect>,
    ) -> Self {
        let count = count.into();
        let mut effects = vec![Effect::Sacrifice {
            who: PlayerSelector::EachPlayer,
            what: ObjectSelector::Selected,
            optional: false,
            exploit: false,
        }];
        effects.extend(then);
        Effect::EachPlayerChooses {
            from: ObjectSelector::each(ObjectClause::permanent(predicate)),
            own: true,
            starting_with_you: false,
            chooser: PlayerSelector::EachPlayer,
            by_you: false,
            per_chooser: false,
            min: count.clone(),
            max: Some(count),
            max_total_power: None,
            greatest: None,
            card_types: Box::default(),
            subtypes: None,
            effects,
        }
    }

    /// "Take an extra turn after this one."
    pub fn take_extra_turn() -> Self {
        Effect::TakeExtraTurn {
            who: PlayerSelector::You,
            during: Vec::new(),
        }
    }

    /// "Sacrifice this."
    pub fn sacrifice_this() -> Self {
        Effect::Sacrifice {
            who: PlayerSelector::You,
            what: ObjectSelector::This,
            optional: false,
            exploit: false,
        }
    }

    /// "Sacrifice a [predicate]."
    pub fn sacrifice(predicate: CardPredicate) -> Self {
        Effect::Sacrifice {
            who: PlayerSelector::You,
            what: ObjectSelector::chosen(predicate),
            optional: false,
            exploit: false,
        }
    }

    /// "You may sacrifice [another] [predicate]."
    pub fn may_sacrifice(predicate: CardPredicate, another: bool) -> Self {
        Effect::Sacrifice {
            who: PlayerSelector::You,
            what: ObjectSelector::Chosen {
                clause: Box::new(ObjectClause::permanent_you_control(predicate)),
                except: another.then_some(Except::This),
            },
            optional: true,
            exploit: false,
        }
    }

    /// "Destroy [what]."
    pub fn destroy(what: ObjectSelector) -> Self {
        Effect::Destroy {
            what,
            cant_regenerate: false,
        }
    }

    /// "Deal [amount] damage to [what]."
    pub fn deal_damage(amount: impl Into<EffectValue>, what: ObjectSelector) -> Self {
        Effect::DealDamage {
            amount: amount.into(),
            what,
            by: None,
            excess_to_controller: false,
            cant_be_prevented: false,
        }
    }

    /// "Exile the top `count` cards of your library. You may play them
    /// [`until`]."
    pub fn exile_top_to_play(count: impl Into<EffectValue>, until: PlayDuration) -> Vec<Self> {
        vec![
            Self::exile(ObjectSelector::LibraryTop(Box::new(count.into()))),
            Self::GrantPlay {
                what: ObjectSelector::Moved,
                until,
                terms: Box::new(PlayTerms {
                    play_lands: true,
                    ..PlayTerms::default()
                }),
                to_owner: false,
                keyword: None,
            },
        ]
    }

    /// Copy the next matching spell its controller casts this turn.
    pub fn copy_next_spell_this_turn(predicate: CardPredicate) -> Self {
        Self::CreateDelayedTrigger {
            intervening_if: None,
            remember: None,
            x: None,
            event: DelayedEvent::Whenever(Box::new(TriggerCondition::casts(Actor::You, predicate))),
            frequency: DelayedFrequency::Once,
            expiry: DelayedExpiry::ThisTurn,
            program: vec![Self::CopyTriggeringObject].into(),
        }
    }

    /// Choose a permanent you control matching `predicate` and record it in
    /// this frame's `remembered` set.
    pub fn remember_chosen(predicate: CardPredicate) -> Self {
        Effect::Remember {
            what: ObjectSelector::chosen(predicate),
        }
    }

    /// "You gain [amount] life."
    pub fn gain_life(amount: impl Into<EffectValue>) -> Self {
        Effect::GainLife {
            who: PlayerSelector::You,
            amount: amount.into(),
        }
    }

    /// Choose a subset, then run its selected or empty branch with the rest
    /// of the pool bound to `Unselected`.
    pub fn select_cards(
        from: ObjectSelector,
        predicate: CardPredicate,
        min: usize,
        max: EffectValue,
        effects: Vec<Effect>,
        if_declined: Vec<Effect>,
    ) -> Self {
        Self::SelectObjects {
            from,
            predicate: Box::new(predicate),
            min,
            max,
            effects,
            if_declined,
            may: false,
            distinct_names: false,
            distinct_powers: false,
            random: false,
            max_mana_value: None,
            max_total_mana_value: None,
            exact_mana_value: None,
            slots: Vec::new(),
            slot_per_color: false,
        }
    }

    /// Search a library subset, run its selected branch, then shuffle even
    /// on failure to find. The runtime announces completion after that scope.
    pub fn search_library(
        predicate: CardPredicate,
        max: EffectValue,
        effects: Vec<Effect>,
    ) -> Self {
        Self::library_search(predicate, 0, max, effects)
    }

    /// "Search your library for up to `max` [predicate] cards with different
    /// names": `search_library` whose selection admits one card per name.
    pub fn search_distinct_names(
        predicate: CardPredicate,
        max: EffectValue,
        effects: Vec<Effect>,
    ) -> Self {
        let mut search = Self::search_library(predicate, max, effects);
        if let Effect::SelectObjects { distinct_names, .. } = &mut search {
            *distinct_names = true;
        }
        search
    }

    /// A search for an unrestricted card must find one in a nonempty library.
    pub fn search_for_card(destination: ZoneType) -> Self {
        Self::library_search(
            CardPredicate::default(),
            1,
            1.into(),
            vec![Self::zone_move(
                ObjectSelector::Selected,
                destination,
                destination == ZoneType::Hand,
            )],
        )
    }

    fn library_search(
        predicate: CardPredicate,
        min: usize,
        max: EffectValue,
        mut effects: Vec<Effect>,
    ) -> Self {
        effects.push(Effect::ShuffleLibrary);
        Effect::select_cards(
            ObjectSelector::Zone(ZoneType::Library),
            predicate,
            min,
            max,
            effects,
            vec![Effect::ShuffleLibrary],
        )
    }

    /// Select private hand cards as one subset, then discard them together.
    /// The selected child retains its bindings through any subsequent question.
    pub fn may_discard(up_to: usize, then: Vec<Effect>) -> Self {
        // `then` runs only when a card was chosen, so it needs no "if you do".
        let mut effects = vec![Self::DiscardCards {
            what: ObjectSelector::Selected,
        }];
        effects.extend(then);
        Effect::select_cards(
            ObjectSelector::Zone(ZoneType::Hand),
            CardPredicate::default(),
            0,
            EffectValue::Fixed(up_to as i32),
            effects,
            Vec::new(),
        )
    }

    /// Discard up to `count` distinct cards at random from the given hand
    /// in one batch (CR 701.9a–b).
    pub fn discard_at_random(from: ObjectSelector, count: impl Into<EffectValue>) -> Self {
        Effect::SelectObjects {
            may: false,
            distinct_names: false,
            distinct_powers: false,
            random: true,
            from,
            predicate: Box::new(CardPredicate::default()),
            max_mana_value: None,
            max_total_mana_value: None,
            exact_mana_value: None,
            slots: Vec::new(),
            min: 1,
            max: count.into(),
            effects: vec![Self::DiscardCards {
                what: ObjectSelector::Selected,
            }],
            if_declined: Vec::new(),
            slot_per_color: false,
        }
    }

    /// "Look at the top `look` cards of your library. [take] up to `max`
    /// [predicate] cards from among them. Put the rest [rest] of your
    /// library": a selection from the library's top whose unchosen cards
    /// move to `rest` whether or not any card is chosen. `min` makes the
    /// choice mandatory while a card qualifies.
    pub fn look_at_top(
        look: impl Into<EffectValue>,
        predicate: CardPredicate,
        min: usize,
        max: usize,
        take: Effect,
        rest: LibraryEnd,
    ) -> Self {
        let rest = Self::put_in_library(ObjectSelector::Unselected, rest);
        Effect::select_cards(
            ObjectSelector::LibraryTop(Box::new(look.into())),
            predicate,
            min,
            EffectValue::Fixed(max as i32),
            vec![take, rest.clone()],
            vec![rest],
        )
    }

    /// "Discard up to N cards, then draw for each card discarded this way."
    pub fn discard_draw(up_to: usize, per_card: usize) -> Self {
        Self::may_discard(
            up_to,
            vec![Effect::draw_cards(ObjectSelector::CardsThisWay.count()); per_card],
        )
    }

    pub fn connive(what: ObjectSelector) -> Self {
        Self::Connive {
            what,
            count: 1.into(),
        }
    }

    /// "Discard a card."
    pub fn discard() -> Self {
        Effect::Discard {
            who: PlayerSelector::You,
            count: 1.into(),
        }
    }

    /// Empower Jace N (CR 701.71a). Both instructions resolve in the same frame,
    /// so the choice sees all tokens actually created by replacement effects.
    pub fn empower_jace(amount: impl Into<EffectValue>) -> Vec<Self> {
        let jace = CardPredicate::default().with(|fields| {
            fields.card_type = Some(super::card::CardType::Planeswalker);
            fields.subtype = Some("Jace".into());
            fields.token = true;
        });
        vec![
            Self::If {
                condition: Box::new(Condition::not(Condition::at_least(
                    ObjectSelector::each_you_control(jace.clone()).count(),
                    1,
                ))),
                then: vec![Self::create_tokens("token.jace", 1)],
                otherwise: Vec::new(),
            },
            Self::PutCounters {
                on: ObjectSelector::chosen(jace),
                kind: CounterKind::Loyalty,
                amount: amount.into(),
            },
        ]
    }

    /// "Create [count] [token] tokens", naming the token by its key.
    pub fn create_tokens(token: &str, count: impl Into<EffectValue>) -> Self {
        Effect::CreateToken {
            token: token.into(),
            count: count.into(),
            tapped_and_attacking: false,
            tapped: false,
            base_pt: None,
            attach_to: None,
            attacking: false,
            blocking: None,
        }
    }

    /// "Create a `power`/`toughness` [token]" whose size the effect defines.
    pub fn create_sized_token(
        token: &str,
        power: impl Into<EffectValue>,
        toughness: impl Into<EffectValue>,
    ) -> Self {
        Effect::CreateToken {
            token: token.into(),
            count: 1.into(),
            tapped_and_attacking: false,
            tapped: false,
            base_pt: Some(Box::new((power.into(), toughness.into()))),
            attach_to: None,
            attacking: false,
            blocking: None,
        }
    }

    /// Create token copies of each selected object with its copiable values.
    pub fn create_token_copies(of: ObjectSelector, count: impl Into<EffectValue>) -> Self {
        Effect::CreateTokenCopy {
            of,
            count: count.into(),
            exceptions: Vec::new(),
            tapped: false,
            tapped_and_attacking: false,
        }
    }

    /// "Add [mana]."
    pub fn add_mana(mana: Mana) -> Self {
        Effect::AddMana {
            mana,
            amount: EffectValue::Fixed(1),
            until_end_of_combat: false,
        }
    }

    /// "Put [what] into [zone]" with no further terms.
    pub fn move_to(what: ObjectSelector, to: ZoneType) -> Self {
        Self::zone_move(what, to, false)
    }

    /// "Put [what] into your hand" from a hidden zone without revealing it.
    pub fn put_in_hand_unrevealed(what: ObjectSelector) -> Self {
        Self::zone_move(what, ZoneType::Hand, true)
    }

    fn zone_move(what: ObjectSelector, to: ZoneType, unrevealed: bool) -> Self {
        Effect::Move {
            unrevealed,
            face_down: false,
            cloaked: false,
            shuffled: false,
            library_end: None,
            library_depth: None,
            what,
            to,
            tapped: false,
            transformed: false,
            attacking: false,
            under: None,
            with_counters: Vec::new(),
            entry_modifications: Vec::new(),
            linked: None,
            optional: false,
            attacking_player: None,
            attach_to: None,
        }
    }

    /// "Put one onto the battlefield tapped and the other into your hand",
    /// inside a search: the found cards are chosen between once both are
    /// known, and "the other" is whichever of them is still in the library.
    pub fn one_tapped_other_to_hand() -> Vec<Effect> {
        vec![
            Effect::select_cards(
                ObjectSelector::Selected,
                CardPredicate::default(),
                1,
                EffectValue::Fixed(1),
                vec![Effect::put_onto_battlefield(ObjectSelector::Selected, true)],
                vec![],
            ),
            Effect::return_to_hand(ObjectSelector::Selected),
        ]
    }

    /// "Reveal cards from the top of your library until you reveal a
    /// [predicate] card. Put that card [into `to`] and the rest on the bottom
    /// of your library in a random order."
    pub fn reveal_until_to(predicate: CardPredicate, to: ZoneType) -> Self {
        Effect::RevealUntil {
            predicate: Box::new(predicate),
            count: EffectValue::Fixed(1),
            effects: vec![
                Self::move_to(ObjectSelector::Selected, to),
                Self::put_in_library(ObjectSelector::Unselected, LibraryEnd::BottomRandom),
            ],
        }
    }

    /// Put an object on the stated end without shuffling. Placement commits
    /// with the move, before linked returns can ask a subsequent question.
    pub fn put_in_library(what: ObjectSelector, end: LibraryEnd) -> Self {
        Effect::Move {
            unrevealed: false,
            face_down: false,
            cloaked: false,
            shuffled: false,
            library_end: Some(end),
            library_depth: None,
            what,
            to: ZoneType::Library,
            tapped: false,
            transformed: false,
            attacking: false,
            under: None,
            with_counters: Vec::new(),
            entry_modifications: Vec::new(),
            linked: None,
            optional: false,
            attacking_player: None,
            attach_to: None,
        }
    }

    /// "Then shuffle and put [what] at [end] of your library."
    pub fn shuffle_and_place(what: ObjectSelector, end: LibraryEnd) -> Self {
        Effect::ShuffleAndPlace { what, end }
    }

    /// "Exile [what]."
    pub fn exile(what: ObjectSelector) -> Self {
        Self::move_to(what, ZoneType::Exile)
    }

    /// "Return [what] to its owner's hand."
    pub fn return_to_hand(what: ObjectSelector) -> Self {
        Self::move_to(what, ZoneType::Hand)
    }

    /// The second move follows the appearance produced by exile.
    pub fn exile_and_return_transformed(
        under: Option<EntersUnder>,
        with_counter: Option<CounterKind>,
    ) -> Vec<Effect> {
        vec![
            Effect::exile(ObjectSelector::This),
            Effect::Move {
                unrevealed: false,
                face_down: false,
                cloaked: false,
                shuffled: false,
                library_end: None,
                library_depth: None,
                what: ObjectSelector::Moved,
                to: ZoneType::Battlefield,
                tapped: false,
                transformed: true,
                attacking: false,
                under,
                with_counters: with_counter.into_iter().map(Into::into).collect(),
                entry_modifications: Vec::new(),
                linked: None,
                optional: false,
                attacking_player: None,
                attach_to: None,
            },
        ]
    }

    /// Return the named cards under their owners' control, with the stated entry terms.
    pub fn return_to_owner(
        what: ObjectSelector,
        tapped: bool,
        with_counter: Option<EntryCounters>,
    ) -> Self {
        Self::Move {
            unrevealed: false,
            face_down: false,
            cloaked: false,
            shuffled: false,
            what,
            to: ZoneType::Battlefield,
            tapped,
            with_counters: with_counter.into_iter().collect(),
            entry_modifications: Vec::new(),
            under: Some(EntersUnder::Owner),
            transformed: false,
            attacking: false,
            linked: None,
            optional: false,
            attacking_player: None,
            attach_to: None,
            library_end: None,
            library_depth: None,
        }
    }

    /// Capture exact objects for one occurrence at the next end step.
    pub fn at_next_end_step(remember: ObjectSelector, effects: Vec<Effect>) -> Self {
        Self::when_next(
            DelayedEvent::Whenever(Box::new(TriggerCondition::beginning_of(
                TurnStep::End,
                Actor::AnyPlayer,
            ))),
            remember,
            effects,
        )
    }

    pub fn at_end_of_combat(remember: ObjectSelector, effects: Vec<Effect>) -> Self {
        Self::when_next(
            DelayedEvent::Whenever(Box::new(TriggerCondition::beginning_of(
                TurnStep::EndOfCombat,
                Actor::AnyPlayer,
            ))),
            remember,
            effects,
        )
    }

    /// Bind the objects now for the first subsequent occurrence (CR 603.7).
    pub fn when_next(event: DelayedEvent, remember: ObjectSelector, effects: Vec<Effect>) -> Self {
        Self::CreateDelayedTrigger {
            intervening_if: None,
            event,
            remember: Some(remember),
            x: None,
            program: effects.into(),
            frequency: DelayedFrequency::Once,
            expiry: DelayedExpiry::Never,
        }
    }

    /// "Put [what] onto the battlefield [tapped]" under the resolving
    /// player's control.
    pub fn put_onto_battlefield(what: ObjectSelector, tapped: bool) -> Self {
        Effect::Move {
            unrevealed: false,
            face_down: false,
            cloaked: false,
            shuffled: false,
            library_end: None,
            library_depth: None,
            what,
            to: ZoneType::Battlefield,
            tapped,
            transformed: false,
            attacking: false,
            under: None,
            with_counters: Vec::new(),
            entry_modifications: Vec::new(),
            linked: None,
            optional: false,
            attacking_player: None,
            attach_to: None,
        }
    }

    /// Exile a stated number of opposing permanents until the source leaves.
    pub fn exile_until_source_leaves(spec: TargetSpec, min: usize) -> Self {
        Self::TargetClause {
            requirement: Box::new(TargetRequirement {
                min,
                ..TargetRequirement::one(spec.clone())
            }),
            effects: vec![Self::exile_linked(
                ObjectSelector::target(spec),
                LinkedExile::UntilSourceLeaves,
            )],
        }
    }

    /// "Exile [what] with this" or "until this leaves the battlefield".
    pub fn exile_linked(what: ObjectSelector, linked: LinkedExile) -> Self {
        Effect::Move {
            unrevealed: false,
            face_down: false,
            cloaked: false,
            shuffled: false,
            library_end: None,
            library_depth: None,
            what,
            to: ZoneType::Exile,
            tapped: false,
            transformed: false,
            attacking: false,
            under: None,
            with_counters: Vec::new(),
            entry_modifications: Vec::new(),
            linked: Some(linked),
            optional: false,
            attacking_player: None,
            attach_to: None,
        }
    }

    /// Exile a card face down with this source and grant the printed look-at permission.
    pub fn exile_face_down_to_look_at(what: ObjectSelector, viewer: ExileViewer) -> Vec<Effect> {
        vec![
            Effect::Move {
                unrevealed: false,
                face_down: true,
                cloaked: false,
                shuffled: false,
                library_end: None,
                library_depth: None,
                what,
                to: ZoneType::Exile,
                tapped: false,
                transformed: false,
                attacking: false,
                under: None,
                with_counters: Vec::new(),
                entry_modifications: Vec::new(),
                linked: Some(LinkedExile::WithSource),
                optional: false,
                attacking_player: None,
                attach_to: None,
            },
            Effect::MayLookAtWhileExiled {
                what: ObjectSelector::Moved,
                viewer,
                condition: None,
                until: LookDuration::WhileExiled,
            },
        ]
    }

    pub fn tap(what: ObjectSelector) -> Self {
        Effect::Tap { what }
    }

    /// An Aura spell's "Enchant [spec]" (CR 702.5): it resolves attached to
    /// one target matching `spec`. `Object::enchant` reads the spec back, so
    /// the cast target and the CR 704.5m recheck come from this one clause.
    pub fn enchant(spec: TargetSpec) -> Self {
        Effect::attach(ObjectSelector::target(spec))
    }

    /// "Attach this to [what]" (CR 701.3).
    pub fn attach(what: ObjectSelector) -> Self {
        Effect::Attach {
            attachment: ObjectSelector::This,
            what,
            optional: false,
            to_player: None,
        }
    }

    pub fn unattach(what: ObjectSelector) -> Self {
        Effect::Unattach { what }
    }

    pub fn untap(what: ObjectSelector) -> Self {
        Effect::Untap { what }
    }

    /// "If you do, [then]": only after the latest move or sacrifice
    /// happened.
    pub fn if_you_do(then: Vec<Effect>) -> Self {
        Effect::If {
            condition: Box::new(Condition::Moved),
            then,
            otherwise: Vec::new(),
        }
    }
}

impl EffectValue {
    pub fn player(who: PlayerSelector, quantity: PlayerQuantity) -> Self {
        Self::Player {
            who,
            quantity,
            aggregate: Aggregate::Sum,
        }
    }

    fn arithmetic(self, op: ArithmeticOp, right: impl Into<Self>) -> Self {
        Self::Arithmetic {
            op,
            left: Box::new(self),
            right: Box::new(right.into()),
        }
    }

    pub fn plus(self, right: impl Into<Self>) -> Self {
        self.arithmetic(ArithmeticOp::Add, right)
    }

    pub fn minus(self, right: impl Into<Self>) -> Self {
        self.arithmetic(ArithmeticOp::Sub, right)
    }

    pub fn times(self, right: impl Into<Self>) -> Self {
        self.arithmetic(ArithmeticOp::Mul, right)
    }

    pub fn pow(self, exponent: impl Into<Self>) -> Self {
        self.arithmetic(ArithmeticOp::Pow, exponent)
    }

    pub fn div_down(self, divisor: impl Into<Self>) -> Self {
        self.arithmetic(ArithmeticOp::DivDown, divisor)
    }

    pub fn div_up(self, divisor: impl Into<Self>) -> Self {
        self.arithmetic(ArithmeticOp::DivUp, divisor)
    }

    pub fn floor_at(self, minimum: impl Into<Self>) -> Self {
        self.arithmetic(ArithmeticOp::Max, minimum)
    }

    pub fn at_most(self, maximum: impl Into<Self>) -> Self {
        self.arithmetic(ArithmeticOp::Min, maximum)
    }

    pub fn negated(self) -> Self {
        Self::Fixed(0).minus(self)
    }

    pub fn non_negative(self) -> Self {
        self.floor_at(0)
    }

    pub fn this_turn_count(who: PlayerSelector, count: TurnCount) -> Self {
        Self::TurnHistory {
            who,
            count,
            turn: HistoryTurn::ThisTurn,
            aggregate: Aggregate::Sum,
        }
    }

    pub(crate) fn context_reads(&self) -> ContextMask {
        match self {
            Self::Property { of, property, .. } => match (of.as_ref(), property) {
                (ObjectSelector::This, ObjectProperty::Power) => ContextMask::SOURCE_POWER,
                (ObjectSelector::This, _) => ContextMask::SOURCE_LKI,
                _ => of.context_reads(),
            },
            Self::X => ContextMask::ANNOUNCED_X,
            Self::TimesAdditionalCostPaid(_) | Self::TimesKicked => {
                ContextMask::SOURCE_CAST_PAYMENT
            }
            Self::TimesPaid => ContextMask::NONE,
            Self::SharedCardTypesWithExiledWithSource => ContextMask::SOURCE_RECORDED_STATE,
            Self::StationAmount => ContextMask::PAID_COST,
            Self::ManaSpentToCast { from: Some(_), .. } => {
                ContextMask::SOURCE_CAST_PAYMENT | ContextMask::SPELL_MANA_SOURCES
            }
            Self::ManaSpentToCast { .. } | Self::ColorsSpentToCast => {
                ContextMask::SOURCE_CAST_PAYMENT
            }
            Self::SpellsCastBeforeTriggering { .. } => ContextMask::TRIGGERING_OBJECT,
            Self::PermanentsEnteredThisTurn {
                except_triggering, ..
            } => {
                if *except_triggering {
                    ContextMask::TRIGGERING_OBJECT
                } else {
                    ContextMask::NONE
                }
            }
            Self::TriggeringAmount | Self::TriggeringSpellModes => {
                ContextMask::TRIGGERING_EVENT_VALUE
            }
            Self::Player { who, .. }
            | Self::TurnHistory { who, .. }
            | Self::DamageDealtThisTurn { who, .. }
            | Self::DamageSourcesThisTurn { who }
            | Self::SpellsCastThisTurn { who, .. }
            | Self::Devotion { who, .. } => who.context_reads(),
            Self::Arithmetic { left, right, .. } => left.context_reads() | right.context_reads(),
            Self::Objects { of, .. } => of.context_reads(),
            Self::Fixed(_)
            | Self::ChosenNumber
            | Self::ExcessDamage
            | Self::DamageDealtThisWay
            | Self::LifeLostThisWay
            | Self::CardsDrawnThisWay
            | Self::CardsRevealedThisWay
            | Self::CountersRemovedThisWay
            | Self::CountersMovedThisWay
            | Self::SurveilledOnTop
            | Self::CoinsHeads
            | Self::DieResult
            | Self::CounteredThisWay
            | Self::TargetDivision
            | Self::GraveyardsAtLeast { .. }
            | Self::DistinctPermanentNames(_)
            | Self::MostPermanentsSharingName(_)
            | Self::AttackedThisTurn(_)
            | Self::AttackedThisTurnBy { .. }
            | Self::CreaturesDiedThisTurn { .. } => ContextMask::NONE,
        }
    }

    pub fn needs(&self) -> ValueNeeds {
        use ValueNeeds as Needs;
        match self {
            Self::Fixed(_) | Self::GraveyardsAtLeast { .. } => Needs::default(),
            Self::DistinctPermanentNames(predicate)
            | Self::MostPermanentsSharingName(predicate)
            | Self::AttackedThisTurn(predicate)
            | Self::AttackedThisTurnBy { predicate, .. }
            | Self::CreaturesDiedThisTurn { predicate, .. } => Needs::predicate(predicate),
            Self::PermanentsEnteredThisTurn {
                predicate,
                another,
                except_triggering,
            } => {
                let needs = Needs::predicate(predicate);
                let needs = if *another {
                    needs.union(Needs::SOURCE)
                } else {
                    needs
                };
                if *except_triggering {
                    needs.union(Needs::TRIGGERING)
                } else {
                    needs
                }
            }
            Self::SpellsCastThisTurn {
                who,
                predicate,
                another,
            } => {
                let needs = Needs::predicate(predicate).union(who.needs());
                if *another {
                    needs.union(Needs::SOURCE)
                } else {
                    needs
                }
            }
            Self::Arithmetic { left, right, .. } => left.needs().union(right.needs()),
            Self::Player { who, .. }
            | Self::TurnHistory { who, .. }
            | Self::DamageDealtThisTurn { who, .. }
            | Self::DamageSourcesThisTurn { who }
            | Self::Devotion { who, .. } => who.needs(),
            Self::Property { of, .. } | Self::Objects { of, .. } => of.needs(),
            Self::SpellsCastBeforeTriggering { spells, .. } => Needs::FRAME
                .union(Needs::TRIGGERING)
                .union(Needs::predicate(spells)),
            Self::TriggeringAmount | Self::TriggeringSpellModes => {
                Needs::FRAME.union(Needs::TRIGGERING)
            }
            Self::SharedCardTypesWithExiledWithSource => Needs::SOURCE.union(Needs::CAST_SPELL),
            Self::X => Needs::ANNOUNCED_X,
            Self::TimesAdditionalCostPaid(_) => Needs::ANNOUNCED_COSTS,
            Self::TimesKicked
            | Self::TimesPaid
            | Self::ChosenNumber
            | Self::TargetDivision
            | Self::ExcessDamage
            | Self::DamageDealtThisWay
            | Self::LifeLostThisWay
            | Self::CardsDrawnThisWay
            | Self::CardsRevealedThisWay
            | Self::CountersRemovedThisWay
            | Self::CountersMovedThisWay
            | Self::SurveilledOnTop
            | Self::CoinsHeads
            | Self::DieResult
            | Self::CounteredThisWay
            | Self::StationAmount => Needs::FRAME,
            Self::ManaSpentToCast {
                from: Some(predicate),
                ..
            } => Needs::SOURCE.union(Needs::predicate(predicate)),
            Self::ManaSpentToCast { from: None, .. } | Self::ColorsSpentToCast => Needs::SOURCE,
        }
    }
}

/// A fixed count serializes as the bare integer it always did, so cards whose
/// counts never vary keep their serialized form.
fn serialize_fixed_as_count<S: serde::Serializer>(
    value: &EffectValue,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    use serde::Serialize;
    match value {
        EffectValue::Fixed(count) if *count >= 0 => serializer.serialize_u64(*count as u64),
        other => other.serialize(serializer),
    }
}

impl Effect {
    /// Scry a fixed number of cards (CR 701.22).
    pub fn scry(count: i32) -> Self {
        Effect::Scry {
            count: EffectValue::Fixed(count),
        }
    }

    /// Surveil a fixed number of cards (CR 701.25).
    pub fn surveil(count: i32) -> Self {
        Effect::Surveil {
            count: EffectValue::Fixed(count),
        }
    }
}

impl From<i32> for EffectValue {
    fn from(value: i32) -> Self {
        EffectValue::Fixed(value)
    }
}

/// One targeting clause borrowed from a program: an explicit
/// `TargetClause`, or the single "target [spec]" an unwrapped instruction
/// declares, which takes `TargetRequirement::one`'s bounds.
#[derive(Clone, Copy, Debug)]
pub struct BoundClause<'a> {
    pub spec: &'a TargetSpec,
    /// The clause's bounds and conditions. Its `spec` is not this clause's
    /// when inferred, so it never leaves this type.
    bounds: &'a TargetRequirement,
    pub id: ClauseId,
}

static INFERRED_BOUNDS: LazyLock<TargetRequirement> =
    LazyLock::new(|| TargetRequirement::one(TargetSpec::default()));

impl<'a> From<&'a TargetRequirement> for BoundClause<'a> {
    fn from(requirement: &'a TargetRequirement) -> Self {
        Self {
            spec: &requirement.spec,
            bounds: requirement,
            id: ClauseId::default(),
        }
    }
}

impl<'a> BoundClause<'a> {
    pub fn inferred(spec: &'a TargetSpec) -> Self {
        Self {
            spec,
            bounds: &INFERRED_BOUNDS,
            id: ClauseId::default(),
        }
    }

    /// The explicit requirement this clause borrows, if any.
    pub fn explicit(self) -> Option<&'a TargetRequirement> {
        std::ptr::eq(self.spec, &self.bounds.spec).then_some(self.bounds)
    }

    pub fn to_requirement(self) -> TargetRequirement {
        match self.explicit() {
            Some(requirement) => requirement.clone(),
            None => TargetRequirement::one(self.spec.clone()),
        }
    }

    pub fn together(self) -> Option<TargetsTogether> {
        self.bounds.together
    }
    pub fn another(self) -> bool {
        self.bounds.another
    }
    pub fn chooser(self) -> TargetChooser {
        self.bounds.chooser
    }
    pub fn condition(self) -> Option<&'a Condition> {
        self.bounds.condition.as_deref()
    }
    pub fn relation(self) -> Option<TargetRelation> {
        self.bounds.relation
    }
    pub fn max_value(self) -> Option<&'a EffectValue> {
        self.bounds.max_value.as_deref()
    }
    pub fn division(self) -> Option<&'a EffectValue> {
        self.bounds.division.as_deref()
    }
    pub fn total_mana_value_at_most(self) -> Option<&'a EffectValue> {
        self.bounds.total_mana_value_at_most.as_deref()
    }
    pub fn max_mana_value(self) -> Option<&'a EffectValue> {
        self.bounds.max_mana_value.as_deref()
    }
    pub fn exact_mana_value(self) -> Option<&'a EffectValue> {
        self.bounds.exact_mana_value.as_deref()
    }
    pub fn mana_value_depends_on_x(self) -> bool {
        [self.max_mana_value(), self.exact_mana_value()]
            .into_iter()
            .flatten()
            .any(|value| value.context_reads().reads(ContextMask::ANNOUNCED_X))
    }
    pub fn needs_partner(self) -> bool {
        self.bounds.needs_partner()
    }
    pub fn min_for(self, x: i32, costs: &AnnouncedCosts) -> usize {
        self.bounds.min_for(x, costs)
    }
    pub fn max_for(self, x: i32, costs: &AnnouncedCosts) -> usize {
        self.bounds.max_for(x, costs)
    }
}

/// A program's targeting clauses, borrowed in order.
pub type TargetClauses<'a> = smallvec::SmallVec<[BoundClause<'a>; 2]>;

/// Number segments by occurrence, including bullets with no targets.
pub fn segment_clauses<'a>(segments: impl IntoIterator<Item = &'a [Effect]>) -> TargetClauses<'a> {
    let mut clauses = TargetClauses::new();
    for (segment, effects) in segments.into_iter().enumerate() {
        let Ok(segment) = u16::try_from(segment) else {
            break;
        };
        for mut clause in effect_target_clauses(effects) {
            clause.id.segment = segment;
            clauses.push(clause);
        }
    }
    clauses
}

/// Keep a lone inferred target local to its text when joining split halves
/// or displaying spliced instructions alongside the main spell.
pub(crate) fn scoped_effects(effects: &[Effect]) -> Cow<'_, [Effect]> {
    if let [clause] = effect_target_clauses(effects).as_slice() {
        if clause.explicit().is_none() {
            return Cow::Owned(vec![Effect::TargetClause {
                requirement: Box::new(clause.to_requirement()),
                effects: effects.to_vec(),
            }]);
        }
    }
    Cow::Borrowed(effects)
}

/// Explicit clauses preserve independent targets, including repeated specs.
/// Unwrapped effects retain the shared "that target" convention.
pub fn effect_target_clauses<'a>(
    effects: impl IntoIterator<Item = &'a Effect>,
) -> TargetClauses<'a> {
    let mut clauses = TargetClauses::new();
    let mut inferred = None;
    for effect in effects {
        match effect {
            Effect::TargetClause { requirement, .. } => {
                let mut clause = BoundClause::from(&**requirement);
                clause.id.local = u16::try_from(clauses.len()).unwrap_or(u16::MAX);
                clauses.push(clause);
            }
            _ if clauses.is_empty() && inferred.is_none() => inferred = effect.declared_target(),
            _ => {}
        }
    }
    if let (true, Some(spec)) = (clauses.is_empty(), inferred) {
        clauses.push(BoundClause::inferred(spec));
    }
    clauses
}

/// `effect_target_clauses` as owned requirements, borrowing a lone explicit clause.
pub fn effect_target_requirements<'a>(
    effects: impl IntoIterator<Item = &'a Effect>,
) -> Cow<'a, [TargetRequirement]> {
    clause_requirements(effect_target_clauses(effects))
}

/// Owned requirements for borrowed clauses, borrowing a lone explicit clause.
pub fn clause_requirements(clauses: TargetClauses<'_>) -> Cow<'_, [TargetRequirement]> {
    match clauses.as_slice() {
        [] => Cow::Borrowed(&[]),
        [clause] if clause.explicit().is_some() => {
            Cow::Borrowed(std::slice::from_ref(clause.explicit().unwrap()))
        }
        clauses => Cow::Owned(
            clauses
                .iter()
                .map(|clause| clause.to_requirement())
                .collect(),
        ),
    }
}

/// Origin of a layer-six ability on its current recipient.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AbilityOrigin {
    Own,
    Effect(Timestamp),
    Counter,
    Permanent(PermanentId),
    Object(ObjectId),
}

/// Identifies one Layer-6 acquiring effect (CR 607.5). Abilities acquired
/// together through the same effect share a `GrantKey`; a later grant or a new
/// `HasAbilitiesOfSource` choice carries a distinct timestamp. An effect
/// that gives the abilities of several cards acquires each card's abilities
/// as its own set, named by that card's appearance (`donor`), so a card that
/// leaves its zone and returns donates a new set.
///
/// Stores slots as `Option<NonZeroU32>` (`slot + 1`) so `GrantKey` stays
/// compact inline on `Frame` and stack carriers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GrantKey {
    grantor_plus_one: Option<std::num::NonZeroU32>,
    pub timestamp: crate::game_object::Timestamp,
    static_slot_plus_one: Option<std::num::NonZeroU32>,
    pub donor: Option<ObjectId>,
}

impl GrantKey {
    pub fn new(
        grantor: Option<crate::game_object::PermanentId>,
        timestamp: crate::game_object::Timestamp,
        static_slot: Option<usize>,
    ) -> Self {
        let encode = |slot: usize| {
            u32::try_from(slot)
                .ok()
                .and_then(|v| v.checked_add(1))
                .and_then(std::num::NonZeroU32::new)
                .expect("slot fits in NonZeroU32")
        };
        Self {
            grantor_plus_one: grantor.map(|id| encode(id.0)),
            timestamp,
            static_slot_plus_one: static_slot.map(encode),
            donor: None,
        }
    }

    /// The set of abilities this effect acquires from one donor card.
    pub fn donated_by(self, donor: ObjectId) -> Self {
        Self {
            donor: Some(donor),
            ..self
        }
    }

    pub fn grantor(self) -> Option<crate::game_object::PermanentId> {
        self.grantor_plus_one
            .map(|v| crate::game_object::PermanentId((v.get() - 1) as usize))
    }

    pub fn static_slot(self) -> Option<usize> {
        self.static_slot_plus_one.map(|v| (v.get() - 1) as usize)
    }
}

impl serde::Serialize for GrantKey {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut s = serializer.serialize_struct("GrantKey", 4)?;
        s.serialize_field("grantor", &self.grantor())?;
        s.serialize_field("timestamp", &self.timestamp)?;
        s.serialize_field("static_slot", &self.static_slot())?;
        match self.donor {
            Some(donor) => s.serialize_field("donor", &crate::game_object::Exact(&donor))?,
            None => s.skip_field("donor")?,
        }
        s.end()
    }
}

/// CR 607.1 / 607.5: the set an ability was printed in or acquired with.
///
/// Ability carriers keep the `GrantKey` for an acquired ability. Printed
/// and Layer-1 copied abilities have no key. `AbilitySet` is derived in
/// `Game::linked_ability_source` and stored on [`LinkedAbilitySource`] and
/// `ExileLink`.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, crate::walk::Walk,
)]
pub enum AbilitySet {
    /// CR 607.1, 607.1a–b; Layer-1 copies establish a new printed set.
    Printed(crate::card::CardDefId),
    /// CR 607.5: abilities acquired together through one Layer-6 effect.
    Acquired(GrantKey),
}

/// Where an ability sits in its set. Triggered and activated abilities are
/// listed separately, so each has its own numbering.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, crate::walk::Walk,
)]
pub enum AbilitySlot {
    Triggered(usize),
    Activated(usize),
    /// A static ability's once-each-turn option (CR 118.9).
    Static(usize),
}

impl AbilitySlot {
    pub fn index(self) -> usize {
        match self {
            Self::Triggered(index) | Self::Activated(index) | Self::Static(index) => index,
        }
    }
}

/// Identity of a triggered or activated ability (CR 602.5b): source
/// incarnation, set and slot. It does not move when other abilities of the
/// source come or go.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AbilityKey {
    pub source: ObjectId,
    pub set: AbilitySet,
    pub slot: AbilitySlot,
}

impl AbilityKey {
    pub fn printed(source: ObjectId, face: crate::card::CardDefId, index: usize) -> Self {
        Self {
            source,
            set: AbilitySet::Printed(face),
            slot: AbilitySlot::Triggered(index),
        }
    }

    pub fn activated(source: ObjectId, face: crate::card::CardDefId, index: usize) -> Self {
        Self {
            source,
            set: AbilitySet::Printed(face),
            slot: AbilitySlot::Activated(index),
        }
    }

    /// `ability` as the permanent `source`, showing `face`, has it now.
    pub fn for_activation(
        source: ObjectId,
        face: crate::card::CardDefId,
        ability: &crate::card::EffectiveActivation,
    ) -> Self {
        Self {
            source,
            set: ability.acquired.map_or(AbilitySet::Printed(face), |grant| {
                AbilitySet::Acquired(grant.key)
            }),
            slot: AbilitySlot::Activated(ability.slot),
        }
    }

    /// `trigger` as the permanent `source`, showing `face`, has it now.
    pub fn for_trigger(
        source: ObjectId,
        face: crate::card::CardDefId,
        trigger: &EffectiveTrigger,
    ) -> Self {
        Self {
            source,
            set: trigger.acquired.map_or(AbilitySet::Printed(face), |grant| {
                AbilitySet::Acquired(grant.key)
            }),
            slot: AbilitySlot::Triggered(trigger.slot),
        }
    }
}

impl serde::Serialize for AbilityKey {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let source = crate::game_object::Exact(&self.source);
        match (self.set, self.slot) {
            // Preserve the printed tuple recorded on suspended once-per-turn offers.
            (AbilitySet::Printed(face), AbilitySlot::Triggered(index)) => {
                (source, face, index).serialize(serializer)
            }
            (AbilitySet::Acquired(grant), AbilitySlot::Triggered(index)) => {
                (source, grant, index).serialize(serializer)
            }
            (AbilitySet::Printed(face), AbilitySlot::Activated(index)) => {
                (source, face, index, "activated").serialize(serializer)
            }
            (AbilitySet::Acquired(grant), AbilitySlot::Activated(index)) => {
                (source, grant, index, "activated").serialize(serializer)
            }
            (AbilitySet::Printed(face), AbilitySlot::Static(index)) => {
                (source, face, index, "static").serialize(serializer)
            }
            (AbilitySet::Acquired(grant), AbilitySlot::Static(index)) => {
                (source, grant, index, "static").serialize(serializer)
            }
        }
    }
}

/// CR 607.1a, 607.5: the exact creating object and ability set latched onto a
/// linked exile record and matched by linked reads. Two linked abilities pair
/// iff their sources are equal (same object and same printed face or acquiring
/// effect).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, crate::walk::Walk)]
pub struct LinkedAbilitySource {
    #[serde(serialize_with = "crate::game_object::exact")]
    pub creator: ObjectId,
    pub set: AbilitySet,
}

/// Effective triggered ability with the identity needed after its source leaves.
/// Catalog grants have retained input joins; a continuous-effect program does not.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, crate::walk::Walk)]
pub struct EffectiveTrigger {
    /// Battlefield inspection uses the live origin before this trigger leaves play.
    #[serde(skip)]
    pub origin: AbilityOrigin,
    #[serde(skip)]
    pub inherited_from: Option<crate::card::CardDefId>,
    /// CR 607.5: the Layer-6 acquiring effect that granted or inherited this
    /// trigger, or `None` for printed / Layer-1 copied triggers. Its
    /// `attachment` is always `None`: no trigger carrier keeps one.
    #[serde(skip)]
    pub acquired: Option<crate::card::AbilityGrant>,
    /// Slot within the printed or acquired ability set, so the ability keeps
    /// its [`AbilityKey`] when earlier abilities come or go. Not the position
    /// in an effective ability list.
    #[serde(skip)]
    pub slot: usize,
    pub ability: TriggeredAbility,
    pub program: bool,
}

impl EffectiveTrigger {
    /// A printed or copied ability at `slot` of its object's printed set.
    pub fn printed(slot: usize, ability: TriggeredAbility) -> Self {
        Self {
            origin: AbilityOrigin::Own,
            inherited_from: None,
            acquired: None,
            slot,
            ability,
            program: false,
        }
    }
}

impl TriggerCondition {
    /// The condition whose event this wrapper restricts.
    pub fn inner(&self) -> Option<&Self> {
        match self {
            Self::WasCast { condition }
            | Self::WasCreated { condition }
            | Self::OnceEachTurn { condition, .. }
            | Self::Once { condition }
            | Self::FromZone { condition, .. }
            | Self::EnteredOrCastFrom { condition, .. }
            | Self::Prepared { condition }
            | Self::InGraveyard { condition }
            | Self::While { condition, .. } => Some(condition),
            Self::AnyOf(_)
            | Self::Sacrificed { .. }
            | Self::Exploits { .. }
            | Self::Championed { .. }
            | Self::Trains { .. }
            | Self::State(_)
            | Self::YouCastThis
            | Self::ChosenPlayerLoses
            | Self::YouCycleThis
            | Self::BecomesPlotted
            | Self::Expend(_)
            | Self::SpellTargetsOnlyThis { .. }
            | Self::EntersTheBattlefield { .. }
            | Self::Transforms { .. }
            | Self::TurnedFaceUp { .. }
            | Self::UnlocksDoor { .. }
            | Self::FullyUnlocksRoom { .. }
            | Self::BecomesAttached { .. }
            | Self::ControlChanged { .. }
            | Self::Dies { .. }
            | Self::LeavesTheBattlefield { .. }
            | Self::Attacks { .. }
            | Self::AttacksUnblocked { .. }
            | Self::CrewsOrSaddles { .. }
            | Self::Blocks { .. }
            | Self::BecomesBlocked { .. }
            | Self::BecomesMonstrous { .. }
            | Self::BecomesSaddled { .. }
            | Self::Enlists { .. }
            | Self::Explores { .. }
            | Self::ScryToBottom { .. }
            | Self::BecomesTapped { .. }
            | Self::BecomesUntapped { .. }
            | Self::TappedForMana { .. }
            | Self::BecomesTargeted { .. }
            | Self::YourAttackingCreatureTriggers
            | Self::Chapter { .. }
            | Self::BecomesClassLevel(_)
            | Self::NthCounter { .. }
            | Self::LastCounterRemoved { .. }
            | Self::PutsCountersOn { .. }
            | Self::Casts { .. }
            | Self::CopiesSpell { .. }
            | Self::Draws { .. }
            | Self::GainsLife { .. }
            | Self::LosesLife { .. }
            | Self::BeginningOf { .. }
            | Self::Performs { .. }
            | Self::Discards { .. }
            | Self::ActivatesLoyaltyAbility { .. }
            | Self::CommitsCrime { .. }
            | Self::ActivatesAbility { .. }
            | Self::PutIntoGraveyard { .. }
            | Self::DealsCombatDamage { .. }
            | Self::LeavesGraveyard { .. }
            | Self::PutIntoExile { .. }
            | Self::PutIntoLibrary
            | Self::DealsDamage { .. }
            | Self::IsDealtDamage { .. }
            | Self::PlaysExiledWithThis { .. }
            | Self::PlaysLand { .. } => None,
        }
    }

    /// Resolve "with the chosen name" against `name` for a watcher that
    /// outlives the choosing source (The Clone Saga's chapter III): the
    /// damage source predicate then names the card directly (CR 201.2).
    pub fn bind_chosen_name(&mut self, name: &str) {
        let Self::DealsDamage {
            source: TriggerSubject::Matching { predicate, .. },
            ..
        } = self
        else {
            return;
        };
        if predicate.source_relation() == Some(crate::predicate::SourceRelation::ChosenName) {
            **predicate = predicate.with(|w| {
                w.source_relation = None;
                w.named = Some(name.into());
            });
        }
    }

    /// The underlying event condition after peeling every wrapper.
    pub fn leaf(&self) -> &Self {
        let mut condition = self;
        while let Some(inner) = condition.inner() {
            condition = inner;
        }
        condition
    }

    /// Leaves-the-battlefield triggers look back to the pre-move battlefield
    /// (CR 603.6c, 603.10a). Called on a leaf after matching wrappers.
    pub fn is_battlefield_departure(&self) -> bool {
        self.departure_subject().is_some() && !matches!(self, Self::Sacrificed { .. })
    }

    /// Subject of a leaf that can follow a battlefield departure (CR 400.7e, f).
    /// A sacrifice is matched before its move, so it needs no look-back.
    pub fn departure_subject(&self) -> Option<&TriggerSubject> {
        match self {
            Self::Dies { subject, .. }
            | Self::LeavesTheBattlefield { subject, .. }
            | Self::Sacrificed { subject, .. } => Some(subject),
            _ => None,
        }
    }

    /// Whether this condition is checked against the game state (CR 603.8).
    pub fn is_state(&self) -> bool {
        matches!(self, Self::State(_))
    }

    /// Whether a `Once` wrapper (CR 603.2h) limits this condition.
    pub fn once(&self) -> bool {
        match self {
            Self::Once { .. } => true,
            Self::AnyOf(alternatives) => alternatives.iter().any(Self::once),
            _ => self.inner().is_some_and(Self::once),
        }
    }

    pub fn once_each_turn(&self) -> bool {
        match self {
            Self::OnceEachTurn { .. } => true,
            Self::AnyOf(alternatives) => alternatives.iter().any(Self::once_each_turn),
            _ => self.inner().is_some_and(Self::once_each_turn),
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn entry_counters_serialize_their_entry_predicate() {
        use super::{CardPredicate, EntryCounters};
        use crate::permanent::CounterKind;
        let plain = EntryCounters::from(CounterKind::PlusOnePlusOne);
        let conditional = EntryCounters {
            if_entering: Some(Box::new(CardPredicate::default())),
            ..plain.clone()
        };
        assert_eq!(
            serde_json::to_string(&plain).unwrap(),
            serde_json::to_string(&CounterKind::PlusOnePlusOne).unwrap()
        );
        assert_ne!(
            serde_json::to_string(&plain).unwrap(),
            serde_json::to_string(&conditional).unwrap()
        );
    }

    use super::TriggerCondition;

    #[test]
    fn player_selectors_supply_trigger_reads_and_target_specs() {
        use super::{ContextMask, Effect, PlayerSelector, TargetSpec};

        let targeting = TargetSpec::opponent();
        let target = PlayerSelector::target(targeting.clone());
        for effect in [
            Effect::MillCards {
                player: target.clone(),
                count: 2.into(),
            },
            Effect::ExchangeLifeTotals { with: target },
        ] {
            assert_eq!(effect.declared_target(), Some(&targeting));
        }
        for effect in [
            Effect::MillCards {
                player: PlayerSelector::TriggeringPlayer,
                count: 2.into(),
            },
            Effect::ExileUntil {
                player: PlayerSelector::TriggeringPlayer,
                until: Box::new(super::ExileStop::Card(Default::default())),
                max_mana_value: None,
                effects: vec![],
                linked: false,
            },
        ] {
            assert!(effect
                .context_reads()
                .reads(ContextMask::TRIGGERING_EVENT_VALUE));
            assert!(effect.declared_target().is_none());
        }
    }

    #[test]
    fn effect_walkers_see_every_value_and_selector_slot() {
        use super::{
            Aggregate, CastFrom, CastManaValue, CastWindow, ContextMask, Effect, EffectValue,
            ObjectProperty, ObjectSelector, PaymentCost, PlayerSelector, TargetSpec,
        };
        use super::{EntryCounters, TargetRequirement};
        use crate::payment::How;
        use crate::permanent::CounterKind;
        use crate::predicate::CardPredicate;

        let x = || EffectValue::X;
        let spec = TargetSpec::creature();
        let transform = Effect::Transform {
            what: ObjectSelector::target(spec.clone()),
            may: false,
        };
        assert_eq!(transform.declared_target(), Some(&spec));
        let simultaneously = Effect::Simultaneously {
            effects: vec![transform],
        };
        assert_eq!(simultaneously.declared_target(), Some(&spec));

        let window = |from, mana_value| CastWindow {
            mana_value,
            ..CastWindow::new(from)
        };
        let reading_x = [
            Effect::Surveil { count: x() },
            Effect::Amass {
                subtype: "Orc".into(),
                token: "Army".into(),
                count: x(),
            },
            Effect::RemoveCounters {
                from: ObjectSelector::This,
                count: x(),
                optional: false,
                chosen: None,
            },
            Effect::EachPlayerChooses {
                by_you: false,
                from: ObjectSelector::Selected,
                own: false,
                starting_with_you: false,
                chooser: PlayerSelector::EachPlayer,
                per_chooser: false,
                min: x(),
                max: None,
                max_total_power: None,
                greatest: None,
                card_types: Box::default(),
                subtypes: None,
                effects: vec![],
            },
            Effect::EachPlayerChooses {
                by_you: false,
                from: ObjectSelector::Selected,
                own: false,
                starting_with_you: false,
                chooser: PlayerSelector::EachPlayer,
                per_chooser: false,
                min: 0.into(),
                max: Some(x()),
                max_total_power: None,
                greatest: None,
                card_types: Box::default(),
                subtypes: None,
                effects: vec![],
            },
            Effect::SelectObjects {
                from: ObjectSelector::Selected,
                predicate: Box::new(CardPredicate::default()),
                max_mana_value: None,
                exact_mana_value: None,
                max_total_mana_value: Some(Box::new(x())),
                slots: vec![],
                min: 0,
                max: 1.into(),
                may: false,
                distinct_names: false,
                distinct_powers: false,
                random: false,
                effects: vec![],
                if_declined: vec![],
                slot_per_color: false,
            },
            Effect::CounterUnlessPays {
                what: ObjectSelector::Triggering,
                cost: Box::new(PaymentCost::LifeValue(Box::new(x()))),
                x: None,
                exile_if: None,
                if_paid: Vec::new(),
            },
            Effect::CounterUnlessPays {
                what: ObjectSelector::Triggering,
                cost: Box::new(PaymentCost::Life(1)),
                x: Some(Box::new(x())),
                exile_if: None,
                if_paid: Vec::new(),
            },
            Effect::OptionalPayment {
                cost: Box::new(PaymentCost::LifeValue(Box::new(x()))),
                repeat: false,
                max_times: None,
                if_paid: vec![],
                if_declined: vec![],
            },
            Effect::WhenYouDo {
                per_created_token: None,
                intervening_if: None,
                x: Some(Box::new(x())),
                program: vec![].into(),
            },
            Effect::CounterUnlessPays {
                what: ObjectSelector::Triggering,
                cost: Box::new(PaymentCost::All(vec![
                    PaymentCost::Life(1),
                    PaymentCost::AnyOf(vec![PaymentCost::Mana(crate::mana::ManaCost::parse(
                        "{X}",
                    ))]),
                ])),
                x: None,
                exile_if: None,
                if_paid: Vec::new(),
            },
            Effect::TargetClause {
                requirement: Box::new(TargetRequirement {
                    max_x: true,
                    ..TargetRequirement::one(TargetSpec::creature())
                }),
                effects: vec![],
            },
            Effect::MayCast(Box::new(window(
                CastFrom::LookLibraryTop(Box::new(x())),
                None,
            ))),
            Effect::MayCast(Box::new(window(
                CastFrom::Hand,
                Some(CastManaValue::Below(x())),
            ))),
            Effect::MayCast(Box::new(window(
                CastFrom::Hand,
                Some(CastManaValue::TotalAtMost(x())),
            ))),
        ];
        for effect in &reading_x {
            assert!(
                effect.context_reads().reads(ContextMask::ANNOUNCED_X),
                "{effect:?}"
            );
            assert!(Effect::Simultaneously {
                effects: vec![effect.clone()]
            }
            .context_reads()
            .reads(ContextMask::ANNOUNCED_X));
        }
        let life = Effect::OptionalPayment {
            cost: Box::new(PaymentCost::LifeValue(Box::new(
                ObjectSelector::This.property(ObjectProperty::Power, Aggregate::Sum),
            ))),
            repeat: false,
            max_times: None,
            if_paid: vec![],
            if_declined: vec![],
        };
        assert!(life.context_reads().reads(ContextMask::SOURCE_POWER));
        assert!(!life.context_reads().reads(ContextMask::ANNOUNCED_X));

        let cascade = Effect::MayCast(Box::new(window(CastFrom::Cascade, None)));
        assert!(cascade.context_reads().reads(ContextMask::SOURCE_LKI));
        let mut counters = Effect::exile(ObjectSelector::Selected);
        if let Effect::Move { with_counters, .. } = &mut counters {
            with_counters.push(EntryCounters {
                kind: CounterKind::PlusOnePlusOne,
                count: ObjectSelector::This.property(ObjectProperty::Power, Aggregate::Sum),
                if_entering: None,
            });
        }
        assert!(counters.context_reads().reads(ContextMask::SOURCE_POWER));
        for cost in [
            PaymentCost::Exile {
                what: ObjectSelector::This,
                linked: false,
            },
            PaymentCost::RemoveCounters {
                from: ObjectSelector::This,
                kind: None,
                count: 1,
            },
            PaymentCost::All(vec![PaymentCost::Object {
                what: ObjectSelector::This,
                how: How::Sacrificed,
            }]),
        ] {
            assert!(
                cost.context_reads().reads(ContextMask::SOURCE_OBJECT),
                "{cost:?}"
            );
        }
    }

    #[test]
    fn player_only_verbs_and_attach_hosts_share_selector_walkers() {
        use super::{
            AttachHost, ContextMask, Effect, ObjectSelector, PlayerControlDuration, PlayerSelector,
            TargetSpec,
        };
        use crate::predicate::CardPredicate;

        let spec = TargetSpec::opponent();
        let target = PlayerSelector::target(spec.clone());
        for effect in [
            Effect::RevealHandDiscardChosen {
                player: target.clone(),
                predicate: Box::new(CardPredicate::nonland()),
                optional: false,
            },
            Effect::NameAndExileFromTargetPlayer {
                player: target.clone(),
                count: None,
                filter: Default::default(),
                draw_for_hand_exiled: false,
            },
            Effect::ExileNamed {
                name: "Gray Ogre".into(),
                player: target.clone(),
                count: None,
                draw_for_hand_exiled: false,
            },
            Effect::ControlPlayer {
                player: target.clone(),
                duration: PlayerControlDuration::NextTurn,
                extra_turn_after: false,
            },
            Effect::EachPlayerChooses {
                by_you: false,
                from: ObjectSelector::Selected,
                own: false,
                starting_with_you: false,
                chooser: target.clone(),
                per_chooser: false,
                min: 0.into(),
                max: None,
                max_total_power: None,
                greatest: None,
                card_types: Box::default(),
                subtypes: None,
                effects: vec![],
            },
        ] {
            assert_eq!(effect.declared_target(), Some(&spec));
        }
        let look_at_selected = Effect::LookAt {
            what: ObjectSelector::Selected,
        };
        assert!(look_at_selected.declared_target().is_none());
        let look_at_target = Effect::LookAt {
            what: ObjectSelector::target(spec.clone()),
        };
        assert_eq!(look_at_target.declared_target(), Some(&spec));
        assert!(look_at_target.reads_target());
        let triggering = Effect::ControlPlayer {
            player: PlayerSelector::TriggeringPlayer,
            duration: PlayerControlDuration::NextTurn,
            extra_turn_after: false,
        };
        assert!(triggering.declared_target().is_none());
        assert!(triggering
            .context_reads()
            .reads(ContextMask::TRIGGERING_EVENT_VALUE));

        let moved_to = |host| {
            let mut effect = Effect::exile(ObjectSelector::This);
            if let Effect::Move { attach_to, .. } = &mut effect {
                *attach_to = Some(host);
            }
            effect
        };
        let player_host = moved_to(AttachHost::Player(target));
        assert_eq!(player_host.declared_target(), Some(&spec));
        let object_host = moved_to(AttachHost::Permanent(Box::new(ObjectSelector::Triggering)));
        assert!(object_host.declared_target().is_none());
        assert!(object_host
            .context_reads()
            .reads(ContextMask::TRIGGERING_OBJECT));
        let change = Effect::ChangeTarget {
            what: ObjectSelector::Triggering,
            may_keep: false,
        };
        assert!(change.context_reads().reads(ContextMask::TRIGGERING_OBJECT));
    }

    #[test]
    fn explicit_target_clauses_override_inference_and_keep_repeated_specs() {
        use super::{
            effect_target_requirements, Effect, ObjectSelector, TargetRequirement, TargetSpec,
        };
        let inferred = Effect::deal_damage(1, ObjectSelector::target(TargetSpec::any_target()));
        let creature = TargetRequirement::one(TargetSpec::creature());
        let explicit = Effect::TargetClause {
            requirement: Box::new(creature.clone()),
            effects: vec![],
        };

        assert_eq!(
            effect_target_requirements([&inferred, &inferred]).as_ref(),
            [TargetRequirement::one(TargetSpec::any_target())]
        );
        assert_eq!(
            effect_target_requirements([&inferred, &explicit, &inferred, &explicit]).as_ref(),
            [creature.clone(), creature]
        );

        // An inferred clause borrows its spec and reads `one`'s bounds.
        let clauses = super::effect_target_clauses([&inferred]);
        let &[clause] = clauses.as_slice() else {
            panic!("one inferred clause");
        };
        let one = TargetRequirement::one(TargetSpec::any_target());
        let kicked = crate::stack_object::AnnouncedCosts::from_legacy_kicked(None);
        assert!(clause.explicit().is_none());
        assert_eq!(*clause.spec, one.spec);
        assert_eq!(
            (clause.min_for(3, &kicked), clause.max_for(3, &kicked)),
            (one.min_for(3, &kicked), one.max_for(3, &kicked))
        );
        assert_eq!(
            (clause.another(), clause.chooser(), clause.relation()),
            (one.another, one.chooser, one.relation)
        );
    }

    #[test]
    fn only_selected_trigger_modes_and_the_intervening_condition_read_mana_sources() {
        use super::{Condition, ContextMask, Effect, Modes, Program, TriggerCarrier, TriggerRule};

        let sources = ContextMask::TRIGGERING_SPELL_MANA_SOURCES;
        let condition = Condition::TriggeringSpellManaFrom(Default::default());
        let program = Program::from(Modes {
            modes: vec![
                vec![Effect::CopyTriggeringObject],
                vec![Effect::If {
                    condition: Box::new(condition.clone()),
                    then: vec![Effect::draw_cards(1.into())],
                    otherwise: vec![],
                }],
            ],
            ..Default::default()
        });
        let rule = TriggerRule {
            program: &program,
            event: TriggerCarrier::Delayed,
            intervening_if: None,
        };
        assert!(rule.context_reads().reads(sources));
        assert!(!rule.context_for_modes(Some(&[0])).reads(sources));
        assert!(rule.context_for_modes(Some(&[1])).reads(sources));
        assert!(TriggerRule {
            intervening_if: Some(&condition),
            ..rule
        }
        .context_for_modes(Some(&[0]))
        .reads(sources));
    }

    #[test]
    fn prepared_preserves_a_nested_once_each_turn_limit() {
        let prepared = |condition| TriggerCondition::Prepared {
            condition: Box::new(condition),
        };
        assert!(!prepared(TriggerCondition::YouCastThis).once_each_turn());
        assert!(prepared(TriggerCondition::OnceEachTurn {
            max: 1,
            condition: Box::new(TriggerCondition::YouCastThis),
        })
        .once_each_turn());
    }
    #[test]
    fn counter_unless_pays_names_its_object_for_reads_and_targeting() {
        use crate::ability::{
            ContextMask, Effect, ObjectSelector, PaymentCost, TargetSpec, TriggeredAbility,
        };
        let tax = |what| Effect::CounterUnlessPays {
            what,
            cost: Box::new(PaymentCost::Life(1)),
            x: None,
            exile_if: None,
            if_paid: Vec::new(),
        };
        let ward = TriggeredAbility::ward(PaymentCost::Life(1));
        let TriggeredAbility { program, .. } = &ward;
        assert!(program
            .context_reads()
            .reads(ContextMask::TRIGGERING_OBJECT));
        assert!(program.all_effects().all(|e| e.declared_target().is_none()));
        let targeted = tax(ObjectSelector::target(TargetSpec::spell()));
        assert!(!targeted
            .context_reads()
            .reads(ContextMask::TRIGGERING_OBJECT));
        assert!(targeted.declared_target().is_some());
    }
    #[test]
    fn exhaustive_reads_report_source_and_payment_context() {
        use super::{
            BoundController, CastFrom, CastWindow, Condition, ContextMask as R, EffectValue,
            Except, ObjectClause, ObjectSelector, PaymentCost, PlayerSelector, TargetRelation,
            TargetRequirement, TargetSpec,
        };
        use crate::card::{LoyaltyCost, SacrificeCost};
        use crate::payment::Toward;
        use crate::predicate::CardPredicate;

        let cost = PaymentCost::GenericMana(Box::new(
            ObjectSelector::This.property(super::ObjectProperty::Power, super::Aggregate::Sum),
        ));
        assert!(cost.context_reads().reads(R::SOURCE_POWER));
        assert!(cost.mana().is_none());
        assert!(!cost.moves_library_card());

        let chosen = |except| ObjectSelector::Chosen {
            clause: Box::new(ObjectClause::default()),
            except: Some(except),
        };
        assert!(chosen(Except::Remembered)
            .context_reads()
            .reads(R::REMEMBERED));
        assert!(chosen(Except::This).context_reads().reads(R::SOURCE_OBJECT));
        assert!(!chosen(Except::Moved)
            .context_reads()
            .reads(R::SOURCE_OBJECT));
        let each = ObjectSelector::Each(Box::new(super::EachSelector {
            controller: Some(BoundController::ChosenPlayer),
            except: Some(Except::This),
            ..super::EachSelector::new(ObjectClause::default())
        }));
        assert!(
            each.context_reads().reads(R::SOURCE_OBJECT)
                && each.context_reads().reads(R::SOURCE_RECORDED_STATE)
        );
        assert!(PlayerSelector::SourceOwner
            .context_reads()
            .reads(R::SOURCE_OBJECT));

        assert!(Condition::PaidToward(Toward::Alternative)
            .context_reads()
            .reads(R::SOURCE_CAST_PAYMENT));
        assert!(Condition::SourceTapped.context_reads().reads(R::SOURCE_LKI));
        assert!(Condition::SourceHarnessed
            .context_reads()
            .reads(R::SOURCE_RECORDED_STATE));
        assert!(!Condition::SourceHarnessed
            .context_reads()
            .reads(R::SOURCE_OBJECT));
        assert!(Condition::SourceAttackingAlone
            .context_reads()
            .reads(R::SOURCE_OBJECT));
        let target_matches = |another| Condition::TargetMatches {
            whose: Default::default(),
            another,
            predicate: CardPredicate::default(),
        };
        assert!(target_matches(true).context_reads().reads(R::SOURCE_OBJECT));
        assert!(!target_matches(false)
            .context_reads()
            .reads(R::SOURCE_OBJECT));

        let sacrifice = |another| {
            PaymentCost::Sacrifice(SacrificeCost {
                count: 1,
                predicate: CardPredicate::default(),
                another,
                attached_to_source: false,
                distinct_names: false,
            })
        };
        assert!(sacrifice(true).context_reads().reads(R::SOURCE_OBJECT));
        assert!(!sacrifice(false).context_reads().reads(R::SOURCE_OBJECT));
        assert!(PaymentCost::Loyalty(LoyaltyCost::MinusX)
            .context_reads()
            .reads(R::SOURCE_OBJECT));
        assert!(!PaymentCost::Forage.context_reads().reads(R::SOURCE_OBJECT));

        let window = CastWindow::new(CastFrom::Objects(ObjectSelector::Triggering));
        assert!(window.context_reads().reads(R::TRIGGERING_OBJECT));

        let spec = TargetSpec::opponent();
        let another = TargetRequirement::another(spec.clone());
        assert!(another.context_reads().reads(R::SOURCE_OBJECT));
        let kicked = TargetRequirement {
            up_to_if_kicked: Some(2),
            ..TargetRequirement::one(spec.clone())
        };
        assert!(kicked.context_reads().reads(R::SOURCE_CAST_PAYMENT));
        let host = TargetRequirement {
            relation: Some(TargetRelation::OtherThanHost),
            ..TargetRequirement::one(spec)
        };
        assert!(host.context_reads().reads(R::SOURCE_ATTACHMENT));
        assert!(!host.context_reads().reads(R::SOURCE_OBJECT));

        let this_power = ObjectSelector::This.property(
            crate::ability::ObjectProperty::Power,
            crate::ability::Aggregate::Sum,
        );
        assert!(this_power.context_reads().reads(R::SOURCE_POWER));
        assert!(!this_power.context_reads().reads(R::SOURCE_LKI));
        assert!(!EffectValue::Fixed(1).context_reads().reads(R::SOURCE_POWER));
    }

    #[test]
    fn effects_report_values_durations_and_deferred_programs() {
        use super::{
            ContextMask as R, Effect, EffectDuration, EffectValue, Modes, ObjectSelector,
            PlayerSelector, Program,
        };
        use crate::effect::{CopyException, Modification};
        use crate::permission::{PlayDuration, PlayTerms};

        let paid = || EffectValue::StationAmount;
        let token = |count, base_pt| Effect::CreateToken {
            token: "token.test".into(),
            count,
            tapped_and_attacking: false,
            tapped: false,
            base_pt,
            attach_to: None,
            attacking: false,
            blocking: None,
        };
        let copy = |count, exceptions| Effect::CreateTokenCopy {
            count,
            of: ObjectSelector::This,
            exceptions,
            tapped: false,
            tapped_and_attacking: false,
        };

        // Every direct value slot publishes the paid-cost amount.
        let geralf = token(EffectValue::Fixed(1), Some(Box::new((paid(), paid()))));
        assert_eq!(geralf.paid_cost_amount(), Some(paid()));
        assert_eq!(copy(paid(), vec![]).paid_cost_amount(), Some(paid()));
        let repeat = Effect::Repeat {
            count: paid(),
            effect: Box::new(Effect::Learn),
        };
        assert_eq!(repeat.paid_cost_amount(), Some(paid()));
        let pump = Effect::until_end_of_turn(
            ObjectSelector::This,
            Modification::ModifyPt {
                power: paid(),
                toughness: EffectValue::Fixed(0),
            },
        );
        assert_eq!(pump.paid_cost_amount(), Some(paid()));
        let exception = copy(
            EffectValue::Fixed(1),
            vec![CopyException::SetBasePt {
                power: Some(paid()),
                toughness: None,
            }],
        );
        assert_eq!(exception.paid_cost_amount(), Some(paid()));
        assert_eq!(token(EffectValue::Fixed(1), None).paid_cost_amount(), None);

        // Source-bound durations read the source object.
        let affected = |duration| Effect::ApplyContinuous {
            affected: ObjectSelector::Triggering,
            modification: Modification::SwitchPt,
            duration,
        };
        assert!(affected(EffectDuration::WhileSourceOnBattlefield)
            .context_reads()
            .reads(R::SOURCE_OBJECT));
        assert!(!affected(EffectDuration::EndOfTurn)
            .context_reads()
            .reads(R::SOURCE_OBJECT));
        let grant = |until| Effect::GrantPlay {
            keyword: None,
            what: ObjectSelector::Triggering,
            until,
            terms: Box::new(PlayTerms::default()),
            to_owner: false,
        };
        assert!(grant(PlayDuration::WhileSourceFunctions)
            .context_reads()
            .reads(R::SOURCE_OBJECT));
        assert!(!grant(PlayDuration::ThisTurn)
            .context_reads()
            .reads(R::SOURCE_OBJECT));

        // Instructions that touch the source or its records.
        assert!(Effect::Train.context_reads().reads(R::SOURCE_OBJECT));
        assert!(!Effect::Learn.context_reads().reads(R::SOURCE_OBJECT));
        assert!(Effect::MayOnceEachTurn { effects: vec![] }
            .context_reads()
            .reads(R::SOURCE_RECORDED_STATE));
        let modal = |unchosen| {
            Program::from(Modes {
                unchosen,
                ..Modes::default()
            })
        };
        assert!(modal(true).context_reads().reads(R::SOURCE_RECORDED_STATE));
        assert!(!modal(false).context_reads().reads(R::SOURCE_RECORDED_STATE));

        // A reflexive trigger keeps its program's reads but not the selection.
        let when_you_do = |x| Effect::WhenYouDo {
            per_created_token: None,
            intervening_if: None,
            x,
            program: Program::Effects(vec![Effect::until_end_of_turn(
                ObjectSelector::Selected,
                Modification::ModifyPt {
                    power: EffectValue::X,
                    toughness: EffectValue::Fixed(0),
                },
            )]),
        };
        assert!(when_you_do(None).context_reads().reads(R::ANNOUNCED_X));
        assert!(!when_you_do(Some(Box::new(EffectValue::Fixed(1))))
            .context_reads()
            .reads(R::ANNOUNCED_X));
        assert!(!when_you_do(None).context_reads().reads(R::SELECTED));

        // A delayed trigger runs later from this source, with only its reads.
        let delayed = Effect::TakeExtraTurn {
            who: PlayerSelector::You,
            during: vec![Effect::Train, Effect::CopyTriggeringObject],
        };
        assert_eq!(delayed.context_reads(), R::SOURCE_OBJECT);
    }
}

impl crate::walk::Walk for GrantKey {
    fn walk(&self, v: &mut dyn crate::walk::Visitor) {
        v.node(self);
    }
}

impl crate::walk::Walk for AbilityKey {
    fn walk(&self, v: &mut dyn crate::walk::Visitor) {
        v.node(self);
        self.set.walk(v);
    }
}

fn is_one_attacker(count: &usize) -> bool {
    *count == 1
}

fn is_library_zone(zone: &ZoneType) -> bool {
    *zone == ZoneType::Library
}

fn is_one_trigger(max: &u8) -> bool {
    *max == 1
}

#[test]
fn additional_cost_reads_require_cast_context() {
    for (alias, kind) in [
        (Condition::GiftPromised, AdditionalCostKind::Gift),
        (Condition::OffspringPaid, AdditionalCostKind::Offspring),
    ] {
        let canonical = Condition::AdditionalCostPaid(kind);
        assert_eq!(alias.additional_cost_paid(), Some(kind));
        assert_eq!(
            alias.additional_cost_paid(),
            canonical.additional_cost_paid()
        );
        assert_eq!(alias.needs(), canonical.needs());
        assert_eq!(
            alias
                .context_reads()
                .reads(ContextMask::SOURCE_CAST_PAYMENT),
            canonical
                .context_reads()
                .reads(ContextMask::SOURCE_CAST_PAYMENT)
        );
    }
    assert_eq!(Condition::Kicked.additional_cost_paid(), None);
    for condition in [
        Condition::AdditionalCostPaid(AdditionalCostKind::Bargain),
        Condition::OffspringPaid,
        Condition::GiftPromised,
    ] {
        assert!(condition
            .context_reads()
            .reads(ContextMask::SOURCE_CAST_PAYMENT));
        assert_eq!(condition.needs(), ValueNeeds::SOURCE);
    }
    let count = EffectValue::TimesAdditionalCostPaid(AdditionalCostKind::Squad);
    assert!(count
        .context_reads()
        .reads(ContextMask::SOURCE_CAST_PAYMENT));
    assert_eq!(count.needs(), ValueNeeds::ANNOUNCED_COSTS);
}

#[test]
fn conditions_propagate_source_context() {
    let monarch = Condition::Monarch {
        who: PlayerSelector::AttachedController,
    };
    assert!(monarch
        .context_reads()
        .reads(ContextMask::SOURCE_ATTACHMENT));
    assert_eq!(monarch.needs(), ValueNeeds::SOURCE);

    let solved = Condition::SourceMatches(
        CardPredicate::default()
            .with(|fields| fields.designation = Some(crate::permanent::Designation::Solved)),
    );
    assert!(solved.context_reads().reads(ContextMask::SOURCE_LKI));
    assert!(solved
        .context_reads()
        .reads(ContextMask::SOURCE_RECORDED_STATE));
    assert_eq!(solved.needs(), ValueNeeds::SOURCE);
}

#[test]
fn cast_payment_reads_require_distinct_evaluation_bindings() {
    let squad = EffectValue::TimesAdditionalCostPaid(AdditionalCostKind::Squad);
    let kicker = EffectValue::TimesKicked;
    assert_eq!(squad.context_reads(), ContextMask::SOURCE_CAST_PAYMENT);
    assert_eq!(squad.context_reads(), kicker.context_reads());
    assert!(squad.needs().fits(ValueNeeds::SPELL_PRICING));
    assert!(!kicker.needs().fits(ValueNeeds::SPELL_PRICING));
    assert!(squad
        .needs()
        .union(kicker.needs())
        .fits(ValueNeeds::RESOLUTION));
    assert_eq!(std::mem::size_of::<ValueNeeds>(), 1);
    assert_eq!(std::mem::size_of::<ContextMask>(), 2);
}
