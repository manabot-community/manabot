// payment.rs
// Paying a cost. An announced cast or activation is a `Payment`: its
// `Operation`, the `CostComponent`s still owed and the receipt of what has
// paid. A payment made during resolution is a `PaymentProgress` owing one
// component. Both pay pips through `pay_pip_with` and share the waterbend and
// life steps; a new cost kind is one `CostComponent` variant, its line in
// `Game::cost_components` and its arms here.

use super::history_reads::PlayerHistoryFact;
use smallvec::SmallVec;
use std::{
    borrow::{Borrow, Cow},
    collections::BTreeMap,
    sync::{Arc, LazyLock},
};

use crate::{
    agent::action::{Action, AgentError},
    cards::names::{NameOption, NameScope},
    flow::{
        decision::{
            Decision, Execution, Frame, FrameEnv, ResolutionRef, ReturnAction, RootCompletion,
            SpendCompletion, SuspendedResolution,
        },
        event::GameEvent,
        game::{serialize_announced_ability, ActivationSource, CastChoices, Game, PendingChoice},
        proposed_event::{
            CounterProvenance, DiscardCause, EventBatch, EventBinding, EventCause, ProposedEvent,
            ZoneEntry,
        },
        statics::Asker,
    },
    state::subtype::{canonical_subtype, creature_type_names},
    state::{
        ability::{
            Effect, EffectValue, LibraryEnd, ObjectClause, ObjectProperty, ObjectSelector,
            PaymentCost, Program, PropertyValue,
        },
        card::{
            ActivatedAbilityDefinition, CardTypeSet, EffectiveActivation, Restriction,
            SacrificeCost, TapCost,
        },
        game_object::{ObjectId, PermanentId, PlayerId, Target, Timestamp},
        mana::{Color, ManaCost, SpendingContext},
        payment::{How, PaymentReceipt, Toward},
        permanent::{CounterKind, Counters},
        permission::{PlayCost, StaticPlay},
        predicate::CardPredicate,
        stack_object::TargetAnswers,
        zone::ZoneType,
    },
};

#[derive(Clone, Copy)]
pub(super) struct SacrificeCandidate {
    pub id: PermanentId,
    /// Local index of the current name for a different-names cost.
    pub name: Option<usize>,
}

impl SacrificeCandidate {
    pub(super) fn group_by_name<'a>(
        ids: impl Iterator<Item = PermanentId> + 'a,
        board: Option<&'a super::statics::LayerBoard>,
    ) -> impl Iterator<Item = Self> + 'a {
        let mut names = BTreeMap::new();
        ids.filter_map(move |id| {
            let name = if let Some(board) = board {
                let name = board.view(id).name;
                if name.is_empty() {
                    return None;
                }
                let next = names.len();
                Some(*names.entry(name).or_insert(next))
            } else {
                None
            };
            Some(Self { id, name })
        })
    }
}

/// One option of a creature-type choice: a type, or a group of types with
/// its first and last.
#[derive(Clone, Copy, Debug)]
pub(crate) enum BeholdTypeOption {
    Type(&'static str),
    Group(NameScope, [&'static str; 2]),
}

/// A fully announced spell or activation (CR 601.2a-e, 602.2).
/// Live activations own the finalized definition. Feasibility probes borrow it.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub enum Operation<A = Box<EffectiveActivation>> {
    Spell {
        #[serde(rename = "card")]
        object: ObjectId,
        #[serde(flatten)]
        cast: CastChoices,
        /// One-shot cost records that matched when this spell's cost was fixed.
        #[serde(skip_serializing_if = "Vec::is_empty")]
        next_spell_costs: Vec<Timestamp>,
        /// CR 601.2a–i. Keep the chosen ability if its source leaves during payment.
        /// The serialized route already identifies the source and slot.
        #[serde(skip)]
        latched_static: Option<Arc<StaticPlay>>,
    },
    Activation {
        #[serde(
            flatten,
            serialize_with = "crate::state::stack_object::serialize_ability_modes"
        )]
        bound: crate::state::bound_program::BoundProgram,
        source: ActivationSource,
        ability_index: usize,
        #[serde(
            serialize_with = "serialize_announced_ability",
            bound(serialize = "A: Borrow<EffectiveActivation>")
        )]
        ability: A,
        #[serde(skip_serializing_if = "Option::is_none")]
        copiable_ability: Option<std::sync::Arc<crate::state::effect::CopyException>>,
        #[serde(flatten, serialize_with = "TargetAnswers::serialize_activated")]
        answers: TargetAnswers,
        /// The announced value of X (CR 602.2b, 601.2b).
        #[serde(skip_serializing_if = "crate::state::is_zero")]
        x: i32,
    },
}

impl<A> Operation<A> {
    pub(crate) fn activation(
        source: ActivationSource,
        ability_index: usize,
        ability: A,
        x: i32,
    ) -> Self {
        Self::Activation {
            bound: Default::default(),
            source,
            ability_index,
            ability,
            copiable_ability: None,
            answers: TargetAnswers::default(),
            x,
        }
    }

    /// The spell being cast, if this is a cast.
    pub fn spell(&self) -> Option<ObjectId> {
        self.spell_cast().map(|(object, _)| object)
    }

    fn spell_cast(&self) -> Option<(ObjectId, &CastChoices)> {
        match self {
            Self::Spell { object, cast, .. } => Some((*object, cast)),
            Self::Activation { .. } => None,
        }
    }
}

/// One part of a total cost. The mana step separates early choices (such
/// as a sacrifice) from printed graveyard exiles. Life and source costs
/// are paid as the payment completes.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub enum CostComponent {
    /// Tap other untapped creatures for crew or saddle. `power` is the
    /// threshold minus the signed power selected on the pre-payment board
    /// (CR 107.1b). No creature taps until the selection is complete.
    TapPower {
        power: i64,
        toward: Toward,
        #[serde(skip_serializing_if = "Vec::is_empty")]
        selected: Vec<ObjectId>,
    },
    /// Sacrifice any number of creatures with total power `power` or more
    /// (CR 118.3). `power` is the threshold minus the signed power of the
    /// creatures chosen so far (CR 107.1b); they wait on the receipt and are
    /// sacrificed together when the payment completes.
    SacrificePower {
        power: i64,
    },
    /// CR 107.1c, 602.2b. Chosen permanents are reserved on the receipt.
    ExileTotalManaValue {
        predicate: Box<CardPredicate>,
        another: bool,
        owed: u8,
    },
    /// "Tap N untapped [predicate] you control"; `count` is what is still
    /// owed, and the second value is the part of the cost the taps pay. A
    /// station tap is another creature than the source (CR 702.184a).
    Tap(TapCost, Toward),
    /// "Discard a card".
    Discard,
    /// "Discard a card at random" (CR 701.9b), paid while resolving.
    DiscardAtRandom,
    /// "Discard your hand" (`PaymentCost::DiscardHand`).
    DiscardHand,
    RevealChosen,
    AnyOf(Vec<Vec<CostComponent>>),
    Exile {
        what: ObjectSelector,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        linked: bool,
    },
    /// Behold `remaining` more distinct matching cards (CR 701.4a); with
    /// `exile`, each is exiled and linked to the spell's permanent.
    Behold {
        predicate: Box<CardPredicate>,
        remaining: u8,
        exile: bool,
        /// The chosen type, for "of that type" (CR 205.3m).
        creature_type: Option<String>,
    },
    /// "Choose a creature type and behold `count` of that type" before the
    /// type is chosen (CR 601.2b, 701.4a); `scope` is the group of payable
    /// types the chooser has narrowed to.
    BeholdChosenType {
        predicate: Box<CardPredicate>,
        count: u8,
        scope: Option<NameScope>,
    },
    /// Blight N (CR 701.68a): choose a creature to take `-1/-1` counters.
    Blight(u16),
    /// Choose an object `PaymentCost::Choose` names.
    Choose(Box<ObjectClause>),
    Reveal(Box<CardPredicate>),
    /// "Discard a [predicate] card" as an announced activation cost.
    DiscardMatching(Box<CardPredicate>),
    /// Exile a matching card from hand, other than the spell it pays for
    /// (`PaymentCost::ExileFromHand`).
    ExileFromHand {
        // Keep the original predicate-only wire shape for pitch spells.
        #[serde(flatten)]
        predicate: Box<CardPredicate>,
        #[serde(skip_serializing_if = "single_card")]
        remaining: u8,
        #[serde(skip_serializing_if = "alternative_cost")]
        toward: Toward,
    },
    /// Unattach a matching permanent from the source (CR 701.3d).
    Unattach(Box<CardPredicate>),
    /// Sacrifice matching permanents; the second value is the part of the
    /// cost the sacrifice pays.
    Sacrifice(SacrificeCost, Toward),
    /// "Return a [predicate] you control to its owner's hand" (CR 118.3).
    ReturnToHand(SacrificeCost, Toward),
    /// Forage (CR 701.61a): sacrifice a Food, or exile
    /// three cards from the payer's graveyard, `exiled` of them chosen so
    /// far. The first card chosen commits to that branch; the chosen cards
    /// are reserved on the receipt and exiled with the other chosen costs
    /// (`CostStage`).
    Forage {
        exiled: u8,
    },
    /// Choose `remaining` more cards matching `predicate` from the payer's
    /// graveyard one at a time, once the mana is paid, so a card a mana
    /// ability put there can pay (CR 601.2g-h). Each choice is reserved on
    /// the receipt; the cards are exiled with the other chosen costs, in one
    /// event.
    ExileFromGraveyard {
        predicate: CardPredicate,
        remaining: u8,
    },
    /// Choose any number of `predicate` cards from the payer's graveyard,
    /// one at a time, until the chosen cards hold `min_symbols` of `color`'s
    /// mana symbols (`symbols` so far); then the payer may finish or add
    /// more. Each choice is reserved on the receipt and all are exiled
    /// together with the other chosen costs.
    ExileFromGraveyardSymbols {
        predicate: CardPredicate,
        color: Color,
        min_symbols: u16,
        symbols: u16,
    },
    /// Choose any number of `predicate` cards from the payer's graveyard,
    /// one at a time, until the chosen cards hold `min_types` distinct card
    /// types (`types` so far, CR 205.2a); then the payer may finish or add
    /// more. Each choice is reserved on the receipt and all are exiled
    /// together with the other chosen costs.
    ExileFromGraveyardCardTypes {
        predicate: CardPredicate,
        min_types: u8,
        types: CardTypeSet,
    },
    /// Craft's materials (CR 702.167a): `chosen` so far of at least `min`
    /// other permanents you control or cards in your graveyard matching
    /// `predicate`, chosen one at a time. Each choice is reserved on the
    /// receipt; permanents and cards are exiled together with the other
    /// chosen costs.
    Craft {
        predicate: CardPredicate,
        min: u8,
        slots: Vec<CardPredicate>,
        chosen: u8,
    },
    /// The mana still owed, and how its payer may pay part of it without
    /// mana. Each such payment is a contribution and reduces `cost`.
    Mana {
        cost: ManaCost,
        help: Help,
    },
    /// The artifact or creature just tapped could pay more than one thing
    /// of the mana owed (`Game::help_taps`): choose which, such as a color
    /// or {1} by convoke (CR 702.51a), or {1} by convoke or by waterbending.
    TapPays {
        tapped: ObjectId,
        options: Vec<TapPayment>,
    },
    /// Reserve `remaining` counters from the objects `from` names. If
    /// `kind` is absent, the payer can choose any kind.
    RemoveCounters {
        from: ObjectSelector,
        kind: Option<CounterKind>,
        remaining: u16,
        choosing_from: Option<ObjectId>,
    },
    /// "Pay N life" (CR 119.4): an ability's life cost, or a spell's life
    /// paid rather than its other cost.
    Life(u32),
    /// Two life for a pip under a static payment permission.
    LifeForMana(CostPip),
    /// "Get N [kind] counters" (CR 122.1): the paying player gets them,
    /// through counter replacements, as the payment is accepted. Resolving
    /// payments only (ward).
    GetCounters(CounterKind, u16),
    RemovePlayerCounters(CounterKind, u16),
    #[serde(rename = "RemoveCounters")]
    RemoveSourceCounters(CounterKind, i32),
    /// "Put N [kind] counters on this" (CR 118.3): always payable while the
    /// source is on the battlefield.
    AddCounters(CounterKind, u16),
    /// The signed loyalty-symbol cost fixed at CR 601.2f, including zero.
    Loyalty(i32),
    /// What the source itself pays: its own {T} (`Tapped`), "sacrifice this"
    /// (`Sacrificed`), "exile this" (`Exiled`) or, for an ability that
    /// functions from hand, "discard this card" (`Discarded`).
    Source(How),
    /// What the permanent granting this ability pays (`Tapped`, `Exiled` or
    /// `Sacrificed`), like `Source` for the grant's own source (CR 109.2).
    Grantor(ObjectId, How),
    /// CR 119.7: an opponent gains life as the payment completes.
    OpponentGainsLife(u32),
    /// CR 701.59a. Reserve cards until the payer finishes at or above the threshold.
    CollectEvidence {
        min_value: u16,
        value: u16,
        /// CR 607.2a: the exiled cards link to the source permanent.
        linked: bool,
    },
}

fn single_card(remaining: &u8) -> bool {
    *remaining == 1
}
fn alternative_cost(toward: &Toward) -> bool {
    *toward == Toward::Alternative
}

/// Evidence leaves with the rest of the payment; linked evidence is linked
/// to the source when it does (CR 607.2a).
fn evidence_toward(linked: bool) -> Toward {
    if linked {
        Toward::LinkedGraveyardExile
    } else {
        Toward::GraveyardExile
    }
}

fn exile_toward(linked: bool) -> Toward {
    if linked {
        Toward::LinkedExile
    } else {
        Toward::Printed
    }
}

impl CostComponent {
    /// CR 701.59a: each cost needs distinct cards from the same graveyard.
    pub(super) fn evidence_needed(owed: &[Self]) -> Option<u16> {
        owed.iter()
            .filter_map(|component| match component {
                Self::CollectEvidence {
                    min_value, value, ..
                } => Some(min_value.saturating_sub(*value)),
                _ => None,
            })
            .reduce(u16::saturating_add)
    }

    pub(super) fn check_graveyard_threshold(&self) -> Result<(), &'static str> {
        match self {
            Self::ExileFromGraveyardSymbols {
                min_symbols,
                symbols,
                ..
            } => (symbols >= min_symbols)
                .then_some(())
                .ok_or("more mana symbols are owed"),
            Self::ExileFromGraveyardCardTypes {
                min_types, types, ..
            } => (types.len() >= usize::from(*min_types))
                .then_some(())
                .ok_or("more card types are owed"),
            Self::Craft {
                min, chosen, slots, ..
            } => (usize::from(*chosen)
                >= if slots.is_empty() {
                    usize::from(*min)
                } else {
                    slots.len()
                })
            .then_some(())
            .ok_or("more craft materials are owed"),
            Self::CollectEvidence {
                min_value, value, ..
            } => (value >= min_value)
                .then_some(())
                .ok_or("more mana value is owed"),
            _ => Err("the current cost cannot be completed"),
        }
    }

    fn fixed_departure(&self, source: Option<ObjectId>) -> Option<ObjectId> {
        match self {
            Self::Source(how) if how.leaves_battlefield() => source,
            Self::Grantor(object, how) if how.leaves_battlefield() => Some(*object),
            _ => None,
        }
    }

    fn object_cost_how(&self) -> How {
        match self {
            Self::ReturnToHand(..) => How::Returned,
            _ => How::Sacrificed,
        }
    }

    fn chosen_after_mana(&self) -> bool {
        matches!(
            self,
            Self::ExileFromGraveyard { .. }
                | Self::ExileFromGraveyardSymbols { .. }
                | Self::ExileFromGraveyardCardTypes { .. }
                | Self::Craft { .. }
                | Self::CollectEvidence { .. }
        ) || self.is_tapped_return()
    }

    pub(crate) fn label(&self) -> String {
        use crate::agent::ability_description::{
            cost_description, counter_description, predicate_description,
        };
        match self {
            Self::Mana { cost, .. } => format!("Pay {}", cost_description(cost)),
            Self::Behold {
                predicate,
                remaining,
                exile,
                ..
            } => {
                crate::agent::ability_description::behold_description(predicate, *remaining, *exile)
            }
            Self::BeholdChosenType { count, .. } => format!("Behold {count} of a chosen type"),
            Self::Blight(count) => format!("Blight {count}"),
            Self::Choose(clause) => crate::agent::ability_description::choose_description(clause),
            Self::Reveal(_) => "Reveal a card".into(),
            Self::Discard => "Discard a card".into(),
            Self::DiscardMatching(predicate) => format!(
                "Discard {}",
                crate::agent::ability_description::predicate_description(predicate, "a card")
            ),
            Self::DiscardAtRandom => "Discard a card at random".into(),
            Self::RevealChosen => "Reveal the creature type you chose".into(),
            Self::DiscardHand => "Discard your hand".into(),
            Self::Life(life) => format!("Pay {life} life"),
            Self::OpponentGainsLife(life) => format!("An opponent gains {life} life"),
            Self::RemovePlayerCounters(kind, count) => format!(
                "Pay {}",
                crate::agent::ability_description::counters_description(*count, Some(*kind))
            ),
            Self::GetCounters(kind, count) => {
                format!("Get {count} {} counters", counter_description(*kind))
            }
            Self::Sacrifice(cost, _) if cost.count == 1 => format!(
                "Sacrifice {}",
                predicate_description(&cost.predicate, "a permanent")
            ),
            Self::Sacrifice(cost, _) => format!("Sacrifice {} permanents", cost.count),
            Self::ReturnToHand(cost, _) if cost.count == 1 => format!(
                "Return {} to its owner's hand",
                predicate_description(&cost.predicate, "a permanent")
            ),
            Self::ReturnToHand(cost, _) => {
                format!("Return {} permanents to their owner's hand", cost.count)
            }
            Self::Forage { .. } => "Forage".into(),
            Self::RemoveCounters { .. } => "Remove counters".into(),
            Self::Exile { .. } => "Exile a card".into(),
            Self::ExileFromGraveyard { remaining, .. } => {
                format!("Exile {remaining} cards from your graveyard")
            }
            Self::ExileFromGraveyardSymbols {
                color, min_symbols, ..
            } => format!(
                "Exile cards from your graveyard with {min_symbols} {} symbols",
                crate::agent::ability_description::color_word(*color)
            ),
            Self::ExileFromGraveyardCardTypes { min_types, .. } => {
                format!("Exile cards from your graveyard with {min_types} card types")
            }
            Self::Craft { min, .. } => format!("Exile {min} or more craft materials"),
            Self::CollectEvidence { min_value, .. } => format!("Collect evidence {min_value}"),
            _ => "Pay cost".into(),
        }
    }

    /// One `AnyOf` branch's parts, as the alternative's label.
    pub(crate) fn branch_label(parts: &[Self]) -> String {
        parts.iter().map(Self::label).collect::<Vec<_>>().join(", ")
    }

    /// Mana owed with no help.
    pub fn mana(cost: ManaCost) -> Self {
        Self::Mana {
            cost,
            help: Help::default(),
        }
    }

    /// Whether this return requires a tapped permanent, so mana abilities may
    /// tap one before it is chosen (CR 601.2g-h, 702.188a).
    pub(crate) fn is_tapped_return(&self) -> bool {
        matches!(self, Self::ReturnToHand(cost, _) if cost.predicate.requires_tapped())
    }

    /// Every way to pay `components`, choosing one branch of each `AnyOf`,
    /// in printed order.
    pub(crate) fn alternatives(components: Vec<Self>) -> Vec<Vec<Self>> {
        let mut branches = vec![Vec::new()];
        for component in components {
            if let Self::AnyOf(choices) = component {
                let options: Vec<Vec<Self>> =
                    choices.into_iter().flat_map(Self::alternatives).collect();
                branches = branches
                    .iter()
                    .flat_map(|prefix| {
                        options
                            .iter()
                            .map(move |choice| prefix.iter().chain(choice).cloned().collect())
                    })
                    .collect();
            } else {
                for branch in &mut branches {
                    branch.push(component.clone());
                }
            }
        }
        branches
    }

    /// `resolving` with the printed sacrifice or return part credited to `toward`.
    pub fn resolving_toward(cost: &PaymentCost, toward: Toward) -> Vec<Self> {
        Self::resolving(cost)
            .into_iter()
            .map(|component| match component {
                Self::ExileFromHand {
                    predicate,
                    remaining,
                    ..
                } => Self::ExileFromHand {
                    predicate,
                    remaining,
                    toward,
                },
                Self::ReturnToHand(cost, Toward::Printed) => Self::ReturnToHand(cost, toward),
                Self::Sacrifice(cost, Toward::Printed) => Self::Sacrifice(cost, toward),
                other => other,
            })
            .collect()
    }

    /// What a resolving effect's `cost` owes as its payment decision is
    /// made: the one place a definition's `PaymentCost` becomes components.
    /// A waterbend cost is its generic mana, all of which taps may pay.
    pub fn resolving(cost: &PaymentCost) -> Vec<Self> {
        Self::from_cost(cost, None)
    }

    pub(super) fn merge_hand_exiles(next: &mut Self, prior: &mut Self) -> bool {
        let Self::ExileFromHand {
            predicate,
            remaining,
            toward,
        } = prior
        else {
            return false;
        };
        let Self::ExileFromHand {
            predicate: other,
            remaining: count,
            toward: purpose,
        } = next
        else {
            return false;
        };
        if predicate != other || toward != purpose {
            return false;
        }
        let Some(total) = remaining.checked_add(*count) else {
            return false;
        };
        *remaining = total;
        true
    }

    pub(super) fn for_cast(cost: &PaymentCost, x: u8) -> Vec<Self> {
        Self::from_cost(cost, Some(x))
    }

    fn from_cost(cost: &PaymentCost, cast_x: Option<u8>) -> Vec<Self> {
        match cost {
            PaymentCost::Mana(cost) => vec![Self::mana(cost.clone())],
            // A spell's {X} is fixed and its help computed with the cast
            // (`Game::cast_waterbend_generic`).
            PaymentCost::Waterbend { generic, x } => vec![Self::Mana {
                cost: ManaCost {
                    x: *x,
                    ..ManaCost::default().with_generic(*generic)
                },
                help: Help {
                    waterbend: *generic,
                    ..Help::default()
                },
            }],
            // CR 601.2b, f: the cast's announced X fixes the life owed.
            PaymentCost::LifeValue(value) if matches!(**value, EffectValue::X) => cast_x
                .filter(|&x| x != 0)
                .map(|x| Self::Life(u32::from(x)))
                .into_iter()
                .collect(),
            // Other values are read when the resolving ability starts paying.
            PaymentCost::LifeValue(_)
            | PaymentCost::GenericMana(_)
            | PaymentCost::RemoveCountersValue { .. }
            | PaymentCost::ObjectManaCost { .. } => Vec::new(),
            // Owed from the spell's targets by `spell_cost_branches_targeting`.
            PaymentCost::CollectEvidenceValue(_) => Vec::new(),
            // Announced by the resolving effect's `ChoosePaymentX`.
            PaymentCost::CollectEvidenceX => Vec::new(),
            PaymentCost::GetCounters { kind, count } => vec![Self::GetCounters(*kind, *count)],
            PaymentCost::Discard => vec![Self::Discard],
            PaymentCost::DiscardAtRandom => vec![Self::DiscardAtRandom],
            PaymentCost::RevealChosen => vec![Self::RevealChosen],
            PaymentCost::DiscardHand => vec![Self::DiscardHand],
            PaymentCost::DiscardMatching(predicate) => {
                vec![Self::DiscardMatching(predicate.clone())]
            }
            PaymentCost::Forage => vec![Self::Forage { exiled: 0 }],
            PaymentCost::ExileFromGraveyard { predicate, count } if *count > 0 => {
                vec![Self::ExileFromGraveyard {
                    predicate: predicate.clone(),
                    remaining: *count,
                }]
            }
            PaymentCost::ExileFromGraveyard { .. } => Vec::new(),
            PaymentCost::ExileFromGraveyardSymbols {
                predicate,
                color,
                min_symbols,
            } => vec![Self::ExileFromGraveyardSymbols {
                predicate: predicate.clone(),
                color: *color,
                min_symbols: *min_symbols,
                symbols: 0,
            }],
            PaymentCost::ExileFromGraveyardCardTypes {
                predicate,
                min_types,
            } => vec![Self::ExileFromGraveyardCardTypes {
                predicate: predicate.clone(),
                min_types: *min_types,
                types: CardTypeSet::default(),
            }],
            PaymentCost::Craft {
                predicate,
                min,
                slots,
            } => vec![Self::Craft {
                predicate: predicate.clone(),
                min: *min,
                slots: slots.clone(),
                chosen: 0,
            }],
            PaymentCost::CollectEvidence(min_value) => vec![Self::CollectEvidence {
                min_value: *min_value,
                value: 0,
                linked: false,
            }],
            PaymentCost::CollectEvidenceLinked(min_value) => vec![Self::CollectEvidence {
                min_value: *min_value,
                value: 0,
                linked: true,
            }],
            PaymentCost::AnyOf(parts) => {
                vec![Self::AnyOf(
                    parts
                        .iter()
                        .map(|part| Self::from_cost(part, cast_x))
                        .collect(),
                )]
            }
            PaymentCost::Sacrifice(cost) => vec![Self::Sacrifice(cost.clone(), Toward::Printed)],
            PaymentCost::ReturnToHand(cost) => {
                vec![Self::ReturnToHand(cost.clone(), Toward::Printed)]
            }
            PaymentCost::Exile { what, linked } => vec![Self::Exile {
                what: what.clone(),
                linked: *linked,
            }],
            PaymentCost::RemoveCounters {
                from,
                kind: Some(kind),
                count,
            } if from.is_you() => vec![Self::RemovePlayerCounters(*kind, *count)],
            PaymentCost::RemoveCounters { from, kind, count } if *count > 0 => {
                vec![Self::RemoveCounters {
                    from: from.clone(),
                    kind: *kind,
                    remaining: *count,
                    choosing_from: None,
                }]
            }
            PaymentCost::SacrificeX(cost) if let Some(x) = cast_x => {
                if x == 0 {
                    return Vec::new();
                }
                let mut cost = cost.clone();
                cost.count = usize::from(x);
                vec![Self::Sacrifice(cost, Toward::Printed)]
            }
            // CR 702.153a: the cast's announced X is the least power of the
            // creature sacrificed.
            PaymentCost::SacrificePowerX(cost) if let Some(x) = cast_x => {
                let mut cost = cost.clone();
                cost.predicate.update(|w| w.min_power = Some(i32::from(x)));
                vec![Self::Sacrifice(cost, Toward::Casualty)]
            }
            // Fixed to a count once X is announced (`with_announced_x`).
            PaymentCost::RemoveCounters { .. }
            | PaymentCost::RemoveCountersX { .. }
            | PaymentCost::SacrificeX(_)
            | PaymentCost::SacrificeManaValueX(_)
            | PaymentCost::ExileFromHandManaValueX(_)
            | PaymentCost::SacrificePowerX(_)
            | PaymentCost::TapX(_)
            | PaymentCost::ExileFromGraveyardX { .. }
            | PaymentCost::DiscardX => Vec::new(),
            PaymentCost::Reveal(predicate) => vec![Self::Reveal(Box::new(predicate.clone()))],
            PaymentCost::ExileFromHand(predicate) => {
                vec![Self::ExileFromHand {
                    predicate: predicate.clone(),
                    remaining: 1,
                    toward: Toward::Printed,
                }]
            }
            PaymentCost::Unattach(predicate) => vec![Self::Unattach(predicate.clone())],
            PaymentCost::Behold {
                predicate,
                count,
                exile,
            } if *count > 0 => vec![Self::Behold {
                predicate: Box::new(predicate.clone()),
                remaining: *count,
                exile: *exile,
                creature_type: None,
            }],
            PaymentCost::Behold { .. } => Vec::new(),
            PaymentCost::BlightX { .. } => cast_x
                .map(|x| Self::Blight(u16::from(x)))
                .into_iter()
                .collect(),
            PaymentCost::BeholdChosenType { predicate, count } => vec![Self::BeholdChosenType {
                predicate: Box::new(predicate.clone()),
                count: *count,
                scope: None,
            }],
            PaymentCost::Blight(count) => vec![Self::Blight(*count)],
            PaymentCost::Choose(clause) => vec![Self::Choose(clause.clone())],
            PaymentCost::Life(life) => vec![Self::Life(*life)],
            PaymentCost::OpponentGainsLife(life) => vec![Self::OpponentGainsLife(*life)],
            PaymentCost::Tap(cost, toward) => vec![Self::Tap(cost.clone(), *toward)],
            PaymentCost::TapPower { power, toward } if *power > 0 => vec![Self::TapPower {
                power: i64::from(*power),
                toward: *toward,
                selected: Vec::new(),
            }],
            PaymentCost::TapPower { .. } => Vec::new(),
            // Announced X chooses the exiled permanents (`Game::cost_components`).
            PaymentCost::ExileTotalManaValueX { .. } | PaymentCost::ExileTotalManaValue { .. } => {
                Vec::new()
            }
            PaymentCost::SacrificePower { power } => vec![Self::SacrificePower {
                power: i64::from(*power),
            }],
            PaymentCost::AddCounters { kind, count } => vec![Self::AddCounters(*kind, *count)],
            // Only an activation pays loyalty, adjusted for its source
            // (`Game::cost_components`).
            PaymentCost::Loyalty(_) => Vec::new(),
            PaymentCost::Object {
                what: ObjectSelector::This,
                how,
            } => vec![Self::Source(*how)],
            // The grantor is an exact permanent only the activation knows
            // (`Game::cost_components` binds it); payability is checked
            // with the grant (`Game::can_pay_grantor`).
            PaymentCost::Object { .. } => Vec::new(),
            PaymentCost::All(parts) => {
                let components: Vec<_> = parts
                    .iter()
                    .flat_map(|part| Self::from_cost(part, cast_x))
                    .collect();
                if components.is_empty() {
                    vec![Self::mana(ManaCost::default())]
                } else {
                    components
                }
            }
        }
    }
}

/// `object` paid one pip of `cost` without mana, a pip of `color` or {1} for
/// `Color::Generic`: the cost shrinks and `receipt` gains the contribution.
pub(crate) fn pay_pip_with(
    cost: &mut ManaCost,
    receipt: &mut PaymentReceipt,
    object: ObjectId,
    how: How,
    toward: Toward,
    color: Color,
) {
    *cost = cost.less_pip(color);
    receipt.contribute(object, how, toward);
}

/// The ways a payer may pay part of a mana cost with something other than
/// mana. Waterbend is announced, while spell keywords apply at CR 601.2h.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize)]
pub struct Help {
    /// Generic mana that taps of untapped artifacts and creatures may pay,
    /// {1} each (waterbend), as announced; taps made are the receipt's
    /// `Toward::Waterbend` contributions.
    #[serde(skip_serializing_if = "crate::state::is_zero")]
    pub waterbend: u8,
    /// Each creature tapped pays {1} or one mana of its color (CR 702.51).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub convoke: bool,
    /// Each untapped creature tapped pays {1} of an activation that taps
    /// creatures for mana (Heirloom Epic, CR 602.2b), whatever its colors.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub tap_creatures: bool,
    /// Each artifact tapped pays {1} (CR 702.126).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub improvise: bool,
    /// Each card exiled from the payer's graveyard pays {1} (CR 702.66).
    /// Holds the spell being cast, which its own delve cannot exile.
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::state::game_object::exact"
    )]
    pub delve: Option<ObjectId>,
}

/// A spell keeps its announced waterbend amount but derives keywords on
/// the board where it pays, after mana abilities have resolved (CR 601.2g-h).
#[derive(Clone, Copy)]
pub(crate) enum HelpSource<'a> {
    Fixed(Help),
    Spell {
        object: ObjectId,
        cast: &'a CastChoices,
        waterbend: u8,
        generic: bool,
    },
}

impl<'a> HelpSource<'a> {
    pub(super) fn spell(object: ObjectId, cast: &'a CastChoices, waterbend: u8) -> Self {
        Self::Spell {
            object,
            cast,
            waterbend,
            generic: true,
        }
    }

    pub(super) fn for_remaining_cost(mut self, cost: &ManaCost) -> Self {
        match &mut self {
            Self::Fixed(help) => *help = help.for_remaining_cost(cost),
            Self::Spell { generic, .. } => *generic = cost.generic_requirement() > 0,
        }
        self
    }

    pub(super) fn live(self, game: &Game, player: PlayerId) -> Help {
        match self {
            Self::Fixed(help) => help,
            Self::Spell {
                object,
                cast,
                waterbend,
                generic,
            } => game.spell_help(player, object, cast, waterbend, generic),
        }
    }
}

impl Game {
    pub(crate) fn payment_help<A>(&self, player: PlayerId, payment: &Payment<A>) -> Help {
        payment.help_source().live(self, player)
    }

    pub(super) fn payment_mana_permissions<A>(
        &self,
        player: PlayerId,
        payment: &Payment<A>,
    ) -> CostPermissionContext {
        CostPermissionContext {
            stage: payment.stage,
            ..CostPermissionContext::for_receipt(
                self.payment_help(player, payment),
                payment.mana().0,
                &payment.receipt,
            )
        }
    }
}

impl Help {
    /// Whether no tap, exile or other non-mana help may pay any part.
    pub(crate) fn is_empty(self) -> bool {
        self == Self::default()
    }

    /// Improvise and delve need a remaining generic pip. Convoke can also
    /// pay colored pips.
    pub(super) fn for_remaining_cost(mut self, cost: &ManaCost) -> Self {
        if cost.generic_requirement() == 0 {
            self.improvise = false;
            self.delve = None;
            self.tap_creatures = false;
        }
        self
    }

    /// Whether any tap or exile may pay beside waterbend's.
    pub fn keyworded(self) -> bool {
        self.convoke || self.tap_creatures || self.improvise || self.delve.is_some()
    }

    /// The generic part of `cost` that waterbend taps may still pay: what
    /// was announced, less the taps already on `receipt`.
    pub fn waterbend_left(self, cost: &ManaCost, receipt: &PaymentReceipt) -> u8 {
        let tapped = receipt.contributed(How::Tapped, Toward::Waterbend).count() as u8;
        self.waterbend
            .saturating_sub(tapped)
            .min(cost.generic_requirement())
    }
}

/// Copyable permission bundle for paying one mana cost with non-mana help:
/// which help rules apply, how much generic remains payable by waterbend taps,
/// and an optional permanent already tapped by the operation itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct CostPermissionContext {
    pub help: Help,
    pub waterbend: u8,
    pub reserved_tap: Option<PermanentId>,
    /// A permanent the operation sacrifices at CR 601.2h: it can still tap for
    /// mana at CR 601.2g, but no mana ability may sacrifice it.
    pub reserved_departure: Option<PermanentId>,
    /// Whether mana abilities may still pay the cost (CR 601.2g-h).
    pub stage: CostStage,
}

impl CostPermissionContext {
    pub fn from_help(help: Help) -> Self {
        Self {
            help,
            waterbend: help.waterbend,
            reserved_tap: None,
            reserved_departure: None,
            stage: CostStage::ManaAbilities,
        }
    }

    pub fn for_receipt(help: Help, cost: &ManaCost, receipt: &PaymentReceipt) -> Self {
        Self {
            help,
            waterbend: help.waterbend_left(cost, receipt),
            reserved_tap: None,
            reserved_departure: None,
            stage: CostStage::ManaAbilities,
        }
    }

    pub fn with_reserved_tap(mut self, reserved_tap: Option<PermanentId>) -> Self {
        self.reserved_tap = reserved_tap;
        self
    }

    pub fn with_reserved_departure(mut self, permanent: Option<PermanentId>) -> Self {
        self.reserved_departure = permanent;
        self
    }

    /// After a direct tap pays `payment`: a 601.2h payment, so mana
    /// abilities are done.
    pub fn after_tap(mut self, payment: TapPayment) -> Self {
        if payment.toward == Toward::Waterbend {
            self.waterbend = self.waterbend.saturating_sub(1);
        }
        self.after_cost_paid()
    }

    /// After a 601.2h payment (a direct tap or a delved card): mana
    /// abilities can no longer pay the rest.
    pub fn after_cost_paid(mut self) -> Self {
        self.stage = self.stage.max(CostStage::Costs);
        self
    }
}

/// What one direct tap pays of a mana cost. The receipt keeps the reason.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub struct TapPayment {
    pub toward: Toward,
    #[serde(flatten)]
    pub pip: CostPip,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(untagged)]
pub enum CostPip {
    Fixed { color: Color },
    Hybrid { hybrid: [Color; 2] },
    Phyrexian { phyrexian: Color },
    PhyrexianAny {},
}

impl CostPip {
    pub(crate) fn remaining(self, cost: &ManaCost) -> ManaCost {
        match self {
            Self::Fixed { color } => cost.less_pip(color),
            Self::Hybrid { hybrid } => cost.less_hybrid_pip(hybrid),
            Self::Phyrexian { phyrexian } => cost.less_phyrexian_pip(Some(phyrexian)),
            Self::PhyrexianAny { .. } => cost.less_phyrexian_pip(None),
        }
    }

    fn hybrid_mode([a, b]: [Color; 2]) -> usize {
        let (a, b) = (a.min(b) as usize, a.max(b) as usize);
        b * (b + 1) / 2 + a
    }

    fn life_permission(self) -> u8 {
        match self {
            Self::Fixed { color } => color.bit(),
            Self::Hybrid { hybrid } => hybrid[0].bit() | hybrid[1].bit(),
            Self::Phyrexian { .. } | Self::PhyrexianAny {} => 0,
        }
    }

    pub(crate) fn symbol(self) -> String {
        match self {
            Self::Fixed {
                color: Color::Generic,
            } => "{1}".into(),
            Self::Fixed { color } => format!("{{{}}}", color.symbol()),
            Self::Hybrid { hybrid: [a, b] } => format!("{{{}/{}}}", a.symbol(), b.symbol()),
            Self::Phyrexian { phyrexian } => format!("{{{}/P}}", phyrexian.symbol()),
            Self::PhyrexianAny { .. } => "{P}".into(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub(crate) struct LifePayment {
    pub pip: CostPip,
}

impl LifePayment {
    pub const LIFE: u32 = 2;

    pub(super) fn candidates(cost: &ManaCost, colors: u8) -> impl Iterator<Item = Self> + '_ {
        let printed = Color::COLORS
            .into_iter()
            .filter(|&color| cost.phyrexian[color as usize] != 0)
            .map(|phyrexian| CostPip::Phyrexian { phyrexian });
        let fixed = Color::COLORS
            .into_iter()
            .filter(move |&color| colors & color.bit() != 0 && cost.cost[color as usize] != 0)
            .map(|color| CostPip::Fixed { color });
        let mut seen = 0u64;
        let hybrids = cost
            .hybrid
            .iter()
            .copied()
            .filter(move |&pair| {
                if colors & (pair[0].bit() | pair[1].bit()) == 0 {
                    return false;
                }
                let bit = 1u64 << CostPip::hybrid_mode(pair);
                let first = seen & bit == 0;
                seen |= bit;
                first
            })
            .map(|hybrid| CostPip::Hybrid { hybrid });
        printed
            .chain((cost.phyrexian_any != 0).then_some(CostPip::PhyrexianAny {}))
            .chain(fixed)
            .chain(hybrids)
            .map(|pip| Self { pip })
    }

    pub(crate) fn for_mode(cost: &ManaCost, mode: usize) -> Option<Self> {
        Self::candidates(cost, 0b1_1111).find(|payment| payment.mode() == mode)
    }

    pub(crate) fn available(cost: &ManaCost, colors: u8) -> bool {
        cost.has_phyrexian() || colors != 0 && Self::candidates(cost, colors).next().is_some()
    }

    pub(crate) fn mode(self) -> usize {
        match self.pip {
            CostPip::Phyrexian { phyrexian } => phyrexian as usize,
            CostPip::PhyrexianAny { .. } => 5,
            CostPip::Fixed { color } => 6 + color as usize,
            CostPip::Hybrid { hybrid } => 13 + CostPip::hybrid_mode(hybrid),
        }
    }

    pub(crate) fn action(self, player: PlayerId) -> Action {
        Action::ChooseMode {
            player,
            mode: self.mode(),
        }
    }

    /// A Phyrexian symbol paid with life, not a K'rrik-style substitution (CR 107.4f).
    pub(super) fn pays_phyrexian(self) -> bool {
        self.pip.life_permission() == 0
    }

    pub(super) fn apply(self, owed: &mut Vec<CostComponent>) {
        let CostComponent::Mana { cost, .. } = &mut owed[0] else {
            unreachable!("life substitution requires an owed mana cost");
        };
        *cost = self.pip.remaining(cost);
        owed.push(if self.pays_phyrexian() {
            CostComponent::Life(Self::LIFE)
        } else {
            CostComponent::LifeForMana(self.pip)
        });
    }
}

/// Deferred life and the alternative colors that can authorize each substitution.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize)]
pub(crate) struct LifeCost {
    #[serde(rename = "life_cost")]
    pub(crate) amount: u32,
    /// Bit N requires at least one color in the WUBRG mask N.
    #[serde(
        rename = "life_permissions",
        skip_serializing_if = "crate::state::is_zero"
    )]
    permissions: u32,
}

impl From<u32> for LifeCost {
    fn from(amount: u32) -> Self {
        Self {
            amount,
            permissions: 0,
        }
    }
}

impl LifeCost {
    pub(super) fn permits(self, colors: u8) -> bool {
        let mut pending = self.permissions;
        while pending != 0 {
            let accepted = pending.trailing_zeros() as u8;
            if accepted & colors == 0 {
                return false;
            }
            pending &= pending - 1;
        }
        true
    }

    pub(super) fn substitute(self, payment: LifePayment) -> Self {
        let colors = payment.pip.life_permission();
        Self {
            amount: self.amount.saturating_add(LifePayment::LIFE),
            permissions: self.permissions | if colors == 0 { 0 } else { 1 << colors },
        }
    }

    pub(super) fn plus(self, other: Self) -> Self {
        Self {
            amount: self.amount.saturating_add(other.amount),
            permissions: self.permissions | other.permissions,
        }
    }

    fn owed(components: impl Iterator<Item = impl Borrow<CostComponent>>) -> Self {
        components.fold(Self::default(), |life, component| {
            match *component.borrow() {
                CostComponent::Life(amount) => life.plus(amount.into()),
                CostComponent::LifeForMana(pip) => life.substitute(LifePayment { pip }),
                _ => life,
            }
        })
    }
}

impl TapPayment {
    pub(crate) fn fixed(toward: Toward, color: Color) -> Self {
        Self {
            toward,
            pip: CostPip::Fixed { color },
        }
    }

    pub(crate) fn remaining(self, cost: &ManaCost) -> ManaCost {
        self.pip.remaining(cost)
    }

    /// The `ChooseMode` code naming this payment in a tap-pays choice, the
    /// same in every decision: 0-4 one {W}/{U}/{B}/{R}/{G} pip by convoke,
    /// 5 {1} by convoke, 6 {1} by improvise, 7 {1} of the waterbend part,
    /// then the unordered pair of colors for a hybrid pip by convoke.
    /// Only feasible payments are offered, so a choice's modes are sparse.
    pub fn mode(self) -> usize {
        let color = match self.pip {
            CostPip::Fixed { color } => color,
            CostPip::Hybrid { hybrid } => return 8 + CostPip::hybrid_mode(hybrid),
            CostPip::Phyrexian { phyrexian } => return 29 + phyrexian as usize,
            CostPip::PhyrexianAny { .. } => return 34,
        };
        match (self.toward, color) {
            (Toward::Convoke, Color::Generic) => 5,
            (Toward::Convoke, color) => {
                debug_assert!((color as usize) < 5, "convoke pays a colored pip or {{1}}");
                color as usize
            }
            (Toward::Improvise, _) => 6,
            (Toward::Waterbend, _) => 7,
            (Toward::TapCreatureForMana, _) => 35,
            (toward, _) => unreachable!("a direct tap does not pay toward {toward:?}"),
        }
    }
}

/// One cast or activation being paid for (CR 601.2f-h): the announced
/// operation, the cost components still owed in the order they are paid, and
/// the receipt of what has been paid so far. The total cost is fixed when
/// `Game::cost_components` builds `owed`; payment reads `owed`, never the
/// definition again. There is one `Mana` component until the mana is
/// spent, and none after. What follows it is paid after the mana: graveyard
/// exiles are chosen then (CR 601.2h), the rest as the payment completes.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Payment<A = Box<EffectiveActivation>> {
    #[serde(bound(serialize = "A: Borrow<EffectiveActivation>"))]
    pub operation: Operation<A>,
    pub owed: Vec<CostComponent>,
    #[serde(skip_serializing_if = "PaymentReceipt::is_empty")]
    pub receipt: PaymentReceipt,
    #[serde(skip_serializing_if = "CostStage::mana_abilities_open")]
    pub stage: CostStage,
    /// The graveyard cards each completed collect evidence component exiled
    /// (CR 701.59a). Each is its own exile event and reports one
    /// `CollectedEvidence` when the payment commits.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub evidence_batches: Vec<Vec<ObjectId>>,
}

/// Legal direct taps from one announced mana decision. A rule-state write
/// drops the table. The pending announcement lives outside TrackedState,
/// so bind the table to its complete payment as well.
#[derive(Debug)]
pub(super) struct OfferedHelpTaps {
    player: PlayerId,
    payment: Payment,
    alternatives: Vec<(PermanentId, Vec<TapPayment>)>,
}

/// Sorted alternatives borrowed from the announcement or rebuilt for one projection.
pub(crate) struct HelpTapChoices<'a>(Cow<'a, [(PermanentId, Vec<TapPayment>)]>);

impl HelpTapChoices<'_> {
    pub(crate) fn get(&self, tapped: PermanentId) -> Option<&[TapPayment]> {
        let i = self.0.binary_search_by_key(&tapped, |(id, _)| *id).ok()?;
        Some(&self.0[i].1)
    }
}

pub(super) type RetainedHelpTaps = std::sync::OnceLock<std::sync::Arc<OfferedHelpTaps>>;

/// Discards and sacrifices may commit early to supply a graveyard card.
/// Graveyard exiles always commit together at completion (CR 601.2g-h).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize)]
pub enum CostStage {
    /// CR 601.2g: mana abilities may still be activated; chosen discards,
    /// sacrifices and graveyard exiles have not happened yet.
    #[default]
    ManaAbilities,
    /// CR 601.2h has begun: a convoke, improvise or waterbend tap or a
    /// delved card has paid part of the cost, so only fixed taps that
    /// commute with those payments remain (`PaymentModel::close_mana_abilities`).
    /// The chosen discards, sacrifices and graveyard exiles have not
    /// happened yet.
    Costs,
    /// Discards and sacrifices have happened. Graveyard exiles remain reserved.
    ChosenCostsMade,
}

impl CostStage {
    /// Whether mana abilities may still be activated (CR 601.2g).
    pub(crate) fn mana_abilities_open(&self) -> bool {
        *self == Self::ManaAbilities
    }
}

/// What a payment owes in mana once its mana is spent. Its `purpose` is
/// never read for a spending decision: it owes nothing to spend.
static NO_MANA: ManaCost = ManaCost {
    purpose: SpendingContext::Resolving,
    cost: [0; 7],
    mana_value: 0,
    hybrid: Vec::new(),
    monocolored_hybrid: None,
    x: 0,
    phyrexian: [0; 5],
    phyrexian_any: 0,
    any_mana: 0,
};

impl Payment {
    fn is_craft(&self) -> bool {
        matches!(&self.operation, Operation::Activation { ability, .. } if ability.ability.is_craft())
    }
}

impl<A> Payment<A> {
    pub(super) fn exile_total_complete(&self) -> bool {
        matches!(
            self.owed.first(),
            Some(CostComponent::ExileTotalManaValue { owed: 0, .. })
        ) && self.receipt.paid_as(How::Exiled).next().is_some()
    }

    pub(super) fn reserved_hand_cards(&self) -> impl Iterator<Item = ObjectId> + '_ {
        self.receipt
            .paid_as(How::Discarded)
            .chain(self.receipt.reserved_hand_exiles())
    }

    /// The mana still owed and how it may be paid; nothing, with no help,
    /// once the mana is spent.
    fn mana_component(&self) -> Option<(&ManaCost, Help)> {
        self.owed.iter().find_map(|component| match component {
            CostComponent::Mana { cost, help } => Some((cost, *help)),
            _ => None,
        })
    }

    /// Whether the mana is still to be spent.
    pub(super) fn owes_mana(&self) -> bool {
        self.mana_component().is_some()
    }

    /// Whether every choice before the mana is made: the step is the mana.
    pub fn paying_mana(&self) -> bool {
        matches!(self.owed[0], CostComponent::Mana { .. })
    }

    /// The life this payment takes as it completes.
    pub fn life(&self) -> u32 {
        self.life_cost().amount
    }

    pub(super) fn life_cost(&self) -> LifeCost {
        LifeCost::owed(self.owed.iter())
    }

    /// Whether completing this payment pays `source_cost` (a `Source`
    /// component).
    pub fn owes(&self, source_cost: &CostComponent) -> bool {
        self.owed.contains(source_cost)
    }

    /// The source whose own {T} is owed by this payment. It can't also tap
    /// for waterbend, convoke or improvise.
    fn tapped_source(&self) -> Option<PermanentId> {
        match self.operation {
            Operation::Activation {
                source: ActivationSource::Permanent(source),
                ..
            } if self.owes(&CostComponent::Source(How::Tapped)) => Some(source),
            _ => None,
        }
    }

    /// The mana still owed and the generic part of it that waterbend taps
    /// may still pay.
    pub fn mana(&self) -> (&ManaCost, u8) {
        let (cost, help) = self.mana_component().unwrap_or((&NO_MANA, Help::default()));
        (cost, help.waterbend_left(cost, &self.receipt))
    }

    pub(super) fn help_source(&self) -> HelpSource<'_> {
        let Some((_, help)) = self.mana_component() else {
            return HelpSource::Fixed(Help::default());
        };
        match self.operation.spell_cast() {
            Some((object, cast)) => HelpSource::spell(object, cast, help.waterbend),
            _ => HelpSource::Fixed(help),
        }
    }

    /// Whether the cost being paid is a waterbend cost, however it is paid.
    pub fn waterbends(&self) -> bool {
        self.mana_component()
            .is_some_and(|(_, help)| help.waterbend > 0)
    }

    /// The mana owed and the receipt, for a step that pays part
    /// of the mana.
    pub(crate) fn mana_step(&mut self) -> (&mut ManaCost, &mut PaymentReceipt) {
        let cost = self
            .owed
            .iter_mut()
            .find_map(|component| match component {
                CostComponent::Mana { cost, .. } => Some(cost),
                _ => None,
            })
            .expect("a payment has its mana component");
        (cost, &mut self.receipt)
    }

    /// The current multi-permanent sacrifice or return cost and how many
    /// more permanents it needs, including after the first selection.
    pub(crate) fn reserved_remaining(&self) -> Option<(How, usize)> {
        let (how, toward, count) = match self.owed.first()? {
            CostComponent::Sacrifice(cost, toward) => (How::Sacrificed, *toward, cost.count),
            CostComponent::ReturnToHand(cost, toward) => (How::Returned, *toward, cost.count),
            _ => return None,
        };
        (count + self.receipt.contributed(how, toward).count() > 1).then_some((how, count))
    }

    /// Owe `extra` mana as well (a sacrifice cost's "or pay" branch).
    pub(crate) fn owe_mana(&mut self, extra: &ManaCost) {
        let cost = self.mana_step().0;
        *cost = cost.plus(extra);
    }

    /// `object` paid one pip of the mana owed without mana: a pip of `color`,
    /// or {1} for `Color::Generic`.
    pub(crate) fn help_paid(&mut self, object: ObjectId, how: How, toward: Toward, color: Color) {
        self.begin_costs();
        let (cost, receipt) = self.mana_step();
        pay_pip_with(cost, receipt, object, how, toward, color);
    }

    /// A card already in the graveyard and one arriving from a chosen
    /// cost pay the same way. Both leave in the final batch (CR 601.2h).
    fn reserve_graveyard_exile(&mut self, object: ObjectId) {
        if let CostComponent::ExileFromGraveyard { remaining, .. } = &mut self.owed[0] {
            self.receipt
                .contribute(object, How::Exiled, Toward::GraveyardExile);
            if *remaining > 1 {
                *remaining -= 1;
            } else {
                self.owed.remove(0);
            }
        } else if let CostComponent::Forage { exiled } = self.owed[0] {
            self.receipt.contribute(object, How::Exiled, Toward::Forage);
            if exiled + 1 < FORAGE_CARDS {
                self.owed[0] = CostComponent::Forage { exiled: exiled + 1 };
            } else {
                self.owed.remove(0);
            }
        } else {
            self.help_paid(object, How::Exiled, Toward::Delve, Color::Generic);
        }
    }

    fn help_tap_paid(&mut self, object: ObjectId, paid: TapPayment) {
        self.begin_costs();
        let (cost, receipt) = self.mana_step();
        *cost = paid.remaining(cost);
        receipt.contribute(object, How::Tapped, paid.toward);
    }

    /// A convoke, improvise or waterbend tap or a delved card has paid
    /// part of the cost: CR 601.2g is over.
    pub(crate) fn begin_costs(&mut self) {
        self.stage = self.stage.max(CostStage::Costs);
    }
}

/// What a graveyard-exile cost paid after mana needs from the payer's graveyard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum GraveyardExileNeed {
    /// `count` cards matching `predicate`.
    Count {
        predicate: Box<CardPredicate>,
        count: u8,
    },
    /// Cards with total mana value at least `min_value` (CR 701.59a).
    Evidence { min_value: u16 },
}

/// A printed graveyard-exile cost from the payer's graveyard, other than
/// `excluded` (a source that moves for its own cost), as `source` sees them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct GraveyardExile {
    pub need: GraveyardExileNeed,
    pub source: Option<ObjectId>,
    pub excluded: Option<ObjectId>,
}

impl GraveyardExile {
    pub(crate) fn count(
        predicate: CardPredicate,
        count: u8,
        source: Option<ObjectId>,
        excluded: Option<ObjectId>,
    ) -> Self {
        Self {
            need: GraveyardExileNeed::Count {
                predicate: Box::new(predicate),
                count,
            },
            source,
            excluded,
        }
    }

    pub(crate) fn evidence(
        min_value: u16,
        source: Option<ObjectId>,
        excluded: Option<ObjectId>,
    ) -> Self {
        Self {
            need: GraveyardExileNeed::Evidence { min_value },
            source,
            excluded,
        }
    }
}

/// A return chosen after mana abilities, which may tap the permanent first.
#[derive(Clone)]
pub(super) struct TappedReturn {
    pub(super) source: Option<ObjectId>,
    pub(super) cost: Box<SacrificeCost>,
    pub(super) excluded: Option<PermanentId>,
    pub(super) toward: Toward,
}

impl TappedReturn {
    pub(super) fn owed(
        components: &[CostComponent],
        source: Option<ObjectId>,
        excluded: impl FnOnce(&SacrificeCost, Toward) -> Option<PermanentId>,
    ) -> Option<Self> {
        let (cost, toward) = Self::components(components).next()?;
        Some(Self {
            source,
            cost: Box::new(cost.clone()),
            excluded: excluded(cost, toward),
            toward,
        })
    }

    pub(super) fn components(
        components: &[CostComponent],
    ) -> impl Iterator<Item = (&SacrificeCost, Toward)> {
        components.iter().filter_map(|component| match component {
            CostComponent::ReturnToHand(cost, toward) if cost.predicate.requires_tapped() => {
                Some((cost, *toward))
            }
            _ => None,
        })
    }
}

/// What one payment made during resolution still owes, what has paid toward
/// it and the branches its outcome selects. Mana activation costs commit
/// immediately through the mana authority. Only a waterbend contribution or a
/// paid component closes the decline branch (the existing contract). The
/// receipt names the exact objects that paid, as evidence; they are never
/// followed or untapped.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct PaymentProgress {
    /// Acceptance of an optional payment precedes choosing its sources in auto mode.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub committed: bool,
    /// Set once a waterbend mana component has been paid, so finishing a
    /// composite payment still records waterbending even without taps.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub waterbend: bool,
    pub player: PlayerId,
    /// Remaining components in payment order: `Mana` (whose help allows
    /// waterbend taps), `Life`, or `Discard` (`CostComponent::resolving`).
    pub owed: Vec<CostComponent>,
    #[serde(skip_serializing_if = "PaymentReceipt::is_empty")]
    pub receipt: PaymentReceipt,
    /// An entry replacement asking this payment before its event commits.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(serialize_with = "crate::state::game_object::exact")]
    pub entry: Option<ObjectId>,
    pub if_paid: Vec<Effect>,
    pub if_declined: Vec<Effect>,
    /// Repetitions credited to the frame when this payment finishes (CR 118.12).
    #[serde(skip_serializing_if = "crate::state::is_zero")]
    pub times_paid: u8,
    /// The graveyard cards each completed collect evidence component exiled
    /// (CR 701.59a). Each is its own exile event and reports one
    /// `CollectedEvidence` when the payment commits.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub evidence_batches: Vec<Vec<ObjectId>>,
    /// The once-each-turn ability key paying
    /// spends ("Do this only once each turn").
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spends: Option<crate::state::ability::AbilityKey>,
    /// The spell or ability declining counters ("counter it unless that
    /// player pays"): ward answers both.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub counters_on_decline: Option<Target>,
    /// A spell countered on decline goes to exile instead of its owner's
    /// graveyard (Syncopate).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub exiles_countered: bool,
}

pub(super) fn miracle_cast_cost(program: &Program) -> Option<&ManaCost> {
    let Program::Effects(effects) = program else {
        return None;
    };
    let [Effect::MayCast(window)] = effects.as_slice() else {
        return None;
    };
    match &window.cost {
        PlayCost::Miracle(cost) => Some(cost),
        _ => None,
    }
}

impl PaymentProgress {
    pub fn new(
        player: PlayerId,
        owed: Vec<CostComponent>,
        if_paid: Vec<Effect>,
        if_declined: Vec<Effect>,
    ) -> Self {
        Self {
            player,
            owed,
            receipt: PaymentReceipt::default(),
            committed: false,
            waterbend: false,
            entry: None,
            if_paid,
            if_declined,
            times_paid: 0,
            evidence_batches: Vec::new(),
            spends: None,
            counters_on_decline: None,
            exiles_countered: false,
        }
    }

    pub(super) fn tail_life(&self) -> u32 {
        self.tail_life_cost().amount
    }

    pub(super) fn tail_life_cost(&self) -> LifeCost {
        LifeCost::owed(self.owed.iter().skip(1))
    }

    pub(crate) fn decision(self) -> Decision {
        if matches!(self.current(), Some(CostComponent::Behold { .. })) {
            Decision::Behold(self)
        } else {
            Decision::Payment(self)
        }
    }

    /// CR 702.94a: the miracle cost, when this optional step owes nothing and
    /// accepting it reveals a card just drawn so it may be cast for that cost.
    pub(crate) fn miracle_cost(&self) -> Option<&ManaCost> {
        self.if_paid.iter().find_map(|effect| {
            let Effect::WhenYouDo { program, .. } = effect else {
                return None;
            };
            miracle_cast_cost(program)
        })
    }

    pub fn current(&self) -> Option<&CostComponent> {
        self.owed.first()
    }

    pub fn can_decline(&self) -> bool {
        !self.committed && self.receipt.contributions().is_empty()
    }

    /// Whether the current cost is a waterbend cost, however it is paid.
    pub fn waterbends(&self) -> bool {
        matches!(self.current(), Some(CostComponent::Mana { help, .. }) if help.waterbend > 0)
    }

    /// Whether mana abilities may still pay: a waterbend tap already made
    /// is a 601.2h payment (CR 608.2g), which closes them.
    pub(crate) fn mana_abilities_open(&self) -> bool {
        self.receipt
            .contributed(How::Tapped, Toward::Waterbend)
            .next()
            .is_none()
    }

    /// The permission bundle for the mana `cost` still owes.
    pub(crate) fn mana_permissions(&self, help: Help, cost: &ManaCost) -> CostPermissionContext {
        CostPermissionContext {
            stage: if self.mana_abilities_open() {
                CostStage::ManaAbilities
            } else {
                CostStage::Costs
            },
            ..CostPermissionContext::for_receipt(help, cost, &self.receipt)
        }
    }
}

impl Game {
    pub(super) fn can_pay_player_counters(
        &self,
        player: PlayerId,
        kind: CounterKind,
        count: u32,
    ) -> bool {
        self.state.players[player.0]
            .counters
            .get(kind)
            .cast_unsigned()
            >= count
    }

    // CR 118.3. Multiple costs in one payment draw from the same balance.
    fn can_pay_player_counter_components<'a>(
        &self,
        player: PlayerId,
        parts: impl IntoIterator<Item = &'a CostComponent>,
    ) -> bool {
        let mut totals = Counters::default();
        for part in parts {
            if let CostComponent::RemovePlayerCounters(kind, count) = *part {
                let total = totals.get(kind) as u32 + u32::from(count);
                if !self.can_pay_player_counters(player, kind, total) {
                    return false;
                }
                totals.change(kind, i32::from(count));
            }
        }
        true
    }

    fn player_counter_payment(player: PlayerId, kind: CounterKind, count: u32) -> ProposedEvent {
        ProposedEvent::PlayerCounterChange {
            player,
            kind,
            delta: -(count as i32),
            by: None,
        }
    }

    pub(super) fn pay_player_counters(
        &mut self,
        player: PlayerId,
        kind: CounterKind,
        count: u32,
    ) -> Result<(), AgentError> {
        if count > 0 {
            self.apply_immediate_event(Self::player_counter_payment(player, kind, count))?;
        }
        Ok(())
    }

    /// Creatures `player` controls that can take `-1/-1` counters (CR 701.68b).
    fn blight_candidates(&self, player: PlayerId) -> impl Iterator<Item = ObjectId> + '_ {
        self.iter_battlefield_permanents(player)
            .filter(|&id| self.characteristics(id).is_creature())
            // CR 118.3: a creature that can't receive the counters can't pay.
            .filter(|&id| self.can_have_counters_put_on(id))
            .filter_map(|id| self.permanent_object(id))
    }

    /// The creature types `player` can behold `count` objects of (CR 205.3m,
    /// 701.4a), in vocabulary order. One pass over the candidates.
    fn behold_types(
        &self,
        player: PlayerId,
        source: Option<ObjectId>,
        predicate: &CardPredicate,
        count: u8,
        receipt: &PaymentReceipt,
    ) -> Cow<'static, [&'static str]> {
        let mut every_type = 0usize;
        let mut listed: BTreeMap<&str, usize> = BTreeMap::new();
        for object in self
            .behold_candidates(player, source, predicate)
            .filter(|object| !receipt.paid_as(How::Beheld).any(|paid| paid == *object))
        {
            let view = self
                .state
                .permanent_of(object)
                .map(|id| self.characteristics(id));
            let (all, subtypes) = match &view {
                Some(view) => (view.has_all_creature_types(), view.subtypes.as_slice()),
                None => {
                    let card = &self.state[object];
                    (card.has_all_creature_types(), card.subtypes.as_slice())
                }
            };
            if all {
                every_type += 1;
                // Every type is payable: the menu is the whole vocabulary.
                if every_type >= usize::from(count) {
                    return Cow::Borrowed(creature_type_names());
                }
            } else {
                for name in subtypes.iter().filter_map(|name| canonical_subtype(name)) {
                    *listed.entry(name).or_default() += 1;
                }
            }
        }
        creature_type_names()
            .iter()
            .copied()
            .filter(|name| every_type + listed.get(name).unwrap_or(&0) >= usize::from(count))
            .collect()
    }

    /// The payable types of the pending "choose a creature type and behold"
    /// cost and the span of them on offer. Types are grouped as card names
    /// are, so one prompt never exceeds `NAME_BRANCHING` options.
    fn behold_type_scope(&self) -> Option<(Cow<'static, [&'static str]>, NameScope)> {
        let (player, payment, component) = self.paying()?;
        let CostComponent::BeholdChosenType {
            predicate,
            count,
            scope,
        } = component
        else {
            return None;
        };
        let source = self.payment_source_object(&payment.operation);
        let types = self.behold_types(player, source, predicate, *count, &payment.receipt);
        let scope = scope.unwrap_or(NameScope {
            start: 0,
            end: types.len(),
            filter: crate::state::card::NameFilter::Any,
        });
        Some((types, scope))
    }

    pub(crate) fn behold_type_option_count(&self) -> usize {
        self.behold_type_scope()
            .map_or(0, |(_, scope)| scope.option_count())
    }

    /// Option `mode` of the pending creature-type choice.
    pub(crate) fn behold_type_option(&self, mode: usize) -> Option<BeholdTypeOption> {
        let (types, scope) = self.behold_type_scope()?;
        Some(match scope.option(mode)? {
            NameOption::Name(row) => BeholdTypeOption::Type(types[row]),
            NameOption::Group(group) => {
                BeholdTypeOption::Group(group, [types[group.start], types[group.end - 1]])
            }
        })
    }

    /// Narrow to a group of types, or fix the type and owe its beholds.
    pub(crate) fn choose_behold_type(
        &mut self,
        player: PlayerId,
        mode: usize,
    ) -> Result<(), AgentError> {
        let mut payment = self.pending_payment(player)?.clone();
        let option = self
            .behold_type_option(mode)
            .ok_or_else(|| AgentError("creature type choice out of range".into()))?;
        let CostComponent::BeholdChosenType {
            predicate,
            count,
            scope,
        } = &mut payment.owed[0]
        else {
            return Err(AgentError("no creature type choice is pending".into()));
        };
        match option {
            BeholdTypeOption::Group(group, _) => *scope = Some(group),
            BeholdTypeOption::Type(name) => {
                payment.owed[0] = CostComponent::Behold {
                    predicate: Box::new(
                        (**predicate).with(|fields| fields.subtype = Some(name.into())),
                    ),
                    remaining: *count,
                    exile: false,
                    creature_type: Some(name.to_owned()),
                };
            }
        }
        self.advance_payment(player, payment)
    }

    pub(crate) fn behold_label(&self, object: ObjectId, exile: bool) -> String {
        let name = self.observed_object_name(object);
        if exile {
            format!("Exile {name} to behold")
        } else if self.state.zones.zone_of(object) == Some(ZoneType::Hand) {
            format!("Reveal {name} to behold")
        } else {
            format!("Behold {name}")
        }
    }

    pub(crate) fn cost_frame(&self, player: PlayerId, source: Option<ObjectId>) -> Frame {
        let mut frame = Frame::new(player, Vec::new());
        frame.bind_source(source, source);
        frame
    }

    fn behold_candidates<'a>(
        &'a self,
        player: PlayerId,
        source: Option<ObjectId>,
        predicate: &'a CardPredicate,
    ) -> impl Iterator<Item = ObjectId> + 'a {
        self.iter_battlefield_permanents(player)
            .filter_map(|id| self.permanent_object(id))
            .chain(
                self.state
                    .zones
                    .zone_objects(ZoneType::Hand, player)
                    .iter()
                    .copied(),
            )
            .filter(move |&object| {
                (Some(object) != source || self.state.zones.zone_of(object) != Some(ZoneType::Hand))
                    && self.object_matches_predicate(object, predicate, Asker::if_present(source))
            })
    }

    /// "Attached to this" (CR 301.5c): the permanent is attached to `source`.
    fn attached_to_source(&self, object: ObjectId, source: Option<ObjectId>) -> bool {
        source.is_some()
            && self
                .state
                .permanent_of(object)
                .and_then(|id| self.state.permanents[id].as_ref())
                .is_some_and(|permanent| permanent.attached_object() == source)
    }

    fn claimed_departures(
        &self,
        source: Option<ObjectId>,
        receipt: &PaymentReceipt,
        owed: &[CostComponent],
    ) -> SmallVec<[PermanentId; 2]> {
        receipt
            .contributions()
            .iter()
            .filter(|paid| paid.how.leaves_battlefield())
            .map(|paid| paid.object)
            .chain(owed.iter().filter_map(|part| part.fixed_departure(source)))
            .filter_map(|object| self.state.permanent_of(object))
            .collect()
    }

    pub(super) fn forage_food_candidates<'a>(
        &'a self,
        player: PlayerId,
        asker: Asker<'a>,
    ) -> impl Iterator<Item = PermanentId> + 'a {
        self.component_candidates(
            player,
            How::Sacrificed,
            &FORAGE_FOOD,
            Toward::Forage,
            asker,
            None,
        )
    }

    fn forage_foods<'a>(
        &'a self,
        player: PlayerId,
        source: Option<ObjectId>,
        frame: &'a Frame,
        receipt: &PaymentReceipt,
        owed: &[CostComponent],
    ) -> impl Iterator<Item = ObjectId> + 'a {
        let claimed = self.claimed_departures(source, receipt, owed);
        self.forage_food_candidates(player, Asker::Frame(frame))
            .filter(move |id| !claimed.contains(id))
            .filter_map(|id| self.permanent_object(id))
    }

    pub(crate) fn cost_objects(
        &self,
        player: PlayerId,
        source: Option<ObjectId>,
        frame: &Frame,
        component: &CostComponent,
        receipt: &PaymentReceipt,
        owed: &[CostComponent],
    ) -> Vec<ObjectId> {
        match component {
            CostComponent::Sacrifice(cost, toward) | CostComponent::ReturnToHand(cost, toward) => {
                let claimed = self.claimed_departures(source, receipt, owed);
                let sneak = self.returns_unblocked_attacker(component, source);
                let how = component.object_cost_how();
                self.cost_candidates(player, how, &cost.predicate, Asker::Frame(frame))
                    .filter(|id| !claimed.contains(id))
                    .filter(|&id| {
                        !cost.distinct_names
                            || self.unpaid_name(
                                receipt,
                                how,
                                *toward,
                                &self.characteristics(id).name,
                            )
                    })
                    .filter(|&id| !sneak || self.is_unblocked_attacker(id))
                    .filter(|&id| self.can_pay_toward(id, *toward))
                    .filter_map(|id| self.permanent_object(id))
                    .filter(|&object| {
                        !(cost.another && Some(object) == source)
                            && (!cost.attached_to_source || self.attached_to_source(object, source))
                    })
                    .collect()
            }
            CostComponent::SacrificePower { power } => {
                self.sacrifice_power_choices(player, *power, receipt)
            }
            CostComponent::ExileFromHand { predicate, .. } => self
                .hand_exile_objects(player, source, predicate)
                .filter(|id| {
                    !receipt
                        .paid_as(How::Discarded)
                        .chain(receipt.reserved_hand_exiles())
                        .any(|paid| paid == *id)
                })
                .collect(),
            CostComponent::Unattach(predicate) => (0..self.state.permanents.len())
                .map(PermanentId)
                .filter(|&id| {
                    self.state.permanents[id]
                        .as_ref()
                        .is_some_and(|permanent| permanent.attached_object() == source)
                })
                .filter_map(|id| self.permanent_object(id))
                .filter(|&object| {
                    self.object_matches_predicate(object, predicate, Asker::if_present(source))
                })
                .collect(),
            CostComponent::Tap(cost, _) => {
                self.tap_cost_objects(player, source, cost, frame).collect()
            }
            CostComponent::RemoveCounters { from, kind, .. } => self
                .select(from, frame)
                .into_iter()
                .filter(|&object| {
                    if owed.is_empty() {
                        self.removable_kinds(object, *kind, receipt)
                            .next()
                            .is_some()
                    } else {
                        !self
                            .counter_choices(owed, frame, receipt, object)
                            .is_empty()
                    }
                })
                .collect(),
            CostComponent::Exile { what, .. } => self.select(what, frame),
            CostComponent::ExileFromGraveyard { predicate, .. }
            | CostComponent::ExileFromGraveyardSymbols { predicate, .. }
            | CostComponent::ExileFromGraveyardCardTypes { predicate, .. } => self
                .graveyard_exile_matches(player, source, None, predicate)
                .filter(unreserved_exiles(receipt))
                .collect(),
            CostComponent::Craft {
                predicate, slots, ..
            } => {
                let pool = self
                    .craft_materials(player, source, frame, predicate, receipt)
                    .collect();
                if slots.is_empty() {
                    pool
                } else {
                    self.craft_slot_offers(slots, receipt, pool, Asker::Frame(frame))
                }
            }
            CostComponent::CollectEvidence { .. } => {
                let mut cards =
                    Vec::with_capacity(self.state.zones.size(ZoneType::Graveyard, player));
                cards.extend(
                    self.graveyard_objects(player)
                        .filter(unreserved_exiles(receipt)),
                );
                cards
            }
            // CR 701.61a: a Food to sacrifice, or graveyard cards to exile
            // while three can be.
            CostComponent::Forage { exiled } => {
                let mut objects = Vec::new();
                if *exiled == 0 {
                    objects.extend(self.forage_foods(player, source, frame, receipt, owed));
                }
                objects.extend(self.forage_cards(player, receipt, None, *exiled, &[]));
                objects
            }
            CostComponent::Behold { predicate, .. } => self
                .behold_candidates(player, source, predicate)
                .filter(|object| {
                    !receipt
                        .paid_as(How::Beheld)
                        .chain(receipt.paid_as(How::Exiled))
                        .any(|paid| paid == *object)
                })
                .collect(),
            CostComponent::Blight(_) => self.blight_candidates(player).collect(),
            CostComponent::Choose(clause) => {
                self.select(&ObjectSelector::each((**clause).clone()), frame)
            }
            CostComponent::Discard => self.discard_candidates(player, source).collect(),
            CostComponent::DiscardMatching(predicate) | CostComponent::Reveal(predicate) => self
                .discard_candidates(player, source)
                .filter(|candidate| {
                    self.object_matches_predicate(*candidate, predicate, Asker::if_present(source))
                })
                .collect(),
            _ => Vec::new(),
        }
    }

    pub(crate) fn activation_costs_payable(
        &self,
        player: PlayerId,
        source: ObjectId,
        ability: &ActivatedAbilityDefinition,
    ) -> bool {
        self.activation_has_free_alternative(player, Some(source), ability)
            || self.nonmana_parts_payable(
                player,
                source,
                ability
                    .costs
                    .iter()
                    .filter(|cost| {
                        if cost.has_mana_branch()
                            && self.activation_priced_by_targets(player, ability)
                        {
                            return false;
                        }
                        // Loyalty costs are checked together with the printed
                        // symbol, and {T} with the source's untapped state.
                        !matches!(
                            cost,
                            PaymentCost::Object {
                                what: ObjectSelector::This,
                                how: How::Tapped,
                            }
                        ) && (ability.loyalty_cost().is_none()
                            || !matches!(
                                cost,
                                PaymentCost::RemoveCounters {
                                    from: ObjectSelector::This,
                                    kind: Some(CounterKind::Loyalty),
                                    ..
                                }
                            ))
                    })
                    .flat_map(CostComponent::resolving),
                // A hand ability may discard its own card to a matching discard
                // cost unless another part of the cost already discards it.
                (ability.discards_source() || ability.source_leaves()).then_some(source),
            )
    }

    /// CR 601.2f, 702.6a: each "pay {3} or discard a card" cost needs one
    /// branch payable, its mana branch priced for `targets`.
    pub(crate) fn alternative_branches_payable(
        &self,
        player: PlayerId,
        source: Option<ObjectId>,
        ability: &ActivatedAbilityDefinition,
        targets: impl Iterator<Item = Target> + Clone,
        operation: &Operation<impl Borrow<EffectiveActivation>>,
    ) -> bool {
        ability.costs.iter().all(|cost| {
            let PaymentCost::AnyOf(branches) = cost else {
                return true;
            };
            branches.iter().any(|branch| match branch {
                PaymentCost::Mana(mana) => {
                    let priced = self.price_activation_branch(
                        player,
                        source,
                        ability,
                        targets.clone(),
                        mana.clone(),
                    );
                    self.can_pay_announced_activation(player, &priced, operation)
                }
                other => source.is_none_or(|source| {
                    self.nonmana_parts_payable(
                        player,
                        source,
                        CostComponent::resolving(other),
                        None,
                    )
                }),
            })
        })
    }

    pub(super) fn hand_cost_candidates(
        &self,
        player: PlayerId,
        source: ObjectId,
        reserved: Option<ObjectId>,
        asker: Asker<'_>,
        part: &CostComponent,
    ) -> Option<(Vec<ObjectId>, usize)> {
        match part {
            CostComponent::ExileFromHand {
                predicate,
                remaining,
                ..
            } => Some((
                self.hand_exile_objects(player, Some(source), predicate)
                    .collect(),
                usize::from(*remaining),
            )),
            _ => self
                .discard_slot(player, reserved, asker, part)
                .map(|cards| (cards.collect(), 1)),
        }
    }

    fn discard_slot<'a>(
        &'a self,
        player: PlayerId,
        reserved: Option<ObjectId>,
        asker: Asker<'a>,
        part: &'a CostComponent,
    ) -> Option<impl Iterator<Item = ObjectId> + 'a> {
        let predicate = match part {
            CostComponent::Discard => None,
            CostComponent::DiscardMatching(predicate) => Some(predicate),
            _ => return None,
        };
        Some(
            self.discard_candidates(player, reserved)
                .filter(move |&card| {
                    predicate.is_none_or(|p| self.object_matches_predicate(card, p, asker))
                }),
        )
    }

    /// Whether `player` can pay every nonmana part `source` announces, before
    /// any of it is paid. Mana is priced and checked separately. `reserved`
    /// is the hand card the operation itself commits (the spell being cast,
    /// a cycled card), which no discard part may use.
    pub(crate) fn nonmana_parts_payable(
        &self,
        player: PlayerId,
        source: ObjectId,
        parts: impl IntoIterator<Item = impl Borrow<CostComponent>>,
        reserved: Option<ObjectId>,
    ) -> bool {
        self.nonmana_parts_payable_as(
            player,
            source,
            parts,
            reserved,
            Asker::if_present(Some(source)),
        )
    }

    /// [`Game::nonmana_parts_payable`] reading "shares a color with" against
    /// `asker`, which names the face a spell is being cast as (CR 601.2a).
    pub(crate) fn nonmana_parts_payable_as(
        &self,
        player: PlayerId,
        source: ObjectId,
        parts: impl IntoIterator<Item = impl Borrow<CostComponent>>,
        reserved: Option<ObjectId>,
        asker: Asker<'_>,
    ) -> bool {
        let parts: SmallVec<[_; 4]> = parts
            .into_iter()
            .filter(|part| {
                let part = part.borrow();
                !matches!(part, CostComponent::Mana { .. }) && !part.is_tapped_return()
            })
            .collect();
        if parts.is_empty() {
            return true;
        }
        let first = parts[0].borrow();
        if parts.len() == 1 {
            if let Some(mut cards) = self.discard_slot(player, reserved, asker, first) {
                return cards.next().is_some();
            }
        }
        let frame = self.cost_frame(player, Some(source));
        let receipt = PaymentReceipt::default();
        // CR 118.10: identical sacrifices share one pool. Other costs (e.g.
        // forage) still need checking, but only competing departures need matching.
        let mut claims = parts.iter().map(Borrow::borrow).filter(|part| {
            matches!(
                part,
                CostComponent::Sacrifice(..) | CostComponent::ReturnToHand(..)
            ) || part.fixed_departure(Some(source)).is_some()
        });
        let mut counted_sacrifices = false;
        if let Some(part @ CostComponent::Sacrifice(cost, _)) = claims.next() {
            if !cost.distinct_names {
                let copies = claims.try_fold(1usize, |n, other| (other == part).then_some(n + 1));
                if let Some(copies) = copies.filter(|&n| n > 1) {
                    let candidates =
                        self.cost_objects(player, Some(source), &frame, part, &receipt, &[]);
                    if candidates.len() < cost.count.saturating_mul(copies) {
                        return false;
                    }
                    counted_sacrifices = true;
                }
            }
        }
        let mut departures = Vec::new();
        let mut hand_slots = Vec::new();
        for part in &parts {
            let part = part.borrow();
            let (slots, candidates, count) = if let Some((cards, count)) =
                self.hand_cost_candidates(player, source, reserved, asker, part)
            {
                (&mut hand_slots, cards, count)
            } else {
                match part {
                    CostComponent::Sacrifice(..) if counted_sacrifices => continue,
                    CostComponent::Sacrifice(cost, _) | CostComponent::ReturnToHand(cost, _) => (
                        &mut departures,
                        self.cost_objects(player, Some(source), &frame, part, &receipt, &[]),
                        cost.count,
                    ),
                    // Graveyard cards are checked with mana (graveyard_cost),
                    // and counter costs are checked together below.
                    CostComponent::ExileFromGraveyard { .. }
                    | CostComponent::CollectEvidence { .. }
                    | CostComponent::RemoveCounters { .. } => continue,
                    _ => {
                        if let Some(object) = part.fixed_departure(Some(source)) {
                            departures.push(vec![object]);
                        }
                        if !self.can_pay_component(player, Some(source), &frame, part, &receipt) {
                            return false;
                        }
                        continue;
                    }
                }
            };
            if candidates.len() < count {
                return false;
            }
            if let CostComponent::Sacrifice(cost, _) | CostComponent::ReturnToHand(cost, _) = part {
                if cost.distinct_names && self.distinct_cost_names(&candidates, count) < count {
                    return false;
                }
            }
            // One component already has distinct candidates.
            if parts.len() > 1 {
                slots.extend(std::iter::repeat_n(candidates, count));
            }
        }
        // CR 118.10: each departure needs a distinct object, even when one
        // is fixed and another is chosen.
        (departures.len() < 2 || every_slot_fills(&departures, |_| true))
            && (hand_slots.len() < 2 || every_slot_fills(&hand_slots, |_| true))
            && self.can_pay_player_counter_components(player, parts.iter().map(Borrow::borrow))
            && self.counter_costs_payable(&parts, &frame, &receipt, None)
    }

    /// Record one legal object payment and return whether this completes
    /// the component. Sacrifices and returns are reserved until the whole cost is paid.
    pub(crate) fn pay_cost_object(
        &mut self,
        player: PlayerId,
        component: &mut CostComponent,
        receipt: &mut PaymentReceipt,
        object: ObjectId,
    ) -> bool {
        match component {
            CostComponent::Sacrifice(cost, toward) => {
                receipt.contribute(object, How::Sacrificed, *toward);
                cost.count -= 1;
                cost.count == 0
            }
            CostComponent::SacrificePower { power } => {
                let contribution = self
                    .state
                    .permanent_of(object)
                    .map_or(0, |id| i64::from(self.characteristics(id).power));
                receipt.contribute(object, How::Sacrificed, Toward::Printed);
                *power -= contribution;
                // The payer finishes explicitly (`Action::PayCost`) so more
                // creatures can be sacrificed once the power is enough.
                false
            }
            CostComponent::ReturnToHand(cost, toward) => {
                receipt.contribute(object, How::Returned, *toward);
                cost.count -= 1;
                cost.count == 0
            }
            CostComponent::Tap(cost, toward) => {
                // A resolving tap is made as each permanent is chosen; it is
                // not a {T} cost, so summoning sickness doesn't matter.
                let Some(permanent) = self.state.permanent_of(object) else {
                    return false;
                };
                self.tap_permanent(permanent, false, Some(player));
                receipt.contribute(object, How::Tapped, *toward);
                cost.count -= 1;
                cost.count == 0
            }
            CostComponent::Exile { linked, .. } => {
                let Some(exiled) = self
                    .latest_appearance(object)
                    .and_then(|appearance| self.move_appearance(appearance, ZoneType::Exile))
                else {
                    return false;
                };
                let paid = exiled
                    .departed
                    .map_or(exiled.arrival.id(), |prior| prior.id());
                receipt.contribute(paid, How::Exiled, exile_toward(*linked));
                true
            }
            // CR 701.59a, CR 601.2h: the chosen cards leave together when
            // the payment finishes, so they stay in the graveyard until then.
            CostComponent::ExileFromGraveyard { remaining, .. } => {
                receipt.contribute(object, How::Exiled, Toward::GraveyardExile);
                *remaining -= 1;
                *remaining == 0
            }
            // CR 701.59a: each card exiled adds its mana value; the payer
            // finishes with `PayCost` once the total reaches the threshold.
            CostComponent::CollectEvidence { value, linked, .. } => {
                let gained = u16::from(self.object_mana_value(object));
                receipt.contribute(object, How::Exiled, evidence_toward(*linked));
                *value = value.saturating_add(gained);
                false
            }
            // CR 701.61a: a Food sacrificed finishes the forage; exiled
            // cards stay in the graveyard until the third commits.
            CostComponent::Forage { exiled } => {
                if self.state.permanent_of(object).is_some() {
                    receipt.contribute(object, How::Sacrificed, Toward::Forage);
                    return true;
                }
                receipt.contribute(object, How::Exiled, Toward::Forage);
                *exiled += 1;
                *exiled >= FORAGE_CARDS
            }
            CostComponent::Reveal(_) => {
                self.reveal_hand_cards(player, &[object]);
                receipt.contribute(object, How::Revealed, Toward::Printed);
                true
            }
            CostComponent::Behold {
                remaining,
                exile,
                creature_type,
                ..
            } => {
                if let Some(name) = creature_type {
                    receipt.choose_creature_type(name);
                }
                if *exile {
                    let Some(exiled) = self
                        .latest_appearance(object)
                        .and_then(|appearance| self.move_appearance(appearance, ZoneType::Exile))
                    else {
                        return false;
                    };
                    receipt.contribute(exiled.arrival.id(), How::Exiled, Toward::LinkedExile);
                } else {
                    if self.state.zones.contains(object, ZoneType::Hand, player) {
                        self.reveal_hand_cards(player, &[object]);
                    }
                    receipt.contribute(object, How::Beheld, Toward::Printed);
                }
                *remaining -= 1;
                *remaining == 0
            }
            CostComponent::Blight(count) => {
                for _ in 0..*count {
                    receipt.contribute(object, How::Blighted, Toward::Printed);
                }
                true
            }
            CostComponent::Choose(_) => {
                receipt.contribute(object, How::Chosen, Toward::Printed);
                true
            }
            CostComponent::Unattach(_) => {
                self.unattach_as_cost(object, receipt);
                true
            }
            _ => unreachable!("not an object payment"),
        }
    }

    /// How many distinct current names `candidates` have, up to `limit`
    /// (CR 201.2).
    fn distinct_cost_names(&self, candidates: &[ObjectId], limit: usize) -> usize {
        self.with_layer_board(|board| {
            super::statics::count_distinct_names(
                candidates
                    .iter()
                    .filter_map(|&object| self.state.permanent_of(object))
                    .map(|id| board.view(id).name),
                limit,
            )
        })
    }

    /// Whether `player` can pay every component of an as-enters `cost` for `object`.
    pub(crate) fn entry_cost_payable(
        &self,
        player: PlayerId,
        object: ObjectId,
        cost: &PaymentCost,
    ) -> bool {
        let frame = Frame::new(player, Vec::new());
        let receipt = PaymentReceipt::default();
        CostComponent::resolving(cost)
            .iter()
            .all(|part| self.can_pay_component(player, Some(object), &frame, part, &receipt))
    }

    pub(crate) fn can_pay_component(
        &self,
        player: PlayerId,
        source: Option<ObjectId>,
        frame: &Frame,
        component: &CostComponent,
        receipt: &PaymentReceipt,
    ) -> bool {
        let objects = || self.cost_objects(player, source, frame, component, receipt, &[]);
        match component {
            CostComponent::Mana { cost, help } => self.payable_with_help(
                player,
                &self.pooled_mana(player),
                cost,
                CostPermissionContext::from_help(*help),
            ),
            CostComponent::RevealChosen => source
                .and_then(|object| self.state.knowledge.secret_choice(object))
                .is_some_and(|choice| choice.chooser == player),
            CostComponent::Life(life) => self.can_pay_life(player, *life),
            CostComponent::OpponentGainsLife(life) => {
                *life == 0 || self.can_gain_life(PlayerId(1 - player.0))
            }
            CostComponent::LifeForMana(pip) => {
                self.can_pay_life(player, LifePayment::LIFE)
                    && self.life_payment_colors(player) & pip.life_permission() != 0
            }
            CostComponent::RemovePlayerCounters(kind, count) => {
                self.can_pay_player_counters(player, *kind, u32::from(*count))
            }
            CostComponent::GetCounters(..) => true,
            CostComponent::AnyOf(branches) => branches.iter().any(|branch| {
                self.can_pay_player_counter_components(player, branch)
                    && branch
                        .iter()
                        .all(|cost| self.can_pay_component(player, source, frame, cost, receipt))
            }),
            CostComponent::Behold {
                predicate,
                remaining,
                ..
            } => {
                self.behold_candidates(player, source, predicate)
                    .filter(|object| !receipt.paid_as(How::Beheld).any(|paid| paid == *object))
                    .take(usize::from(*remaining))
                    .count()
                    >= usize::from(*remaining)
            }
            CostComponent::BeholdChosenType {
                predicate, count, ..
            } => !self
                .behold_types(player, source, predicate, *count, receipt)
                .is_empty(),
            CostComponent::Blight(_) => self.blight_candidates(player).next().is_some(),
            CostComponent::Choose(_) | CostComponent::Unattach(_) => !objects().is_empty(),
            CostComponent::AddCounters(..) => source
                .and_then(|object| self.state.permanent_of(object))
                .is_none_or(|id| self.can_have_counters_put_on(id)),
            CostComponent::Sacrifice(cost, _) | CostComponent::ReturnToHand(cost, _)
                if cost.distinct_names =>
            {
                self.distinct_cost_names(&objects(), cost.count) >= cost.count
            }
            CostComponent::Sacrifice(cost, _) | CostComponent::ReturnToHand(cost, _) => {
                objects().len() >= cost.count
            }
            CostComponent::SacrificePower { power } => {
                if *power <= 0 {
                    return true;
                }
                // Reserved sacrifices are still on the battlefield until the
                // batch commits. Offset their positive power once up front.
                let reserved: i64 = receipt
                    .paid_as(How::Sacrificed)
                    .filter_map(|object| self.state.permanent_of(object))
                    .filter(|&id| {
                        self.live_permanent(id).controller == player && !self.is_phased_out(id)
                    })
                    .filter_map(|id| self.sacrifice_power(id))
                    .map(|power| power.max(0))
                    .sum();
                let mut available = -reserved;
                self.iter_battlefield_permanents(player).any(|id| {
                    available += self.sacrifice_power(id).unwrap_or(0).max(0);
                    available >= *power
                })
            }
            CostComponent::Tap(cost, _) => {
                self.tap_cost_objects(player, source, cost, frame)
                    .take(cost.count)
                    .count()
                    == cost.count
            }
            CostComponent::RemoveCounters { .. } => {
                self.counter_costs_payable(std::slice::from_ref(component), frame, receipt, None)
            }
            CostComponent::ExileFromGraveyard {
                remaining,
                predicate,
            } => {
                let count = usize::from(*remaining);
                self.graveyard_exile_matches(player, source, None, predicate)
                    .filter(unreserved_exiles(receipt))
                    .take(count)
                    .count()
                    == count
            }
            CostComponent::ExileFromGraveyardSymbols {
                color,
                min_symbols,
                symbols,
                ..
            } => {
                let available: u32 = objects()
                    .into_iter()
                    .map(|object| self.graveyard_symbols(object, *color))
                    .sum();
                available + u32::from(*symbols) >= u32::from(*min_symbols)
            }
            CostComponent::CollectEvidence {
                min_value, value, ..
            } => self.has_evidence(
                self.graveyard_objects(player)
                    .filter(unreserved_exiles(receipt)),
                *min_value,
                *value,
            ),
            CostComponent::Forage { exiled } => {
                // CR 701.61a: after the first exile only the exile route remains.
                let needed = usize::from(FORAGE_CARDS - exiled);
                self.graveyard_objects(player)
                    .filter(unreserved_exiles(receipt))
                    .take(needed)
                    .count()
                    == needed
                    || (*exiled == 0
                        && self
                            .forage_foods(player, source, frame, receipt, &[])
                            .next()
                            .is_some())
            }
            CostComponent::ExileFromGraveyardCardTypes {
                min_types, types, ..
            } => {
                let mut among = *types;
                for object in objects() {
                    among.extend(self.state[object].types.types);
                }
                among.len() >= usize::from(*min_types)
            }
            // Before the first pick, a full matching proves affordability.
            // Stop as soon as it exists without collecting the remaining offers.
            CostComponent::Craft {
                chosen: 0,
                slots,
                predicate,
                ..
            } if !slots.is_empty() => {
                let pool = self.craft_materials(player, source, frame, predicate, receipt);
                self.filled_selection_slots(slots.iter(), pool, Asker::Frame(frame)) == slots.len()
            }
            // CR 702.167a: with slots, an offer exists only while the chosen
            // materials and the pool can still fill every slot.
            CostComponent::Craft { chosen, slots, .. } if !slots.is_empty() => {
                usize::from(*chosen) >= slots.len() || !objects().is_empty()
            }
            CostComponent::Craft { min, chosen, .. } => {
                objects().len() >= usize::from(min.saturating_sub(*chosen))
            }
            CostComponent::ExileFromHand { remaining, .. } => {
                objects().len() >= usize::from(*remaining)
            }
            CostComponent::DiscardAtRandom => {
                self.discard_candidates(player, None).next().is_some()
            }
            CostComponent::Discard
            | CostComponent::DiscardMatching(_)
            | CostComponent::Reveal(_)
            | CostComponent::Exile { .. } => !objects().is_empty(),
            _ => true,
        }
    }

    /// CR 101.2: an opponent's resolving spell or ability can't offer the
    /// discard or sacrifice an "unless" payment owes. Entry and cost
    /// payments are unaffected.
    fn opponent_effect_bars_components(
        &self,
        payment: &PaymentProgress,
        resolving: &Frame,
        components: &[CostComponent],
    ) -> bool {
        if payment.entry.is_some() {
            return false;
        }
        let cause = resolving.env.resolving_controller;
        use crate::state::effect::Modification;
        components.iter().any(|component| {
            let rule = match component {
                CostComponent::Discard
                | CostComponent::DiscardMatching(_)
                | CostComponent::DiscardAtRandom
                | CostComponent::DiscardHand => Modification::OpponentEffectsCantCauseDiscard,
                CostComponent::Sacrifice(..) | CostComponent::SacrificePower { .. } => {
                    Modification::OpponentEffectsCantCauseSacrifice
                }
                _ => return false,
            };
            self.opponent_effect_prohibits(payment.player, cause, &rule)
        })
    }

    /// CR 701.59a: a card this payment exiles as its source cannot also be
    /// chosen as evidence or another exiled card, wherever the source
    /// component sits among the owed ones.
    fn receipt_reserving_source<'a>(
        &self,
        payment: &'a PaymentProgress,
        resolving: &Frame,
    ) -> std::borrow::Cow<'a, PaymentReceipt> {
        let mut receipt = std::borrow::Cow::Borrowed(&payment.receipt);
        if payment.owed.contains(&CostComponent::Source(How::Exiled)) {
            if let Some(card) = self.resolving_exile_source(payment, resolving) {
                receipt
                    .to_mut()
                    .contribute(card, How::Exiled, Toward::Printed);
            }
        }
        receipt
    }

    /// Whether `payment.player` can pay every remaining component after the
    /// front one (e.g. a composite ward's life component after its mana).
    pub(crate) fn can_pay_remaining_tail(
        &self,
        payment: &PaymentProgress,
        resolving: &Frame,
    ) -> bool {
        if !self.can_pay_player_counter_components(payment.player, &payment.owed)
            || self.opponent_effect_bars_components(payment, resolving, &payment.owed)
        {
            return false;
        }
        let source = payment.entry.or_else(|| resolving.source_ref());
        let receipt = self.receipt_reserving_source(payment, resolving);
        // CR 118.3: the front discard draws on the same hand as the tail's.
        let mut discard_slots = Vec::new();
        for (index, component) in payment.owed.iter().enumerate() {
            if let Some(cards) =
                self.discard_slot(payment.player, None, Asker::if_present(source), component)
            {
                discard_slots.push(cards.collect());
                continue;
            }
            match component {
                _ if index == 0 => continue,
                CostComponent::Mana { cost, .. } => {
                    if !self.can_pay_mana_cost(payment.player, cost) {
                        return false;
                    }
                }
                CostComponent::ExileFromGraveyard { .. }
                | CostComponent::CollectEvidence { .. } => {
                    if !self.can_pay_component(
                        payment.player,
                        source,
                        resolving,
                        component,
                        &receipt,
                    ) {
                        return false;
                    }
                }
                _ => {}
            }
        }
        (matches!(payment.current(), Some(CostComponent::Mana { .. }))
            || self.can_pay_life(payment.player, payment.tail_life()))
            && every_slot_fills(&discard_slots, |_| true)
    }

    /// The graveyard card a resolving "exile this" payment exiles: the card
    /// the source became when it died (CR 400.7e), while it is still there.
    pub(crate) fn resolving_exile_source(
        &self,
        payment: &PaymentProgress,
        resolving: &Frame,
    ) -> Option<ObjectId> {
        let source = payment.entry.or_else(|| resolving.source_ref())?;
        [Some(source), self.state.zones.successor(source)]
            .into_iter()
            .flatten()
            .find(|&object| {
                self.state.zones.is_latest(object)
                    && self.state.zones.zone_of(object) == Some(ZoneType::Graveyard)
            })
    }

    /// The untapped permanent a resolving "tap this" payment taps. It is not
    /// a {T} cost, so summoning sickness does not bar it (CR 302.6).
    pub(crate) fn resolving_tap_source(
        &self,
        payment: &PaymentProgress,
        resolving: &Frame,
    ) -> Option<PermanentId> {
        let source = payment.entry.or_else(|| resolving.source_ref())?;
        let permanent = self.state.permanent_of(source)?;
        self.state.permanents[permanent]
            .as_ref()
            .is_some_and(|permanent| !permanent.tapped)
            .then_some(permanent)
    }

    /// The source and frame a resolution payment pays from: an entry payment
    /// pays for the entering object, any other for the resolving frame.
    fn resolution_payment_frame<'a>(
        &self,
        payment: &PaymentProgress,
        resolving: &'a Frame,
    ) -> (Option<ObjectId>, std::borrow::Cow<'a, Frame>) {
        let source = payment.entry.or_else(|| resolving.source_ref());
        let frame = match payment.entry {
            Some(_) => std::borrow::Cow::Owned(self.cost_frame(payment.player, source)),
            None => std::borrow::Cow::Borrowed(resolving),
        };
        (source, frame)
    }

    pub(super) fn can_select_payment_object(
        &self,
        payment: &PaymentProgress,
        resolving: &Frame,
        object: ObjectId,
    ) -> bool {
        let Some(component) = payment.current() else {
            return false;
        };
        let source = payment.entry.or_else(|| resolving.source_ref());
        let predicate = match component {
            CostComponent::CollectEvidence { .. } => None,
            CostComponent::ExileFromGraveyard { predicate, .. } => Some(predicate),
            _ => {
                return self
                    .payment_object_choices(payment, resolving)
                    .contains(&object)
            }
        };
        // Reserved cards stay in their owner's graveyard until the whole cost commits.
        let receipt = self.receipt_reserving_source(payment, resolving);
        self.state.zones.zone_of(object) == Some(ZoneType::Graveyard)
            && self.state.objects.card_id(object).is_some()
            && self.state[object].owner == payment.player
            && predicate.is_none_or(|p| self.graveyard_exile_filter(source, None, p)(&object))
            && !reserved_exiles(&receipt).any(|paid| paid == object)
            && self.can_pay_remaining_tail(payment, resolving)
            && self.can_pay_component(payment.player, source, resolving, component, &receipt)
    }

    /// The objects that can pay `payment`'s front object cost (sacrifice,
    /// exile, counter removal, behold), empty when the payment cannot finish.
    pub(crate) fn payment_object_choices(
        &self,
        payment: &PaymentProgress,
        resolving: &Frame,
    ) -> Vec<ObjectId> {
        let Some(component) = payment.current() else {
            return Vec::new();
        };
        if !self.can_pay_remaining_tail(payment, resolving) {
            return Vec::new();
        }
        // Power choices already exclude every pick that cannot finish the cost.
        if let CostComponent::SacrificePower { power } = component {
            return self.sacrifice_power_choices(payment.player, *power, &payment.receipt);
        }
        let (source, frame) = self.resolution_payment_frame(payment, resolving);
        let receipt = self.receipt_reserving_source(payment, resolving);
        let objects = || {
            self.cost_objects(
                payment.player,
                source,
                &frame,
                component,
                &receipt,
                &payment.owed,
            )
        };
        if let CostComponent::CollectEvidence {
            min_value, value, ..
        } = component
        {
            let cards = objects();
            if self.has_evidence(cards.iter().copied(), *min_value, *value) {
                return cards;
            }
            return Vec::new();
        }
        if !self.can_pay_component(payment.player, source, &frame, component, &receipt) {
            return Vec::new();
        }
        objects()
    }

    /// Whether `payment` can finish after choosing `branch` of its front
    /// `AnyOf` cost.
    pub(crate) fn can_pay_payment_branch(
        &self,
        payment: &PaymentProgress,
        resolving: &Frame,
        branch: &[CostComponent],
    ) -> bool {
        let (source, frame) = self.resolution_payment_frame(payment, resolving);
        self.can_pay_remaining_tail(payment, resolving)
            && self.can_pay_player_counter_components(
                payment.player,
                branch.iter().chain(payment.owed.iter().skip(1)),
            )
            && !self.opponent_effect_bars_components(payment, resolving, branch)
            && branch.iter().all(|part| {
                self.can_pay_component(payment.player, source, &frame, part, &payment.receipt)
            })
    }

    /// Record that `payment`'s front component was paid and advance.
    /// Once committed, trailing life and player-counter costs pay immediately.
    pub(crate) fn advance_resolution_payment(
        &mut self,
        mut payment: PaymentProgress,
        frame: Execution,
    ) -> Result<(), AgentError> {
        if payment.waterbends() {
            payment.waterbend = true;
        }
        close_evidence_batch(
            &payment.owed,
            &payment.receipt,
            &mut payment.evidence_batches,
        );
        payment.owed.remove(0);
        payment.committed = true;
        while !payment.can_decline() {
            let life = match payment.owed.first() {
                Some(&CostComponent::RemovePlayerCounters(kind, count)) => {
                    self.pay_player_counters(payment.player, kind, count.into())?;
                    payment.owed.remove(0);
                    continue;
                }
                Some(CostComponent::Life(life)) => *life,
                Some(CostComponent::LifeForMana(_)) => LifePayment::LIFE,
                _ => break,
            };
            payment.owed.remove(0);
            self.pay_life_cost(payment.player, life, &mut payment.receipt)?;
        }
        if payment.owed.is_empty() {
            self.finish_resolution_payment(payment, frame)?;
        } else {
            self.continue_resolution(frame, Some(payment.decision()))?;
        }
        Ok(())
    }

    /// CR 701.61a: each Food sacrificed, or three cards exiled, is a forage.
    pub(super) fn emit_foraged(&mut self, player: PlayerId, receipt: &PaymentReceipt) {
        let foraged = receipt.contributed(How::Sacrificed, Toward::Forage).count()
            + receipt.contributed(How::Exiled, Toward::Forage).count() / usize::from(FORAGE_CARDS);
        for _ in 0..foraged {
            self.emit(GameEvent::Foraged { player });
        }
    }

    /// The cost of a resolution payment is paid: spend its once-each-turn
    /// option, then run the "if paid" branch before the rest of `frame`.
    /// The branch reads the objects this payment's printed cost took from `frame.spent`
    /// ("a copy of the blighted creature", CR 608.2c), beside the mana the
    /// resolving spell was cast with: mana spent now is not mana spent to
    /// cast it (CR 601.2h).
    pub(crate) fn finish_resolution_payment(
        &mut self,
        payment: PaymentProgress,
        mut frame: Execution,
    ) -> Result<(), AgentError> {
        if let Some(key) = payment.spends {
            self.spend_once_each_turn(key);
        }
        if payment.waterbend || payment.waterbends() {
            self.record_bending(payment.player, crate::flow::turn::Bending::Water);
        }
        let counters = self.removed_counter_events(payment.player, &payment.receipt);
        debug_assert!(counters.is_ok());
        self.emit_foraged(payment.player, &payment.receipt);
        self.commit_evidence(payment.player, &payment.evidence_batches)?;
        let exiles = self.reserved_exile_proposals(&payment.receipt, &payment.evidence_batches);
        debug_assert!(exiles.is_ok());
        let cost_events: Vec<_> = counters
            .unwrap_or_default()
            .into_iter()
            .chain(exiles.unwrap_or_default())
            .chain(
                payment
                    .receipt
                    .paid_as(How::Sacrificed)
                    .map(|target| ProposedEvent::Sacrifice { target })
                    .chain(self.returned_permanent_moves(&payment.receipt))
                    .chain(self.blight_counter_events(payment.player, &payment.receipt)),
            )
            .collect();
        if !payment.if_paid.is_empty() {
            // A permanent tapped only to help pay mana is not an object the
            // cost names.
            let named = payment.receipt.contributions().iter();
            for paid in named.filter(|paid| paid.toward == Toward::Printed) {
                frame
                    .env_mut()
                    .spent
                    .contribute(paid.object, paid.how, paid.toward);
            }
        }
        if payment.times_paid != 0 {
            frame.results_mut().times_paid += i32::from(payment.times_paid);
        }
        frame.prepend_effects(payment.if_paid.into_iter());
        if cost_events.is_empty() {
            if !matches!(
                frame.active_root(),
                Some(RootCompletion::TurnFaceUp { .. } | RootCompletion::UnlockDoor { .. })
            ) {
                self.record_public_resolution_payment(payment.player, &payment.receipt);
            }
        } else {
            frame.push(
                Frame {
                    batch: Some(self.event_batch(EventBinding::None, cost_events)),
                    ..Frame::from_env(
                        FrameEnv {
                            spent: payment.receipt,
                            ..FrameEnv::new(payment.player)
                        },
                        Vec::new(),
                    )
                },
                ReturnAction::ResolutionPayment,
            );
        }
        self.run_execution(frame)
    }
}

impl Game {
    pub(super) fn begin_special_action_payment(
        &mut self,
        player: PlayerId,
        object: ObjectId,
        cost: CostComponent,
        announcement: super::knowledge::Announcement,
        completion: RootCompletion,
    ) -> Result<(), AgentError> {
        self.announce(announcement, |game| {
            game.suspend_special_action_payment(player, object, cost, completion);
            Ok(())
        })
    }

    /// Start paying a special action whose announcement is already open.
    pub(super) fn suspend_special_action_payment(
        &mut self,
        player: PlayerId,
        object: ObjectId,
        cost: CostComponent,
        completion: RootCompletion,
    ) {
        let mut frame = Frame::new(player, Vec::new());
        frame.bind_source(Some(object), Some(object));
        let frame = frame.with_root(completion);
        let mut payment = PaymentProgress::new(player, vec![cost], vec![], vec![]);
        payment.committed = true;
        *self.state.suspended_decision_mut() = Some(SuspendedResolution {
            execution: frame,
            decision: Decision::Payment(payment),
        });
    }

    pub(super) fn sacrifice_payment_candidates<A>(
        &self,
        player: PlayerId,
        payment: &Payment<A>,
        how: How,
        cost: &SacrificeCost,
        toward: Toward,
        selected: Option<PermanentId>,
    ) -> Vec<SacrificeCandidate> {
        let board = cost.distinct_names.then(|| self.layer_board());
        let source = self.payment_source_object(&payment.operation);
        let chosen = self.claimed_departures(source, &payment.receipt, &payment.owed);
        let sneak = payment
            .owed
            .first()
            .is_some_and(|component| self.returns_unblocked_attacker(component, source));
        let excluded = self.return_excluded_permanent(&payment.operation, cost, toward);
        let ids = self
            .component_candidates(
                player,
                how,
                cost,
                toward,
                Asker::if_present(source),
                excluded,
            )
            .filter(move |&id| selected.is_none_or(|selected| id == selected))
            .filter(move |id| !chosen.contains(id))
            .filter(move |&id| !sneak || self.is_unblocked_attacker(id))
            .filter(|&id| {
                board.as_ref().is_none_or(|board| {
                    self.unpaid_name(&payment.receipt, how, toward, &board.view(id).name)
                })
            });
        let mut candidates: Vec<_> =
            SacrificeCandidate::group_by_name(ids, board.as_deref()).collect();
        // Groups are numbered from zero in order of first occurrence.
        if cost.distinct_names
            && cost.count > 0
            && !candidates
                .iter()
                .any(|candidate| candidate.name == Some(cost.count - 1))
        {
            candidates.clear();
        }
        candidates
    }

    /// A different name must exist and differ from every earlier pick (CR 201.2).
    fn unpaid_name(&self, receipt: &PaymentReceipt, how: How, toward: Toward, name: &str) -> bool {
        !name.is_empty()
            && receipt
                .contributed(how, toward)
                .filter_map(|object| self.state.permanent_of(object))
                .all(|paid| self.characteristics(paid).name != *name)
    }

    pub(super) fn return_excluded_permanent<A>(
        &self,
        operation: &Operation<A>,
        cost: &SacrificeCost,
        toward: Toward,
    ) -> Option<PermanentId> {
        match *operation {
            Operation::Activation {
                source: ActivationSource::Permanent(id),
                ..
            } if cost.another => Some(id),
            Operation::Spell {
                object, ref cast, ..
            } => self.granted_beam_source(object, cast, toward),
            _ => None,
        }
    }

    /// Candidates allowed by the cost before payment-local selections.
    pub(super) fn component_candidates<'a>(
        &'a self,
        player: PlayerId,
        how: How,
        cost: &'a SacrificeCost,
        toward: Toward,
        asker: Asker<'a>,
        excluded: Option<PermanentId>,
    ) -> impl Iterator<Item = PermanentId> + 'a {
        self.cost_candidates(player, how, &cost.predicate, asker)
            .filter(move |&id| Some(id) != excluded && self.can_pay_toward(id, toward))
    }

    /// A granted beam me up never returns the permanent that grants it
    /// ("can't be beamed up to cast a spell this way").
    pub(super) fn granted_beam_source(
        &self,
        spell: ObjectId,
        cast: &super::game::CastChoices,
        toward: Toward,
    ) -> Option<PermanentId> {
        if toward != Toward::BeamMeUp {
            return None;
        }
        let granted = self.cast_play_permission(spell, cast).is_some_and(|play| {
            play.terms().cost == crate::state::permission::PlayCost::GrantedBeamMeUp
        });
        match cast.route {
            Some(super::cast_permission::PlayRoute::Static { source, .. }) if granted => {
                self.state.permanent_of(source)
            }
            _ => None,
        }
    }

    /// CR 702.196b: a permanent that can't be beamed up can't be returned to
    /// pay a beam me up cost. Every other payment accepts it.
    pub(super) fn can_pay_toward(&self, permanent: PermanentId, toward: Toward) -> bool {
        toward != Toward::BeamMeUp || !self.has_restriction(permanent, Restriction::CantBeBeamedUp)
    }

    fn returns_unblocked_attacker(
        &self,
        component: &CostComponent,
        source: Option<ObjectId>,
    ) -> bool {
        match component {
            CostComponent::ReturnToHand(_, Toward::Ninjutsu) => true,
            CostComponent::ReturnToHand(_, Toward::Alternative) => {
                source.is_some_and(|spell| self.is_sneak_cast(spell))
            }
            _ => false,
        }
    }

    /// Whether the spell on the stack was cast with its sneak cost, not
    /// merely a spell that has sneak (CR 702.190a).
    fn is_sneak_cast(&self, spell: ObjectId) -> bool {
        self.spell_on_stack(spell).is_some_and(|on_stack| {
            on_stack
                .spent
                .was_cast_with(crate::state::permission::PlayKeyword::Sneak)
        })
    }

    /// The cards in hand the front component, an exile from hand, may take.
    pub(super) fn exile_payment_objects(
        &self,
        player: PlayerId,
        payment: &Payment,
    ) -> Vec<ObjectId> {
        match payment.owed.first() {
            Some(component @ CostComponent::ExileFromHand { .. }) => {
                let mut cards = self.announced_cost_objects(player, payment, component);
                self.retain_payable_hand_choices(player, payment, &mut cards);
                cards
            }
            _ => Vec::new(),
        }
    }

    /// Cards in `player`'s hand matching `predicate`, never the spell the
    /// exile pays for.
    pub(super) fn hand_exile_objects<'a>(
        &'a self,
        player: PlayerId,
        source: Option<ObjectId>,
        predicate: &'a CardPredicate,
    ) -> impl Iterator<Item = ObjectId> + 'a {
        self.state
            .zone_cards(ZoneType::Hand, player)
            .map(|card| self.state.object_of(card))
            .filter(move |&other| {
                Some(other) != source
                    && self.object_matches_predicate(other, predicate, Asker::if_present(source))
            })
    }

    /// What `player` may choose to forage with for `payment`: a Food to
    /// sacrifice, or a graveyard card to exile while three can be. Once a
    /// card is chosen only cards are offered. A Food whose mana the rest of
    /// the cost needs is left out.
    pub(crate) fn forage_objects(&self, player: PlayerId, payment: &Payment) -> Vec<ObjectId> {
        let CostComponent::Forage { exiled, .. } = payment.owed[0] else {
            return Vec::new();
        };
        let mut objects = Vec::new();
        if exiled == 0 {
            objects.extend(
                self.sacrifice_payment_choices(
                    player,
                    payment,
                    How::Sacrificed,
                    &FORAGE_FOOD,
                    Toward::Forage,
                    None,
                )
                .filter_map(|id| self.permanent_object(id)),
            );
        }
        let (_, excluded) = self.payment_source_and_exclusion(&payment.operation);
        // CR 601.2h: a chosen discard or sacrifice can supply a forage card.
        let arrivals = self.graveyard_arrivals(player, payment);
        let remaining = FORAGE_CARDS - exiled;
        let cards = self.forage_cards(player, &payment.receipt, excluded, exiled, &arrivals);
        if !cards.is_empty()
            && self.forage_cards_leave_payable(player, payment, &cards, &arrivals, remaining)
        {
            objects.extend(cards);
        }
        objects
    }

    /// Whether exiling the forage's graveyard cards leaves the rest of the
    /// payment payable. Delve, convoke and other help, and a trailing
    /// graveyard exile, are priced on a fork without the exiled cards
    /// (CR 601.2g–h); a plain mana cost keeps the direct check.
    fn forage_cards_leave_payable(
        &self,
        player: PlayerId,
        payment: &Payment,
        cards: &[ObjectId],
        arrivals: &[ObjectId],
        remaining: u8,
    ) -> bool {
        let trailing = &payment.owed[1..];
        let graveyard_cost = trailing.iter().any(|part| {
            matches!(
                part,
                CostComponent::ExileFromGraveyard { .. } | CostComponent::CollectEvidence { .. }
            )
        });
        if !graveyard_cost && self.payment_help(player, payment).is_empty() {
            return self.can_pay_with_mana_abilities(player, payment.mana().0, None);
        }
        let mut fork = self.clone();
        let take = usize::from(remaining);
        let from_graveyard = take.saturating_sub(arrivals.len());
        let in_graveyard = cards.iter().filter(|card| !arrivals.contains(card));
        for card in in_graveyard.take(from_graveyard) {
            if let Some(appearance) = fork.latest_appearance(*card) {
                let _ = fork.move_appearance(appearance, ZoneType::Exile);
            }
        }
        if graveyard_cost {
            let spent = take.min(arrivals.len());
            if fork
                .graveyard_cost(&payment.operation, Some(trailing), &arrivals[spent..])
                .is_some_and(|cost| !fork.graveyard_holds(player, &cost))
            {
                return false;
            }
        }
        fork.modeled_payment_possible(player, payment, None)
    }

    fn forage_cards(
        &self,
        player: PlayerId,
        receipt: &PaymentReceipt,
        excluded: Option<ObjectId>,
        exiled: u8,
        arrivals: &[ObjectId],
    ) -> Vec<ObjectId> {
        self.graveyard_choices(
            self.graveyard_objects(player)
                .chain(arrivals.iter().copied())
                .filter(|&object| Some(object) != excluded)
                .filter(unreserved_exiles(receipt)),
            FORAGE_CARDS - exiled,
        )
    }

    /// Graveyard cards to choose from, in definition order so
    /// interchangeable copies sit together; nothing unless `remaining` of
    /// them are there.
    pub(super) fn graveyard_choices(
        &self,
        cards: impl IntoIterator<Item = ObjectId>,
        remaining: u8,
    ) -> Vec<ObjectId> {
        let mut cards: SmallVec<[_; 32]> = cards
            .into_iter()
            .map(|id| (self.state[id].definition_id, id))
            .collect();
        if cards.len() < usize::from(remaining) {
            return Vec::new();
        }
        cards.sort_unstable();
        cards.into_iter().map(|(_, id)| id).collect()
    }

    /// A card source committed to moving for its own cost cannot also pay
    /// the graveyard-exile cost (CR 601.2h, 602.2b).
    pub(super) fn graveyard_exile_matches<'a>(
        &'a self,
        player: PlayerId,
        source: Option<ObjectId>,
        excluded: Option<ObjectId>,
        predicate: &'a CardPredicate,
    ) -> impl Iterator<Item = ObjectId> + 'a {
        self.graveyard_objects(player)
            .filter(self.graveyard_exile_filter(source, excluded, predicate))
    }

    /// Total mana value of `player`'s graveyard: the most evidence they can
    /// collect (CR 701.59a).
    pub(super) fn graveyard_mana_value(&self, player: PlayerId) -> u32 {
        self.graveyard_objects(player)
            .map(|id| u32::from(self.object_mana_value(id)))
            .sum()
    }

    pub(super) fn graveyard_objects(
        &self,
        player: PlayerId,
    ) -> impl Iterator<Item = ObjectId> + '_ {
        self.state
            .zones
            .zone_objects(ZoneType::Graveyard, player)
            .card_objects(&self.state.objects)
            .map(|(object, _)| object)
    }

    fn graveyard_exile_filter<'a>(
        &'a self,
        source: Option<ObjectId>,
        excluded: Option<ObjectId>,
        predicate: &'a CardPredicate,
    ) -> impl Fn(&ObjectId) -> bool + 'a {
        let asker = Asker::if_present(source);
        let unconstrained = predicate.is_default();
        move |&object| {
            Some(object) != excluded
                && (unconstrained || self.object_matches_predicate(object, predicate, asker))
        }
    }

    pub(super) fn payment_source_and_exclusion<A: Borrow<EffectiveActivation>>(
        &self,
        operation: &Operation<A>,
    ) -> (Option<ObjectId>, Option<ObjectId>) {
        let source = self.payment_source_object(operation);
        // A spell on the stack cannot pay its own exile cost (CR 601.2a).
        // A card ability can use its source unless another cost moves it.
        let excluded = match operation {
            Operation::Activation { ability, .. }
                if !ability.borrow().source_leaves() && !ability.borrow().discards_source() =>
            {
                None
            }
            _ => source,
        };
        (source, excluded)
    }

    /// The exile cost remaining after planned arrivals
    /// (CR 601.2g–h). Once priced, the payment owns the obligation.
    pub(crate) fn graveyard_cost<A: Borrow<EffectiveActivation>>(
        &self,
        operation: &Operation<A>,
        owed: Option<&[CostComponent]>,
        arrivals: &[ObjectId],
    ) -> Option<GraveyardExile> {
        let mut need = if let Some(owed) = owed {
            owed.iter()
                .find_map(|component| match component {
                    CostComponent::ExileFromGraveyard {
                        predicate,
                        remaining,
                    } => Some(GraveyardExileNeed::Count {
                        predicate: Box::new(predicate.clone()),
                        count: *remaining,
                    }),
                    _ => None,
                })
                .or_else(|| {
                    CostComponent::evidence_needed(owed)
                        .map(|min_value| GraveyardExileNeed::Evidence { min_value })
                })
        } else if let Operation::Activation { ability, .. } = operation {
            ability.borrow().costs.iter().find_map(|cost| match cost {
                PaymentCost::ExileFromGraveyard { predicate, count } if *count > 0 => {
                    Some(GraveyardExileNeed::Count {
                        predicate: Box::new(predicate.clone()),
                        count: *count,
                    })
                }
                PaymentCost::CollectEvidence(min_value)
                | PaymentCost::CollectEvidenceLinked(min_value)
                    if *min_value > 0 =>
                {
                    Some(GraveyardExileNeed::Evidence {
                        min_value: *min_value,
                    })
                }
                _ => None,
            })
        } else {
            None
        }?;
        // Each card a chosen discard or sacrifice is about to put there is
        // one more the cost may exile (CR 601.2h).
        match &mut need {
            GraveyardExileNeed::Count { count, .. } => {
                *count = count.saturating_sub(u8::try_from(arrivals.len()).unwrap_or(u8::MAX));
            }
            GraveyardExileNeed::Evidence { min_value } => {
                let arriving = arrivals
                    .iter()
                    .map(|&id| u16::from(self.object_mana_value(id)))
                    .fold(0u16, u16::saturating_add);
                *min_value = min_value.saturating_sub(arriving);
            }
        }
        let (source, excluded) = self.payment_source_and_exclusion(operation);
        Some(GraveyardExile {
            need,
            source,
            excluded,
        })
    }

    /// Cards reserved for graveyard exile on the announced payment in progress.
    pub(crate) fn reserved_graveyard_exiles(&self) -> Vec<ObjectId> {
        self.paying()
            .map(|(_, payment, _)| reserved_exiles(&payment.receipt).collect())
            .unwrap_or_default()
    }

    /// Whether `player`'s graveyard holds the cards `cost` exiles.
    pub(crate) fn graveyard_holds(&self, player: PlayerId, cost: &GraveyardExile) -> bool {
        self.graveyard_shortfall_count(player, cost) == 0
    }

    /// How much more `player`'s graveyard still needs to satisfy `cost`
    /// (missing cards for a counted exile, or missing mana value for collect evidence).
    pub(crate) fn graveyard_shortfall_count(
        &self,
        player: PlayerId,
        cost: &GraveyardExile,
    ) -> usize {
        let reserved = self.paying().map(|(_, payment, _)| &payment.receipt);
        let not_reserved = |object: &ObjectId| {
            !reserved.is_some_and(|receipt| reserved_exiles(receipt).any(|paid| paid == *object))
        };
        match &cost.need {
            GraveyardExileNeed::Count { predicate, count } => {
                let count = usize::from(*count);
                let have = self
                    .graveyard_exile_matches(player, cost.source, cost.excluded, predicate)
                    .filter(not_reserved)
                    .take(count)
                    .count();
                count - have
            }
            GraveyardExileNeed::Evidence { min_value } => usize::from(
                self.evidence_shortfall(
                    self.graveyard_objects(player)
                        .filter(|id| Some(*id) != cost.excluded && not_reserved(id)),
                    *min_value,
                ),
            ),
        }
    }

    /// How much more `player`'s graveyard still needs to satisfy `cost`,
    /// excluding `reserved` cards already committed to exile.
    pub(crate) fn graveyard_shortfall_excluding(
        &self,
        player: PlayerId,
        cost: &GraveyardExile,
        reserved: &[ObjectId],
    ) -> usize {
        match &cost.need {
            GraveyardExileNeed::Count { predicate, count } => {
                let count = usize::from(*count);
                let have = self
                    .graveyard_exile_matches(player, cost.source, cost.excluded, predicate)
                    .filter(|object| !reserved.contains(object))
                    .take(count)
                    .count();
                count - have
            }
            GraveyardExileNeed::Evidence { min_value } => usize::from(
                self.evidence_shortfall(
                    self.graveyard_objects(player)
                        .filter(|id| Some(*id) != cost.excluded && !reserved.contains(id)),
                    *min_value,
                ),
            ),
        }
    }

    /// What `player` may choose next for a pending graveyard-exile cost,
    /// once its mana is paid: the matching cards not already chosen.
    pub(crate) fn graveyard_exile_objects(
        &self,
        player: PlayerId,
        payment: &Payment,
    ) -> Vec<ObjectId> {
        let any = CardPredicate::default();
        let (predicate, remaining) = match &payment.owed[0] {
            CostComponent::ExileFromGraveyard {
                predicate,
                remaining,
            } => (predicate, *remaining),
            CostComponent::ExileFromGraveyardSymbols { predicate, .. }
            | CostComponent::ExileFromGraveyardCardTypes { predicate, .. } => (predicate, 0),
            CostComponent::CollectEvidence { .. } => (&any, 0),
            craft @ CostComponent::Craft { .. } => {
                return self.announced_cost_objects(player, payment, craft);
            }
            _ => return Vec::new(),
        };
        self.graveyard_choices(
            self.pending_graveyard_matches(player, payment, predicate),
            remaining,
        )
    }

    fn pending_graveyard_matches<'a>(
        &'a self,
        player: PlayerId,
        payment: &'a Payment,
        predicate: &'a CardPredicate,
    ) -> impl Iterator<Item = ObjectId> + 'a {
        let (source, excluded) = self.payment_source_and_exclusion(&payment.operation);
        let reserved: SmallVec<[_; 8]> = reserved_exiles(&payment.receipt).collect();
        let present = self
            .graveyard_objects(player)
            .filter(move |card| !reserved.contains(card));
        // CR 601.2h: a chosen discard or sacrifice can supply another card.
        let arriving = std::iter::once_with(move || {
            if payment.stage != CostStage::ChosenCostsMade
                && payment
                    .receipt
                    .contributions()
                    .iter()
                    .any(|paid| matches!(paid.how, How::Sacrificed | How::Discarded))
            {
                self.graveyard_arrivals(player, payment)
            } else {
                Vec::new()
            }
        })
        .flatten();
        present
            .chain(arriving)
            .filter(self.graveyard_exile_filter(source, excluded, predicate))
    }

    /// Cards available for delve or forage, in graveyard order (CR 111.8).
    /// A priority probe excludes the spell itself before it moves to the stack
    /// (CR 601.2a). A pending payment also excludes cards already reserved for
    /// exile (CR 601.2h).
    pub(crate) fn graveyard_payers(
        &self,
        player: PlayerId,
        spell: ObjectId,
    ) -> impl Iterator<Item = ObjectId> + '_ {
        let reserved = self
            .paying()
            .filter(|(_, payment, _)| payment.operation.spell() == Some(spell))
            .map(|(_, payment, _)| &payment.receipt);
        self.state
            .zone_cards(ZoneType::Graveyard, player)
            .map(|card| self.state.object_of(card))
            .filter(move |object| {
                *object != spell
                    && !reserved
                        .is_some_and(|receipt| reserved_exiles(receipt).any(|paid| paid == *object))
            })
    }

    pub(crate) fn graveyard_payers_excluding<'a>(
        &'a self,
        player: PlayerId,
        spell: ObjectId,
        reserved: &'a [ObjectId],
    ) -> impl Iterator<Item = ObjectId> + 'a {
        self.state
            .zone_cards(ZoneType::Graveyard, player)
            .map(|card| self.state.object_of(card))
            .filter(move |object| *object != spell && !reserved.contains(object))
    }

    /// The cards `player` may discard, excluding a card the operation
    /// already commits to casting or discarding.
    pub(crate) fn discard_candidates(
        &self,
        player: PlayerId,
        excluded: Option<ObjectId>,
    ) -> impl Iterator<Item = ObjectId> + '_ {
        self.state
            .zone_cards(ZoneType::Hand, player)
            .map(|card| self.state.object_of(card))
            .filter(move |object| Some(*object) != excluded)
    }

    fn activation_discard_candidates<'a>(
        &'a self,
        player: PlayerId,
        source: ActivationSource,
        discards_source: bool,
        filter: &'a CardPredicate,
    ) -> impl Iterator<Item = ObjectId> + 'a {
        let (object, excluded) = match source {
            ActivationSource::Card(card) => {
                let object = self.state.object_of(card);
                (Some(object), discards_source.then_some(object))
            }
            ActivationSource::Permanent(id) => (self.permanent_object(id), None),
        };
        self.discard_candidates(player, excluded)
            .filter(move |candidate| {
                self.object_matches_predicate(*candidate, filter, Asker::if_present(object))
            })
    }

    /// The current discard component's legal choices, in hand order.
    pub(super) fn announced_discard_candidates(
        &self,
        player: PlayerId,
        payment: &Payment,
    ) -> Vec<ObjectId> {
        let chosen: Vec<_> = payment.reserved_hand_cards().collect();
        let mut cards = match &payment.operation {
            Operation::Spell { object, cast, .. } => {
                let asker = Asker::PendingSpell(cast.spell(&self.state[*object]));
                let mut slots = payment.owed.iter().flat_map(|part| {
                    let (mut cards, count) = self
                        .hand_cost_candidates(player, *object, Some(*object), asker, part)
                        .unwrap_or_default();
                    cards.retain(|card| !chosen.contains(card));
                    std::iter::repeat_n(cards, count)
                });
                let Some(mut candidates) = slots.next() else {
                    return Vec::new();
                };
                let later: Vec<_> = slots.collect();
                if !later.is_empty() {
                    candidates.retain(|&card| every_slot_fills(&later, |id| id != card));
                }
                candidates
            }
            Operation::Activation {
                source, ability, ..
            } => {
                let any = CardPredicate::default();
                let filter = match &payment.owed[0] {
                    CostComponent::DiscardMatching(predicate) => predicate.as_ref(),
                    _ => &any,
                };
                self.activation_discard_candidates(
                    player,
                    *source,
                    ability.discards_source(),
                    filter,
                )
                .filter(|object| !chosen.contains(object))
                .collect()
            }
        };
        self.retain_payable_hand_choices(player, payment, &mut cards);
        cards
    }

    fn removable_counters<'a>(
        &'a self,
        object: ObjectId,
        kind: Option<CounterKind>,
        receipt: &'a PaymentReceipt,
    ) -> impl Iterator<Item = (CounterKind, i32)> + 'a {
        self.state
            .permanent_of(object)
            .and_then(|id| self.state.permanents[id].as_ref())
            .into_iter()
            .flat_map(|permanent| permanent.counters.iter())
            .filter(move |(present, _)| kind.is_none_or(|kind| kind == *present))
            .filter_map(move |(kind, count)| {
                let free = count - receipt.removed_counters(object, kind);
                (free > 0).then_some((kind, free))
            })
    }

    pub(crate) fn removable_kinds<'a>(
        &'a self,
        object: ObjectId,
        kind: Option<CounterKind>,
        receipt: &'a PaymentReceipt,
    ) -> impl Iterator<Item = CounterKind> + 'a {
        self.removable_counters(object, kind, receipt)
            .map(|(kind, _)| kind)
    }

    /// Check that all remaining counter costs can use distinct counters.
    fn counter_costs_payable(
        &self,
        parts: &[impl Borrow<CostComponent>],
        frame: &Frame,
        receipt: &PaymentReceipt,
        picked: Option<(ObjectId, CounterKind)>,
    ) -> bool {
        let demands: SmallVec<[_; 2]> = parts
            .iter()
            .filter_map(|part| match part.borrow() {
                CostComponent::RemoveCounters {
                    from,
                    kind,
                    remaining,
                    ..
                } => Some((from, *kind, usize::from(*remaining))),
                _ => None,
            })
            .collect();
        let total: usize = demands.iter().map(|(_, _, count)| count).sum();
        let source = frame.source_ref();
        let available = |object, kind| {
            self.removable_counters(object, kind, receipt)
                .filter_map(move |(kind, count)| {
                    let fixed: i32 = if Some(object) == source {
                        parts
                            .iter()
                            .filter_map(|part| match part.borrow() {
                                CostComponent::RemoveSourceCounters(owed, amount)
                                    if *owed == kind =>
                                {
                                    Some(*amount)
                                }
                                _ => None,
                            })
                            .sum()
                    } else {
                        0
                    };
                    let free = count - fixed;
                    if picked == Some((object, kind)) && free <= 0 {
                        return None;
                    }
                    Some((
                        kind,
                        (free - i32::from(picked == Some((object, kind)))).max(0) as usize,
                    ))
                })
        };
        if let Some((object, kind)) = picked {
            if available(object, Some(kind)).next().is_none() {
                return false;
            }
        }
        let mut slots = Vec::new();
        for (index, (from, kind, count)) in demands.iter().enumerate() {
            let count = count - usize::from(index == 0 && picked.is_some());
            if count == 0 {
                continue;
            }
            let objects = self.select(from, frame);
            if demands.len() == 1 {
                return objects
                    .into_iter()
                    .flat_map(|object| available(object, *kind))
                    .map(|(_, free)| free)
                    .sum::<usize>()
                    >= count;
            }
            let candidates: Vec<_> = objects
                .into_iter()
                .flat_map(|object| {
                    available(object, *kind).flat_map(move |(kind, free)| {
                        (0..free.min(total)).map(move |unit| (object, kind, unit))
                    })
                })
                .collect();
            if candidates.len() < count {
                return false;
            }
            slots.extend(std::iter::repeat_n(candidates, count));
        }
        every_slot_fills(&slots, |_| true)
    }

    fn counter_choices(
        &self,
        parts: &[CostComponent],
        frame: &Frame,
        receipt: &PaymentReceipt,
        object: ObjectId,
    ) -> Vec<CounterKind> {
        let Some(CostComponent::RemoveCounters { kind, .. }) = parts.first() else {
            return Vec::new();
        };
        let kinds = self.removable_kinds(object, *kind, receipt);
        if !parts[1..].iter().any(|part| {
            matches!(
                part,
                CostComponent::RemoveCounters { .. } | CostComponent::RemoveSourceCounters(..)
            )
        }) {
            return kinds.collect();
        }
        kinds
            .filter(|&kind| self.counter_costs_payable(parts, frame, receipt, Some((object, kind))))
            .collect()
    }

    pub(crate) fn announced_counter_choices(
        &self,
        player: PlayerId,
        payment: &Payment,
        object: ObjectId,
    ) -> Vec<CounterKind> {
        let source = self.payment_source_object(&payment.operation);
        self.counter_choices(
            &payment.owed,
            &self.cost_frame(player, source),
            &payment.receipt,
            object,
        )
    }

    pub(crate) fn resolution_counter_choices(
        &self,
        payment: &PaymentProgress,
        resolving: &Frame,
        object: ObjectId,
    ) -> Vec<CounterKind> {
        let (_, frame) = self.resolution_payment_frame(payment, resolving);
        self.counter_choices(&payment.owed, &frame, &payment.receipt, object)
    }

    /// Record one legal counter choice and report whether the component is finished.
    pub(super) fn reserve_cost_counter(
        component: &mut CostComponent,
        receipt: &mut PaymentReceipt,
        object: ObjectId,
        kind: CounterKind,
    ) -> bool {
        let CostComponent::RemoveCounters {
            remaining,
            choosing_from,
            ..
        } = component
        else {
            unreachable!("counter choice requires a counter cost");
        };
        *choosing_from = None;
        receipt.contribute(object, How::CounterRemoved(kind), Toward::Printed);
        *remaining -= 1;
        *remaining == 0
    }

    /// Name the kind of counter to reserve from the object just chosen.
    pub(crate) fn remove_counter_kind_action(
        &mut self,
        player: PlayerId,
        mode: usize,
    ) -> Result<(), AgentError> {
        let mut payment = self.pending_payment(player)?.clone();
        let Some(CostComponent::RemoveCounters {
            choosing_from: Some(object),
            ..
        }) = payment.owed.first()
        else {
            return Err(AgentError("no counter kind is being chosen".into()));
        };
        let object = *object;
        let kind = self
            .announced_counter_choices(player, &payment, object)
            .into_iter()
            .find(|kind| *kind as usize == mode)
            .ok_or_else(|| AgentError("that counter cannot pay this cost".into()))?;
        self.pending_choice = None;
        if Self::reserve_cost_counter(&mut payment.owed[0], &mut payment.receipt, object, kind) {
            payment.owed.remove(0);
        }
        self.advance_payment(player, payment)
    }

    /// Price a cast with the supplied targets, or with none for a preview.
    pub(crate) fn spell_cost_components(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: &CastChoices,
        targets: &[Target],
    ) -> Vec<CostComponent> {
        let (mut after_mana, mut owed): (Vec<_>, Vec<_>) = self
            .spell_extra_costs(object, cast, Some(targets))
            .into_iter()
            .filter(|component| !matches!(component, CostComponent::Mana { .. }))
            .partition(|component| {
                component.chosen_after_mana()
                    || matches!(
                        component,
                        CostComponent::Life(_)
                            | CostComponent::RemovePlayerCounters(..)
                            | CostComponent::OpponentGainsLife(_)
                    )
            });
        let cost = self
            .effective_spell_cost(player, object, cast, Some(targets))
            .unwrap_or_default();
        let taxed = self.effective_spell_life_cost(player, object, cast, Some(targets));
        if taxed > 0 {
            after_mana.push(CostComponent::Life(taxed));
        }
        let help = self
            .spell_help_source(object, cast, &cost)
            .live(self, player);
        owed.push(CostComponent::Mana { cost, help });
        after_mana.sort_by_key(|part| !part.chosen_after_mana());
        owed.extend(after_mana);
        owed
    }

    /// The parts of `operation`'s total cost its payer chooses how to pay,
    /// in the order they are paid, ending with its mana. The total is fixed
    /// here, once announcement is over (CR 601.2f, 602.2b).
    pub(crate) fn cost_components(
        &self,
        player: PlayerId,
        operation: &Operation<impl Borrow<EffectiveActivation>>,
    ) -> Result<Vec<CostComponent>, AgentError> {
        match operation {
            Operation::Spell { object, cast, .. } => {
                let spell = self.announced_spell(*object)?;
                Ok(self.spell_cost_components(player, *object, cast, &spell.answers.chosen))
            }
            Operation::Activation {
                source,
                ability,
                x,
                answers,
                ..
            } => {
                let targets = &answers.chosen;
                let source_object = self.payment_source_object(operation);
                let mut owed = Vec::new();
                let ability = ability.borrow();
                if let Some((power, toward)) = ability.tap_power().filter(|(power, _)| *power > 0) {
                    owed.push(CostComponent::TapPower {
                        power: i64::from(power),
                        toward,
                        selected: Vec::new(),
                    });
                }
                for cost in &ability.costs {
                    if let PaymentCost::ExileTotalManaValue {
                        predicate,
                        another,
                        total,
                    } = cost
                    {
                        owed.push(CostComponent::ExileTotalManaValue {
                            predicate: Box::new(predicate.clone()),
                            another: *another,
                            owed: *total,
                        });
                    }
                }
                if let Some((cost, toward)) = ability.chosen_tap() {
                    owed.push(CostComponent::Tap(cost, toward));
                }
                owed.extend(ability.costs.iter().filter_map(|cost| match cost {
                    PaymentCost::Discard => Some(CostComponent::Discard),
                    PaymentCost::DiscardMatching(predicate) => {
                        Some(CostComponent::DiscardMatching(predicate.clone()))
                    }
                    _ => None,
                }));
                if let Some(cost) = ability.sacrifice() {
                    owed.push(CostComponent::Sacrifice(cost.clone(), Toward::Printed));
                }
                let mut cost = if ability.mana_cost.x == 0 {
                    ability.mana_cost.clone()
                } else {
                    let x =
                        u8::try_from(*x).map_err(|_| AgentError("illegal value of X".into()))?;
                    ability.mana_cost.with_x(x)
                };
                let mut after_mana = Vec::new();
                for component in ability
                    .costs
                    .iter()
                    .filter(|cost| !ActivatedAbilityDefinition::pays_at_named_step(cost))
                    .flat_map(|cost| {
                        if ability.ninjutsu {
                            CostComponent::resolving_toward(cost, Toward::Ninjutsu)
                        } else {
                            CostComponent::resolving(cost)
                        }
                    })
                {
                    match component {
                        CostComponent::Mana { cost: extra, .. } => cost = cost.plus(&extra),
                        CostComponent::RemovePlayerCounters(..)
                        | CostComponent::RevealChosen
                        | CostComponent::DiscardHand => after_mana.push(component),
                        component if component.chosen_after_mana() => after_mana.push(component),
                        // CR 601.2f, 702.6a: an alternative that pays mana is
                        // priced like the ability's own mana cost.
                        CostComponent::AnyOf(mut branches) => {
                            for part in branches.iter_mut().flatten() {
                                if let CostComponent::Mana { cost, .. } = part {
                                    *cost = self.price_activation_branch(
                                        player,
                                        source_object,
                                        ability,
                                        targets.iter().copied(),
                                        cost.clone(),
                                    );
                                }
                            }
                            owed.push(CostComponent::AnyOf(branches));
                        }
                        component => owed.push(component),
                    }
                }
                let cost = self.price_activation_targets(
                    player,
                    source_object,
                    ability,
                    targets.iter().copied(),
                    cost,
                );
                let help = Help {
                    waterbend: if ability.waterbend {
                        cost.generic_requirement()
                    } else {
                        0
                    },
                    tap_creatures: ability.tap_creatures_for_mana,
                    ..Default::default()
                };
                owed.push(CostComponent::Mana { cost, help });
                after_mana.sort_by_key(|part| !part.chosen_after_mana());
                owed.extend(after_mana);
                if let Some(loyalty) = ability.loyalty_cost() {
                    owed.push(CostComponent::Loyalty(
                        loyalty.counter_change(*x)
                            + self.loyalty_cost_adjustment(player, *source, ability),
                    ));
                }
                let separate = |(kind, _): &(CounterKind, u16)| {
                    *kind != CounterKind::Loyalty || ability.loyalty_cost().is_none()
                };
                for (kind, count) in ability.remove_source_counters().filter(separate) {
                    owed.push(CostComponent::RemoveSourceCounters(kind, i32::from(count)));
                }
                if let Some((kind, count)) = ability.add_counters().filter(separate) {
                    owed.push(CostComponent::AddCounters(kind, count));
                }
                if ability.life_cost() > 0 {
                    owed.push(CostComponent::Life(ability.life_cost()));
                }
                for how in ability.grantor_costs() {
                    let grant = ability
                        .acquired
                        .and_then(|grant| grant.attachment)
                        .ok_or_else(|| AgentError("missing grantor for activation cost".into()))?;
                    owed.push(CostComponent::Grantor(grant.grantor, how));
                }
                if ability.taps_source() {
                    owed.push(CostComponent::Source(How::Tapped));
                }
                // The source's own costs last, in one fixed order.
                for how in [
                    How::Exerted,
                    How::Sacrificed,
                    How::Exiled,
                    How::Returned,
                    How::Discarded,
                    How::LibraryBottom,
                ] {
                    if ability.pays_with(&ObjectSelector::This, how) {
                        owed.push(CostComponent::Source(how));
                    }
                }
                // "Pay {0} rather than pay the equip cost" (CR 118.9) is
                // the payer's first choice; either branch keeps the mana
                // step the payment completes through.
                if let Some(alternative) =
                    self.activation_alternative_cost(player, source_object, ability)
                {
                    owed = vec![
                        CostComponent::AnyOf(vec![owed, vec![CostComponent::mana(alternative)]]),
                        CostComponent::mana(ManaCost::default()),
                    ];
                }
                Ok(owed)
            }
        }
    }

    /// Announcement is over: fix the operation's cost and start paying it.
    pub(super) fn begin_payment(
        &mut self,
        player: PlayerId,
        operation: Operation,
    ) -> Result<(), AgentError> {
        self.begin_payment_pinning(player, operation, None)
    }

    /// Choose `object` to unattach from the source as the cost (CR 701.3d).
    /// It stays attached until `complete_announced_payment` pays it (CR
    /// 601.2h), so mana abilities it grants remain usable in CR 601.2g.
    fn unattach_as_cost(&mut self, object: ObjectId, receipt: &mut PaymentReceipt) {
        receipt.contribute(object, How::Unattached, Toward::Printed);
    }

    /// `begin_payment` for an activation whose Equipment to unattach was
    /// announced before targets (CR 601.2c-d, 602.2b): that cost is paid
    /// from the announcement, not asked for again.
    pub(super) fn begin_payment_pinning(
        &mut self,
        player: PlayerId,
        operation: Operation,
        unattached: Option<ObjectId>,
    ) -> Result<(), AgentError> {
        let mut owed = self.cost_components(player, &operation)?;
        let mut receipt = PaymentReceipt::default();
        if let Some(object) = unattached {
            let slot = owed
                .iter()
                .position(|component| matches!(component, CostComponent::Unattach(_)))
                .ok_or_else(|| AgentError("no unattach cost to pay".into()))?;
            owed.remove(slot);
            self.unattach_as_cost(object, &mut receipt);
        }
        // CR 702.180b: the creature chosen at announcement taps with the
        // other chosen costs, and is reserved from mana abilities until then.
        // CR 702.119a: the permanent chosen to emerge is sacrificed instead.
        if let Operation::Spell { cast, .. } = &operation {
            if let Some(creature) = cast.harmonize.creature() {
                receipt.contribute(creature, How::Tapped, Toward::Harmonize);
            }
            if let Some(permanent) = cast.emerge {
                receipt.contribute(permanent, How::Sacrificed, Toward::Emerge);
            }
        }
        self.advance_payment(
            player,
            Payment {
                operation,
                owed,
                receipt,
                stage: CostStage::default(),
                evidence_batches: Vec::new(),
            },
        )
    }

    /// Offer the next owed component. The payment is over once its mana
    /// step owes no mana, whatever else could still be tapped: surplus or
    /// unusable mana stays in the pool for the priority that follows. While
    /// mana is owed and no source, mana-ability or help choice remains, pay
    /// it from the pool and finish. A waterbend cost always offers its taps
    /// beside paying with mana, until a plain one (no convoke, improvise or
    /// delve) owes no more waterbend: then, unless the player floats extra
    /// mana by hand, it pays the rest when it can. A remaining colored cost
    /// that needs a mana ability, such as sacrificing Treasure, stays open.
    pub(crate) fn advance_payment(
        &mut self,
        player: PlayerId,
        mut payment: Payment,
    ) -> Result<(), AgentError> {
        self.clear_staged_announced_actions();
        // The one router after the mana: with it spent, graveyard exiles are
        // chosen next, now that mana abilities are done (CR 601.2g), so they
        // can take cards a mana ability put there (CR 601.2h), and web-slinging
        // returns a creature the mana tapped; with nothing
        // left to choose, the payment completes.
        if !payment.owes_mana()
            && !payment
                .owed
                .first()
                .is_some_and(CostComponent::chosen_after_mana)
        {
            self.pending_choice = None;
            return self.complete_announced_payment(player, payment);
        }
        if let CostComponent::TapPower {
            power,
            ref selected,
            ..
        } = payment.owed[0]
        {
            if power <= 0
                && self
                    .crew_candidates(player, &payment, power, selected, None)
                    .is_empty()
            {
                self.finish_tap_power(player, &mut payment);
            }
        }
        // Publish a snapshot for observations and replay. Payment decisions
        // always consult the current board, even inside a mana ability.
        let live = self.payment_help(player, &payment);
        if let Some(CostComponent::Mana { help, .. }) = payment
            .owed
            .iter_mut()
            .find(|c| matches!(c, CostComponent::Mana { .. }))
        {
            *help = live;
        }
        let paying = payment.paying_mana();
        let awaiting = paying && self.awaiting_return_needs_tap(player, &payment);
        let paid = paying && payment.mana().0.mana_value == 0 && !awaiting;
        let chooses = !paying || payment.waterbends();
        let waterbent = paying
            && !awaiting
            && payment.waterbends()
            && !self.offers_life_for_mana(player, payment.mana().0)
            && !live.keyworded()
            && payment.mana().1 == 0
            && !self.offers_extra_payment_taps(player)
            && self.can_pay_mana_cost(player, payment.mana().0);
        self.pending_choice = Some(PendingChoice::Pay {
            player,
            payment: Box::new(payment),
        });
        if paid || waterbent {
            return self.finish_mana_payment(player);
        }
        if !chooses {
            let actions = self.compute_announced_mana_actions(
                player,
                self.pending_payment(player)?,
                Some(&self.state.help_taps),
            );
            if matches!(actions.as_slice(), [Action::PayCost { .. }]) {
                return self.finish_mana_payment(player);
            }
            self.stage_announced_mana_actions(player, actions);
        }
        Ok(())
    }

    /// The payment in progress and the component being paid.
    pub(crate) fn paying(&self) -> Option<(PlayerId, &Payment, &CostComponent)> {
        match &self.pending_choice {
            Some(PendingChoice::Pay { player, payment }) => {
                Some((*player, payment, &payment.owed[0]))
            }
            _ => None,
        }
    }

    /// A mana ability can exile a permanent while the enclosing craft
    /// payment is suspended (CR 702.167a, 605.3a).
    pub(super) fn activating_craft_player(&self) -> Option<PlayerId> {
        if let Some((player, payment, _)) = self.paying() {
            if payment.is_craft() {
                return Some(player);
            }
        }
        self.state.suspended_decision.as_ref()?.decisions().rev().find_map(|decision| {
            let Decision::ManaSpend { player, completion, .. } = decision else {
                return None;
            };
            matches!(completion.as_ref(), SpendCompletion::Announced(payment) if payment.is_craft())
                .then_some(*player)
        })
    }

    /// Objects chosen and resources paid toward the innermost pending cost.
    /// While a decision is suspended it is the receipt of the innermost
    /// payment in that decision's caller chain; a spend choice adds the
    /// units it has already spent. Otherwise it is the announced payment's.
    /// The boolean reports whether chosen costs still await commitment.
    pub(crate) fn pending_receipt(&self) -> Option<(PaymentReceipt, bool)> {
        fn receipt_of(caller: ResolutionRef<'_>) -> Option<(PaymentReceipt, bool)> {
            let ResolutionRef::Decision(decision) = caller else {
                return None;
            };
            match decision {
                Decision::Payment(PaymentProgress { receipt, .. })
                | Decision::Behold(PaymentProgress { receipt, .. }) => {
                    Some((receipt.clone(), true))
                }
                Decision::ManaUpfront { activation, .. } => Some((activation.chosen.clone(), true)),
                Decision::ManaSpend {
                    completion, spent, ..
                } => {
                    let (mut receipt, pending) = match completion.as_ref() {
                        SpendCompletion::Announced(payment) => (
                            payment.receipt.clone(),
                            payment.stage != CostStage::ChosenCostsMade,
                        ),
                        SpendCompletion::Resolution(payment) => (payment.receipt.clone(), true),
                        SpendCompletion::Upfront(upfront) => match upfront.as_ref() {
                            Decision::ManaUpfront { activation, .. } => {
                                (activation.chosen.clone(), true)
                            }
                            _ => return None,
                        },
                        SpendCompletion::Foretell(_)
                        | SpendCompletion::Suspend(_)
                        | SpendCompletion::Plot(_) => return None,
                    };
                    receipt.record_mana(spent.mana().iter().cloned());
                    Some((receipt, pending))
                }
                _ => None,
            }
        }
        self.state
            .suspended_decision
            .as_ref()
            .and_then(|suspended| {
                suspended
                    .continuation()
                    .into_iter()
                    .rev()
                    .find_map(receipt_of)
            })
            .or_else(|| match &self.pending_choice {
                Some(PendingChoice::Pay { payment, .. }) => Some((
                    payment.receipt.clone(),
                    payment.stage != CostStage::ChosenCostsMade,
                )),
                _ => None,
            })
    }

    pub(crate) fn pending_payment(&self, player: PlayerId) -> Result<&Payment, AgentError> {
        match self.paying() {
            Some((payer, payment, _)) if payer == player => Ok(payment),
            Some(_) => Err(AgentError("wrong payer".into())),
            None => Err(AgentError("no cost payment is pending".into())),
        }
    }

    /// The untapped permanents `player` controls matching a tap cost, other
    /// than `source` when the cost says "another". Every tap-cost reader
    /// shares this filter.
    pub(crate) fn tap_cost_candidates<'a>(
        &'a self,
        player: PlayerId,
        cost: &'a TapCost,
        asker: Asker<'a>,
        source: Option<PermanentId>,
    ) -> impl Iterator<Item = PermanentId> + 'a {
        let excluded = source.filter(|_| cost.another);
        self.iter_battlefield_permanents(player).filter(move |&id| {
            Some(id) != excluded
                && self.state.permanents[id]
                    .as_ref()
                    .is_some_and(|permanent| !permanent.tapped)
                && self.permanent_matches_predicate(id, &cost.predicate, asker)
        })
    }

    fn tap_cost_objects<'a>(
        &'a self,
        player: PlayerId,
        source: Option<ObjectId>,
        cost: &'a TapCost,
        frame: &'a Frame,
    ) -> impl Iterator<Item = ObjectId> + 'a {
        self.tap_cost_candidates(
            player,
            cost,
            Asker::Frame(frame),
            source.and_then(|object| self.state.permanent_of(object)),
        )
        .filter_map(|id| self.permanent_object(id))
    }

    /// The untapped permanents `player` controls that can pay a `Tap`
    /// component of `operation`. Station taps another creature than its
    /// source, whatever its power.
    pub(crate) fn tap_component_candidates<A>(
        &self,
        player: PlayerId,
        operation: &Operation<A>,
        cost: &TapCost,
        toward: Toward,
    ) -> Vec<PermanentId> {
        self.tap_component_candidate_iter(player, operation, cost, toward)
            .collect()
    }

    pub(crate) fn tap_component_candidate_iter<'a, A>(
        &'a self,
        player: PlayerId,
        operation: &Operation<A>,
        cost: &'a TapCost,
        toward: Toward,
    ) -> impl Iterator<Item = PermanentId> + 'a {
        let asker = Asker::if_present(self.payment_source_object(operation));
        let excluded_source = excluded_tap_source(operation, cost, toward);
        self.tap_cost_candidates(player, cost, asker, None)
            .filter(move |id| Some(*id) != excluded_source)
    }

    /// Whether `id` is one of `tap_component_candidate_iter`'s candidates,
    /// read from its own record.
    pub(crate) fn tap_component_accepts<A>(
        &self,
        player: PlayerId,
        operation: &Operation<A>,
        cost: &TapCost,
        toward: Toward,
        id: PermanentId,
    ) -> bool {
        let accepts = Some(id) != excluded_tap_source(operation, cost, toward)
            && self.state.permanents[id]
                .as_ref()
                .is_some_and(|permanent| permanent.controller == player && !permanent.tapped)
            && !self.is_phased_out(id)
            && self.permanent_matches_predicate(
                id,
                &cost.predicate,
                Asker::if_present(self.payment_source_object(operation)),
            );
        debug_assert_eq!(
            accepts,
            self.tap_component_candidate_iter(player, operation, cost, toward)
                .any(|candidate| candidate == id),
            "a chosen tap differs from the candidate scan"
        );
        accepts
    }

    /// Discard `objects` for a resolving payment, then return to `caller`.
    pub(crate) fn pay_resolution_discard(
        &mut self,
        player: PlayerId,
        objects: impl IntoIterator<Item = ObjectId>,
        caller: Box<SuspendedResolution>,
    ) -> Result<(), AgentError> {
        let mut frame = caller.execution;
        frame.push(
            Frame {
                batch: Some(self.discard_batch(
                    EventBinding::ThisWay,
                    DiscardCause::effect(&frame),
                    objects,
                )),
                ..Frame::new(player, Vec::new())
            },
            ReturnAction::DiscardDuringResolution(Box::new(caller.decision)),
        );
        self.run_execution(frame)
    }

    /// Pay the component being paid with `object`. Crew and saddle reserve
    /// their taps as a set. A discard, sacrifice or graveyard exile is
    /// chosen now and made once mana abilities are done (`CostStage`).
    pub(crate) fn pay_with_object(
        &mut self,
        player: PlayerId,
        object: ObjectId,
    ) -> Result<(), AgentError> {
        let payment = self.pending_payment(player)?;
        if let CostComponent::ExileFromGraveyard {
            predicate,
            remaining,
        } = &payment.owed[0]
        {
            // Execution needs membership and enough matches to finish, in any order.
            let mut found = false;
            let valid = self
                .pending_graveyard_matches(player, payment, predicate)
                .enumerate()
                .any(|(i, candidate)| {
                    found |= candidate == object;
                    found && i + 1 >= usize::from(*remaining)
                });
            if !valid {
                return Err(AgentError(
                    "not a graveyard card this cost can exile".into(),
                ));
            }
            let Some(PendingChoice::Pay { payment, .. }) = self.pending_choice.take() else {
                return Err(AgentError("no cost payment is pending".into()));
            };
            return self.choose_graveyard_exile(player, *payment, object);
        }
        let mut payment = payment.clone();
        let permanent = self.state.permanent_of(object);
        let reserve_exile = |payment: &mut Payment, toward| {
            if !self
                .graveyard_exile_objects(player, payment)
                .contains(&object)
            {
                return Err(AgentError(
                    "not a graveyard card this cost can exile".into(),
                ));
            }
            payment.receipt.contribute(object, How::Exiled, toward);
            Ok(())
        };
        match payment.owed[0].clone() {
            CostComponent::TapPower {
                power,
                toward,
                mut selected,
            } => {
                let contribution = permanent
                    .and_then(|id| {
                        self.crew_candidates(player, &payment, power, &selected, Some(id))
                            .pop()
                            .map(|(_, power)| power)
                    })
                    .ok_or_else(|| AgentError("creature cannot pay this tap cost".into()))?;
                selected.push(object);
                payment.owed[0] = CostComponent::TapPower {
                    power: power - contribution,
                    toward,
                    selected,
                };
            }
            CostComponent::ExileTotalManaValue {
                predicate,
                another,
                owed,
            } => {
                if !self
                    .exile_total_choices(player, &payment, Some(object))
                    .contains(&object)
                {
                    return Err(AgentError("permanent cannot pay this exile cost".into()));
                }
                payment
                    .receipt
                    .contribute(object, How::Exiled, Toward::Printed);
                payment.owed[0] = CostComponent::ExileTotalManaValue {
                    predicate,
                    another,
                    owed: owed - self.object_mana_value(object),
                };
            }
            CostComponent::SacrificePower { .. } => {
                return Err(AgentError(
                    "a power sacrifice is paid only while resolving".into(),
                ));
            }
            CostComponent::Tap(cost, toward) => {
                let tapped = permanent
                    .filter(|&id| {
                        self.tap_component_accepts(player, &payment.operation, &cost, toward, id)
                    })
                    .ok_or_else(|| {
                        AgentError("tap cost must be an untapped permanent you control".into())
                    })?;
                if !self.activation_payment_possible(player, &payment, Some(tapped)) {
                    return Err(AgentError(
                        "tap cost selection cannot complete the activation".into(),
                    ));
                }
                payment.receipt.contribute(object, How::Tapped, toward);
                if cost.count > 1 {
                    payment.owed[0] = CostComponent::Tap(
                        TapCost {
                            count: cost.count - 1,
                            ..cost
                        },
                        toward,
                    );
                } else {
                    payment.owed.remove(0);
                }
            }
            CostComponent::Discard | CostComponent::DiscardMatching(_) => {
                if !self
                    .announced_discard_candidates(player, &payment)
                    .contains(&object)
                {
                    return Err(AgentError("card does not satisfy the discard cost".into()));
                }
                // Discarded with the other chosen costs once mana
                // abilities are done (CR 601.2g-h).
                payment
                    .receipt
                    .contribute(object, How::Discarded, Toward::Printed);
                payment.owed.remove(0);
            }
            component @ (CostComponent::Sacrifice(..)
            | CostComponent::ReturnToHand(..)
            | CostComponent::Exile { .. }
            | CostComponent::Behold { .. }
            | CostComponent::Blight(_)
            | CostComponent::Choose(_)
            | CostComponent::Unattach(_)
            | CostComponent::Reveal(_)) => {
                let payable = match &component {
                    CostComponent::Sacrifice(cost, toward)
                    | CostComponent::ReturnToHand(cost, toward) => permanent.is_some_and(|id| {
                        let how = component.object_cost_how();
                        self.sacrifice_payment_choices(
                            player,
                            &payment,
                            how,
                            cost,
                            *toward,
                            Some(id),
                        )
                        .next()
                        .is_some()
                    }),
                    CostComponent::Exile { what, .. } => !self
                        .exile_payment_choices(player, &payment, what, Some(object))
                        .is_empty(),
                    _ => self
                        .announced_cost_objects(player, &payment, &component)
                        .contains(&object),
                };
                if !payable {
                    return Err(AgentError("object cannot pay this cost".into()));
                }
                self.pending_choice = None;
                // CR 702.190b: the returned attacker's defender is the one
                // the sneak spell enters attacking; it leaves combat on return.
                let source = self.payment_source_object(&payment.operation);
                if let Some(spell) = source.filter(|_| {
                    matches!(
                        component,
                        CostComponent::ReturnToHand(_, Toward::Alternative)
                    ) && self.returns_unblocked_attacker(&component, source)
                }) {
                    let defender = self
                        .state
                        .permanent_of(object)
                        .and_then(|id| self.state.combat.as_ref()?.defender(id));
                    self.announced_spell_mut(spell)?.sneak_defender = defender;
                }
                if matches!(component, CostComponent::ReturnToHand(_, Toward::Ninjutsu)) {
                    // CR 702.49a: the ability puts its source onto the
                    // battlefield attacking the returned creature's defender.
                    let defender = self
                        .state
                        .permanent_of(object)
                        .and_then(|id| self.state.combat.as_ref()?.defender(id));
                    payment.receipt.attack_target_returned(defender);
                }
                // Like a sacrifice, a permanent chosen for exile leaves only
                // once mana abilities are done, so it may tap for this cost
                // first (CR 601.2g-h).
                if let (CostComponent::Exile { what, linked }, Some(_)) = (&component, permanent) {
                    let toward = if !matches!(what, ObjectSelector::This) && payment.is_craft() {
                        Toward::Craft
                    } else {
                        exile_toward(*linked)
                    };
                    payment.receipt.contribute(object, How::Exiled, toward);
                    payment.owed.remove(0);
                } else if self.pay_cost_object(
                    player,
                    &mut payment.owed[0],
                    &mut payment.receipt,
                    object,
                ) {
                    payment.owed.remove(0);
                }
            }
            CostComponent::ExileFromHand {
                remaining, toward, ..
            } => {
                if !self
                    .exile_payment_objects(player, &payment)
                    .contains(&object)
                {
                    return Err(AgentError("not a card this cost can exile".into()));
                }
                payment.receipt.contribute(
                    object,
                    How::Exiled,
                    if toward == Toward::Printed {
                        Toward::HandExile
                    } else {
                        toward
                    },
                );
                if remaining == 1 {
                    payment.owed.remove(0);
                } else if let CostComponent::ExileFromHand { remaining, .. } = &mut payment.owed[0]
                {
                    *remaining -= 1;
                }
            }
            CostComponent::Forage { .. } => {
                if !self.forage_objects(player, &payment).contains(&object) {
                    return Err(AgentError(
                        "not a Food or graveyard card to forage with".into(),
                    ));
                }
                // A permanent already chosen for sacrifice can arrive in the graveyard.
                if permanent.is_none()
                    || self.graveyard_arrivals(player, &payment).contains(&object)
                {
                    return self.choose_graveyard_exile(player, payment, object);
                }
                if self.pay_cost_object(player, &mut payment.owed[0], &mut payment.receipt, object)
                {
                    payment.owed.remove(0);
                }
            }
            CostComponent::ExileFromGraveyard { .. } => unreachable!("handled before cloning"),
            CostComponent::ExileFromGraveyardSymbols {
                predicate,
                color,
                min_symbols,
                symbols,
            } => {
                reserve_exile(&mut payment, Toward::GraveyardExile)?;
                let gained =
                    u16::try_from(self.graveyard_symbols(object, color)).unwrap_or(u16::MAX);
                payment.owed[0] = CostComponent::ExileFromGraveyardSymbols {
                    predicate,
                    color,
                    min_symbols,
                    symbols: symbols.saturating_add(gained),
                };
            }
            CostComponent::ExileFromGraveyardCardTypes {
                predicate,
                min_types,
                mut types,
            } => {
                reserve_exile(&mut payment, Toward::GraveyardExile)?;
                types.extend(self.state[object].types.types);
                payment.owed[0] = CostComponent::ExileFromGraveyardCardTypes {
                    predicate,
                    min_types,
                    types,
                };
            }
            CostComponent::Craft {
                predicate,
                min,
                slots,
                chosen,
            } => {
                reserve_exile(&mut payment, Toward::Craft)?;
                payment.owed[0] = CostComponent::Craft {
                    predicate,
                    min,
                    slots,
                    chosen: chosen.saturating_add(1),
                };
            }
            CostComponent::CollectEvidence {
                min_value,
                value,
                linked,
            } => {
                reserve_exile(&mut payment, evidence_toward(linked))?;
                let gained = u16::from(self.object_mana_value(object));
                payment.owed[0] = CostComponent::CollectEvidence {
                    min_value,
                    value: value.saturating_add(gained),
                    linked,
                };
            }
            component @ CostComponent::RemoveCounters {
                choosing_from: None,
                ..
            } => {
                if !self
                    .announced_cost_objects(player, &payment, &component)
                    .contains(&object)
                {
                    return Err(AgentError("object cannot pay this counter cost".into()));
                }
                let kinds = self.announced_counter_choices(player, &payment, object);
                self.pending_choice = None;
                if let [kind] = kinds.as_slice() {
                    if Self::reserve_cost_counter(
                        &mut payment.owed[0],
                        &mut payment.receipt,
                        object,
                        *kind,
                    ) {
                        payment.owed.remove(0);
                    }
                } else if let CostComponent::RemoveCounters { choosing_from, .. } =
                    &mut payment.owed[0]
                {
                    *choosing_from = Some(object);
                }
            }
            CostComponent::RemoveCounters { .. } => {
                return Err(AgentError("choose which counter to remove".into()));
            }
            CostComponent::Mana { .. } => {
                // Delve: a card exiled from the payer's graveyard pays {1}.
                if self
                    .delve_payment_objects(player, &payment, Some(object))
                    .is_empty()
                {
                    return Err(AgentError("no object pays this cost".into()));
                }
                return self.choose_graveyard_exile(player, payment, object);
            }
            CostComponent::AnyOf(_) => {
                return Err(AgentError("choose the cost alternative first".into()));
            }
            CostComponent::BeholdChosenType { .. } => {
                return Err(AgentError("choose the creature type first".into()));
            }
            CostComponent::TapPays { .. } => {
                return Err(AgentError("choose what the tapped permanent pays".into()));
            }
            CostComponent::Life(_)
            | CostComponent::OpponentGainsLife(_)
            | CostComponent::LifeForMana(_)
            | CostComponent::RemoveSourceCounters(..)
            | CostComponent::AddCounters(..)
            | CostComponent::RemovePlayerCounters(..)
            | CostComponent::GetCounters(..)
            | CostComponent::DiscardAtRandom
            | CostComponent::DiscardHand
            | CostComponent::RevealChosen
            | CostComponent::Loyalty(_)
            | CostComponent::Source(_)
            | CostComponent::Grantor(..) => {
                unreachable!("paid as the payment completes, after its mana")
            }
        }
        self.advance_payment(player, payment)
    }

    pub(crate) fn choose_announced_payment_branch(
        &mut self,
        player: PlayerId,
        mode: usize,
    ) -> Result<(), AgentError> {
        let mut payment = self.pending_payment(player)?.clone();
        let CostComponent::AnyOf(parts) = &payment.owed[0] else {
            return Err(AgentError("no payment alternative is pending".into()));
        };
        let source = self.payment_source_object(&payment.operation);
        let frame = self.cost_frame(player, source);
        let branch = parts
            .get(mode)
            .filter(|branch| {
                branch.iter().all(|cost| {
                    self.can_pay_component(player, source, &frame, cost, &payment.receipt)
                })
            })
            .cloned()
            .ok_or_else(|| AgentError("unpayable alternative".into()))?;
        payment.owed.remove(0);
        // The branch's parts before its mana are paid first, its mana joins
        // the mana step, and the parts after it (life, the source's own
        // costs) are paid as the payment completes.
        let split = branch
            .iter()
            .position(|component| matches!(component, CostComponent::Mana { .. }));
        let mut before = branch;
        let after = split.map_or_else(Vec::new, |index| before.split_off(index));
        let mana_step = payment
            .owed
            .iter()
            .position(|component| matches!(component, CostComponent::Mana { .. }))
            .expect("a payment has its mana component");
        let mut after = after.into_iter();
        if let Some(CostComponent::Mana { cost, .. }) = after.next() {
            payment.owe_mana(&cost);
        }
        payment.owed.splice(mana_step + 1..mana_step + 1, after);
        payment.owed.splice(0..0, before);
        self.advance_payment(player, payment)
    }

    /// Commit a completed tap selection or pay the mana still owed.
    pub(crate) fn pay_cost_action(&mut self, player: PlayerId) -> Result<(), AgentError> {
        let payment = self.pending_payment(player)?;
        match &payment.owed[0] {
            CostComponent::Mana { .. } => self.finish_mana_payment(player),
            CostComponent::ExileTotalManaValue { .. } => {
                if !payment.exile_total_complete() {
                    return Err(AgentError(
                        "the exiled permanents' total mana value must equal X".into(),
                    ));
                }
                let mut payment = payment.clone();
                payment.owed.remove(0);
                self.advance_payment(player, payment)
            }
            CostComponent::TapPower { power, .. } => {
                if *power > 0 {
                    return Err(AgentError("more power is owed".into()));
                }
                let mut payment = payment.clone();
                self.finish_tap_power(player, &mut payment);
                self.advance_payment(player, payment)
            }
            component => {
                component
                    .check_graveyard_threshold()
                    .map_err(|msg| AgentError(msg.into()))?;
                let mut payment = payment.clone();
                close_evidence_batch(
                    &payment.owed,
                    &payment.receipt,
                    &mut payment.evidence_batches,
                );
                payment.owed.remove(0);
                self.advance_payment(player, payment)
            }
        }
    }

    fn evidence_shortfall(
        &self,
        cards: impl IntoIterator<Item = ObjectId>,
        mut needed: u16,
    ) -> u16 {
        for object in cards {
            needed = needed.saturating_sub(u16::from(self.object_mana_value(object)));
            if needed == 0 {
                return 0;
            }
        }
        needed
    }

    pub(super) fn has_evidence(
        &self,
        cards: impl IntoIterator<Item = ObjectId>,
        min_value: u16,
        reserved: u16,
    ) -> bool {
        reserved >= min_value || self.evidence_shortfall(cards, min_value - reserved) == 0
    }

    /// `color` mana symbols in the mana cost of the graveyard card `object`
    /// (CR 107.4e: hybrid symbols count for each of their colors).
    fn graveyard_symbols(&self, object: ObjectId, color: Color) -> u32 {
        match self.card_property(object, ObjectProperty::ManaSymbols(color)) {
            Some(PropertyValue::Number(symbols)) => u32::try_from(symbols).unwrap_or(0),
            _ => 0,
        }
    }

    /// Whether `min_types` distinct card types (CR 205.2a) lie among the
    /// `predicate` cards of `player`'s graveyard other than `spell`.
    pub(super) fn graveyard_has_card_types(
        &self,
        player: PlayerId,
        spell: ObjectId,
        predicate: &CardPredicate,
        min_types: u8,
    ) -> bool {
        let mut among = CardTypeSet::default();
        for object in self.graveyard_exile_matches(player, Some(spell), Some(spell), predicate) {
            among.extend(self.state[object].types.types);
        }
        among.len() >= usize::from(min_types)
    }

    fn finish_tap_power(&mut self, player: PlayerId, payment: &mut Payment) {
        let CostComponent::TapPower {
            toward, selected, ..
        } = payment.owed.remove(0)
        else {
            unreachable!("crew or saddle payment");
        };
        let tapped = selected
            .into_iter()
            .map(|object| {
                payment.receipt.contribute(object, How::Tapped, toward);
                self.state.permanent_of(object).expect("selected creature")
            })
            .collect();
        self.commit_cost_taps(tapped, Some(toward), player);
    }

    pub(super) fn commit_cost_taps(
        &mut self,
        tapped: Vec<PermanentId>,
        toward: Option<Toward>,
        by: PlayerId,
    ) {
        let firsts: Vec<bool> = tapped
            .iter()
            .map(|&permanent| !self.state.tapped_this_turn(permanent))
            .collect();
        for &permanent in &tapped {
            assert!(self.state.tap(permanent), "selected tap payer is untapped");
        }
        self.break_simultaneous_batch();
        // Every tap has happened before any observer sees the event.
        for (permanent, first_this_turn) in tapped.into_iter().zip(firsts) {
            self.emit(GameEvent::PermanentTapped {
                permanent,
                for_mana: false,
                toward,
                first_this_turn,
                by: Some(by),
            });
        }
    }

    /// Pay the mana the pending payment still owes, then cast the spell or
    /// activate the ability.
    pub(super) fn finish_mana_payment(&mut self, player: PlayerId) -> Result<(), AgentError> {
        let payment = self.pending_payment(player)?;
        if !payment.paying_mana() {
            return Err(AgentError("no mana payment pending".into()));
        }
        if self.awaiting_return_needs_tap(player, payment) {
            return Err(AgentError("a tapped return payment is still owed".into()));
        }
        let cost = payment.mana().0.clone();
        // The solver reads the pending payment, so leave it installed until
        // production succeeds.
        self.produce_mana(player, &cost)?;
        // Commit the complete announced cost once, before sacrifice triggers
        // can observe a departing permanent or a spell reaches the stack.
        let Some(PendingChoice::Pay { payment, .. }) = self.pending_choice.take() else {
            unreachable!("automatic mana production does not replace the pending payment")
        };
        self.begin_mana_spend(
            player,
            cost,
            SpendCompletion::Announced(*payment),
            Frame::new(player, Vec::new()),
        )
    }

    /// Commit the costs that put a chosen card into the graveyard. Reserved
    /// graveyard exiles wait for the final payment batch (CR 601.2h).
    fn choose_graveyard_exile(
        &mut self,
        player: PlayerId,
        mut payment: Payment,
        object: ObjectId,
    ) -> Result<(), AgentError> {
        self.pending_choice = None;
        if self.state.zones.zone_of(object) == Some(ZoneType::Graveyard) {
            payment.reserve_graveyard_exile(object);
            return self.advance_payment(player, payment);
        }

        let events = self.chosen_card_events(player, &payment)?;
        let counters = self.announced_counter_events(player, &payment)?;
        self.commit_announced_taps(player, &payment)?;
        let batch = self.announced_cost_batch(&payment.receipt, counters, events);
        payment.stage = CostStage::ChosenCostsMade;
        self.run_execution(
            Frame {
                batch: Some(batch),
                ..Frame::new(player, Vec::new())
            }
            .with_root(RootCompletion::CostStep {
                payment: Box::new(payment),
                delve: Some(object),
            }),
        )
    }

    /// Reserve the chosen arrival if it reached the graveyard, then resume payment.
    pub(crate) fn resume_cost_step(
        &mut self,
        player: PlayerId,
        mut payment: Payment,
        chosen: Option<ObjectId>,
    ) -> Result<(), AgentError> {
        let arrival = chosen
            .and_then(|object| self.state.zones.successor(object))
            .filter(|object| {
                self.state.zones.is_latest(*object)
                    && self.state.zones.zone_of(*object) == Some(ZoneType::Graveyard)
            });
        if let Some(object) = arrival {
            payment.reserve_graveyard_exile(object);
        }
        self.advance_payment(player, payment)
    }

    /// The `-1/-1` counters a blight cost puts on its chosen creatures (one
    /// receipt entry per counter): a cost, not an effect (CR 614.16).
    fn blight_counter_events<'a>(
        &'a self,
        player: PlayerId,
        receipt: &'a PaymentReceipt,
    ) -> impl Iterator<Item = ProposedEvent> + 'a {
        let mut chosen: Vec<(ObjectId, i32)> = Vec::new();
        for object in receipt.paid_as(How::Blighted) {
            match chosen.iter_mut().find(|(other, _)| *other == object) {
                Some((_, delta)) => *delta += 1,
                None => chosen.push((object, 1)),
            }
        }
        chosen
            .into_iter()
            .map(move |(target, delta)| ProposedEvent::CounterChange {
                provenance: CounterProvenance::new(EventCause::Cost),
                target,
                kind: CounterKind::MinusOneMinusOne,
                delta,
                by: Some(player),
            })
    }

    fn removed_counter_events(
        &self,
        player: PlayerId,
        receipt: &PaymentReceipt,
    ) -> Result<Vec<ProposedEvent>, AgentError> {
        let mut removals: Vec<(ObjectId, CounterKind, i32)> = Vec::new();
        for paid in receipt.contributions() {
            if let How::CounterRemoved(kind) = paid.how {
                match removals
                    .iter_mut()
                    .find(|(object, existing, _)| *object == paid.object && *existing == kind)
                {
                    Some((_, _, count)) => *count += 1,
                    None => removals.push((paid.object, kind, 1)),
                }
            }
        }
        removals
            .into_iter()
            .map(|(target, kind, count)| {
                if !self
                    .removable_counters(target, Some(kind), PaymentReceipt::none())
                    .any(|(_, available)| available >= count)
                {
                    return Err(AgentError("cannot pay counter cost".into()));
                }
                Ok(ProposedEvent::CounterChange {
                    provenance: CounterProvenance::new(EventCause::Cost),
                    target,
                    kind,
                    delta: -count,
                    by: Some(player),
                })
            })
            .collect()
    }

    fn returned_permanent_moves<'a>(
        &'a self,
        receipt: &'a PaymentReceipt,
    ) -> impl Iterator<Item = ProposedEvent> + 'a {
        receipt
            .paid_as(How::Returned)
            .filter(|object| self.state.permanent_of(*object).is_some())
            .map(|object| self.zone_move_proposal(object, ZoneType::Hand, Default::default()))
    }

    /// The chosen returns, discards and exiles the payment has not yet
    /// done (CR 601.2h); `announced_cost_batch` adds the chosen sacrifices.
    /// A chosen card that has left its zone since is no longer the object
    /// chosen (CR 400.7): the cost can't be paid.
    fn chosen_card_events(
        &self,
        player: PlayerId,
        payment: &Payment,
    ) -> Result<Vec<ProposedEvent>, AgentError> {
        if payment.stage == CostStage::ChosenCostsMade {
            return Ok(Vec::new());
        }
        let mut events: Vec<_> = self.returned_permanent_moves(&payment.receipt).collect();
        events.extend(self.blight_counter_events(player, &payment.receipt));
        for paid in payment.receipt.contributions() {
            if paid.how != How::Exiled
                || !matches!(
                    paid.toward,
                    Toward::Printed | Toward::LinkedExile | Toward::Craft
                )
            {
                continue;
            }
            let object = paid.object;
            if self.state.permanent_of(object).is_some() {
                let entry = ZoneEntry {
                    craft_material: paid.toward == Toward::Craft,
                    ..Default::default()
                };
                events.push(self.zone_move_proposal(object, ZoneType::Exile, entry));
            } else if self.object_lki(object).is_some() {
                // A card exiled from a graveyard moved when chosen; only a
                // permanent with last-known information left after choice.
                return Err(AgentError(
                    "a permanent chosen for exile has left the battlefield".into(),
                ));
            }
        }
        for object in payment.receipt.reserved_hand_exiles() {
            if !self.state.zones.contains(object, ZoneType::Hand, player) {
                return Err(AgentError(
                    "a card chosen for exile has left the hand".into(),
                ));
            }
            events.push(self.zone_move_proposal(object, ZoneType::Exile, Default::default()));
        }
        for object in payment.receipt.paid_as(How::Discarded) {
            if !self.state.zones.is_latest(object)
                || self.state.zones.zone_of(object) != Some(ZoneType::Hand)
            {
                return Err(AgentError(
                    "a card chosen for discard has left the hand".into(),
                ));
            }
            events.push(self.discard_proposal(object, DiscardCause::Cost(player)));
        }
        Ok(events)
    }

    /// Counted taps commit with the chosen costs, including when Delve
    /// brings that step forward to use a card about to enter the graveyard.
    fn commit_announced_taps(
        &mut self,
        player: PlayerId,
        payment: &Payment,
    ) -> Result<(), AgentError> {
        if payment.stage == CostStage::ChosenCostsMade {
            return Ok(());
        }
        let taps = payment
            .receipt
            .contributions()
            .iter()
            .filter(|paid| paid.how == How::Tapped && paid.toward.is_counted_tap())
            .map(|paid| {
                self.state
                    .permanent_of(paid.object)
                    .filter(|&permanent| !self.live_permanent(permanent).tapped)
                    .ok_or_else(|| {
                        AgentError("a permanent chosen for a tap cost is no longer untapped".into())
                    })
            })
            .collect::<Result<Vec<_>, _>>()?;
        self.commit_cost_taps(taps, None, player);
        Ok(())
    }

    /// Every choice is made and the mana is spent: pay what `owed` still
    /// holds (life and the source's own costs), make any remaining chosen
    /// costs, then cast the spell or put the ability on the stack with the
    /// receipt. Only `advance_payment` calls this.
    pub(crate) fn complete_announced_payment(
        &mut self,
        player: PlayerId,
        mut payment: Payment,
    ) -> Result<(), AgentError> {
        if !self.can_pay_player_counter_components(player, &payment.owed) {
            return Err(AgentError("cannot pay player counters".into()));
        }
        // Read before the source's own costs join the receipt.
        let mut chosen = self.chosen_card_events(player, &payment)?;
        chosen.extend(self.reserved_exile_proposals(&payment.receipt, &payment.evidence_batches)?);
        let mut counters = self.announced_counter_events(player, &payment)?;
        if payment.owed.contains(&CostComponent::DiscardHand) {
            let rest: Vec<_> = self
                .discard_candidates(player, None)
                .filter(|&card| !payment.reserved_hand_cards().any(|paid| paid == card))
                .collect();
            for card in rest {
                payment
                    .receipt
                    .contribute(card, How::Discarded, Toward::Printed);
                chosen.push(self.discard_proposal(card, DiscardCause::Cost(player)));
            }
        }
        let opponent = PlayerId(1 - player.0);
        for part in &payment.owed {
            if let CostComponent::RemovePlayerCounters(kind, count) = *part {
                if count > 0 {
                    counters.push(Self::player_counter_payment(player, kind, count.into()));
                }
            }
            if let CostComponent::OpponentGainsLife(life) = part {
                if *life > 0 {
                    if !self.can_gain_life(opponent) {
                        return Err(AgentError("opponent cannot gain life".into()));
                    }
                    chosen.push(ProposedEvent::life_change(
                        opponent,
                        i32::try_from(*life).unwrap_or(i32::MAX),
                    ));
                }
            }
        }
        self.commit_announced_taps(player, &payment)?;
        self.emit_foraged(player, &payment.receipt);
        self.commit_evidence(player, &payment.evidence_batches)?;
        for object in payment.receipt.paid_as(How::Unattached).collect::<Vec<_>>() {
            if let Some(id) = self.state.permanent_of(object) {
                self.detach_permanent(id);
            }
        }
        let life = payment.life();
        self.pay_life_cost(player, life, &mut payment.receipt)?;
        let tap = payment.owes(&CostComponent::Source(How::Tapped));
        let mut frame = Frame::new(player, Vec::new());
        let root = match payment.operation {
            Operation::Spell { .. } => {
                frame.batch = Some(self.announced_cost_batch(&payment.receipt, counters, chosen));
                RootCompletion::Paid { player, payment }
            }
            Operation::Activation {
                source,
                ability_index,
                ability,
                copiable_ability,
                answers,
                bound,
                x,
            } => {
                let cycling = ability.cycling;
                let exhaust = ability.restrictions.exhaust;
                if ability.equip {
                    super::turn::saturating_bump(
                        &mut self
                            .state
                            .record_player(player, PlayerHistoryFact::EquipActivations)
                            .equip_abilities_activated,
                        1,
                    );
                }
                let mut ability = match source {
                    ActivationSource::Permanent(permanent) => self.prepare_activated_ability(
                        player,
                        permanent,
                        ability_index,
                        *ability,
                        bound,
                        x,
                        tap,
                    )?,
                    ActivationSource::Card(card) => self.prepare_card_activated_ability(
                        player,
                        card,
                        ability_index,
                        *ability,
                        bound,
                        &payment.receipt,
                        x,
                    )?,
                };
                ability.copiable_ability = copiable_ability;
                ability.answers = answers;
                let source_object = ability.source_object;
                // Publish before building the sacrifice batch so source LKI
                // carries the choice even for copies of the ability.
                if payment.owed.contains(&CostComponent::RevealChosen) {
                    let ActivationSource::Permanent(permanent) = source else {
                        return Err(AgentError("reveal requires a permanent".into()));
                    };
                    let choice = self
                        .state
                        .knowledge
                        .secret_choice(source_object)
                        .filter(|choice| choice.chooser == player)
                        .ok_or_else(|| AgentError("cannot reveal chosen value".into()))?;
                    if let crate::state::permanent::ValueChoice::CreatureType(name) =
                        choice.value.as_ref()
                    {
                        payment.receipt.choose_creature_type(name);
                    }
                    let value = choice.value.clone();
                    self.state.take_secret_choice(source_object);
                    self.state
                        .edit_permanent(permanent, |p| p.chosen = Some(value));
                }
                // The source's own sacrifice is on the receipt.
                let mut source_costs = Vec::new();
                for component in &payment.owed {
                    let event = match *component {
                        CostComponent::Loyalty(delta) => {
                            ability.loyalty_change = Some(delta);
                            if delta == 0 {
                                continue;
                            }
                            self.source_counter_cost(
                                player,
                                source_object,
                                CounterKind::Loyalty,
                                delta,
                            )?
                        }
                        CostComponent::RemoveSourceCounters(kind, count) => {
                            counters.push(self.source_counter_cost(
                                player,
                                source_object,
                                kind,
                                -count,
                            )?);
                            continue;
                        }
                        CostComponent::AddCounters(kind, count) => {
                            self.source_counter_cost(player, source_object, kind, i32::from(count))?
                        }
                        CostComponent::Grantor(object, How::Tapped) => {
                            let grantor = self
                                .state
                                .permanent_of(object)
                                .ok_or_else(|| AgentError("the grantor has left".into()))?;
                            if !self.tap_permanent(grantor, false, Some(player)) {
                                return Err(AgentError("cannot tap the grantor".into()));
                            }
                            continue;
                        }
                        CostComponent::Source(how) => {
                            payment
                                .receipt
                                .contribute(source_object, how, Toward::Printed);
                            match how {
                                How::Tapped | How::Sacrificed => continue,
                                How::Exerted => {
                                    self.exert_permanent(source_object, player);
                                    continue;
                                }
                                How::Discarded => {
                                    self.discard_proposal(source_object, DiscardCause::Cost(player))
                                }
                                How::Exiled => self.zone_move_proposal(
                                    source_object,
                                    ZoneType::Exile,
                                    Default::default(),
                                ),
                                How::Beheld
                                | How::Blighted
                                | How::Chosen
                                | How::Revealed
                                | How::Unattached
                                | How::CounterRemoved(_) => {
                                    unreachable!("not a source cost")
                                }
                                How::Returned => self.zone_move_proposal(
                                    source_object,
                                    ZoneType::Hand,
                                    Default::default(),
                                ),
                                How::LibraryBottom => self.zone_move_proposal(
                                    source_object,
                                    ZoneType::Library,
                                    ZoneEntry {
                                        library_end: Some(LibraryEnd::Bottom),
                                        ..Default::default()
                                    },
                                ),
                            }
                        }
                        CostComponent::Grantor(object, how @ (How::Exiled | How::Sacrificed)) => {
                            payment.receipt.contribute(object, how, Toward::Printed);
                            if how == How::Sacrificed {
                                continue;
                            }
                            self.zone_move_proposal(object, ZoneType::Exile, Default::default())
                        }
                        _ => continue,
                    };
                    source_costs.push(event);
                }
                frame.batch = Some(self.announced_cost_batch(
                    &payment.receipt,
                    counters,
                    chosen.into_iter().chain(source_costs),
                ));
                ability.paid = payment.receipt;
                RootCompletion::Activated {
                    ability,
                    cycling,
                    exhaust,
                    source_after_cost: match source {
                        ActivationSource::Card(card) => Some(self.state.object_of(card)),
                        ActivationSource::Permanent(_) => None,
                    },
                }
            }
        };
        self.run_execution(frame.with_root(root))
    }

    fn source_counter_cost(
        &self,
        player: PlayerId,
        source: ObjectId,
        kind: CounterKind,
        delta: i32,
    ) -> Result<ProposedEvent, AgentError> {
        if delta < 0 {
            let available = self
                .state
                .permanent_of(source)
                .and_then(|id| self.state.permanents[id].as_ref())
                .map_or(0, |permanent| permanent.counter_count(kind));
            if available < -delta {
                return Err(AgentError("cannot pay counter cost".into()));
            }
        }
        Ok(ProposedEvent::CounterChange {
            provenance: CounterProvenance::new(EventCause::Cost),
            target: source,
            kind,
            delta,
            by: Some(player),
        })
    }

    /// Evidence already has its own exile batches (CR 701.59a).
    fn reserved_exile_proposals(
        &self,
        receipt: &PaymentReceipt,
        evidence: &[Vec<ObjectId>],
    ) -> Result<Vec<ProposedEvent>, AgentError> {
        reserved_exiles(receipt)
            // Permanents chosen for exile leave with `chosen_card_events`.
            .filter(|&object| self.state.permanent_of(object).is_none())
            .filter(|object| !evidence.iter().any(|batch| batch.contains(object)))
            // A named exile already off the battlefield or out of a zone
            // was exiled by its own cost; only graveyard cards wait here.
            .filter(|&object| {
                self.state.zones.is_latest(object)
                    && self.state.zones.zone_of(object) == Some(ZoneType::Graveyard)
                    || !receipt.contributions().iter().any(|paid| {
                        paid.object == object
                            && paid.how == How::Exiled
                            && paid.toward == Toward::Printed
                    })
            })
            .map(|object| self.graveyard_exile_proposal(object))
            .collect()
    }

    pub(super) fn graveyard_exile_proposal(
        &self,
        object: ObjectId,
    ) -> Result<ProposedEvent, AgentError> {
        if self.state.zones.is_latest(object)
            && self.state.zones.zone_of(object) == Some(ZoneType::Graveyard)
        {
            Ok(self.zone_move_proposal(object, ZoneType::Exile, Default::default()))
        } else {
            Err(AgentError(
                "a card chosen for exile has left the graveyard".into(),
            ))
        }
    }

    /// CR 701.59a, 601.2h: each collect evidence cost exiles its cards as one
    /// event, so a spell that pays two of them exiles twice.
    pub(super) fn commit_evidence(
        &mut self,
        player: PlayerId,
        batches: &[Vec<ObjectId>],
    ) -> Result<(), AgentError> {
        for _ in batches {
            self.emit(GameEvent::CollectedEvidence { player });
        }
        for batch in batches {
            let exiles = batch
                .iter()
                .map(|&object| self.graveyard_exile_proposal(object))
                .collect::<Result<Vec<_>, _>>()?;
            let batch = self.event_batch(EventBinding::None, exiles);
            self.complete_immediate_batch(batch)?;
        }
        Ok(())
    }

    fn announced_counter_events(
        &self,
        player: PlayerId,
        payment: &Payment,
    ) -> Result<Vec<ProposedEvent>, AgentError> {
        if payment.stage == CostStage::ChosenCostsMade {
            Ok(Vec::new())
        } else {
            self.removed_counter_events(player, &payment.receipt)
        }
    }

    /// Sacrifices and the other cost events of a completing announced
    /// payment, as one event (CR 601.2h, 602.2b).
    fn announced_cost_batch(
        &self,
        receipt: &PaymentReceipt,
        counters: Vec<ProposedEvent>,
        source_costs: impl IntoIterator<Item = ProposedEvent>,
    ) -> EventBatch {
        let sacrifices = receipt
            .paid_as(How::Sacrificed)
            .filter(|object| self.state.permanent_of(*object).is_some())
            .map(|target| ProposedEvent::Sacrifice { target });
        self.event_batch(
            EventBinding::None,
            counters.into_iter().chain(sacrifices).chain(source_costs),
        )
    }

    /// Legal physical taps for crew, saddle or teamwork, in battlefield order.
    /// Execution checks only the selected creature's completion.
    pub(crate) fn crew_candidates(
        &self,
        player: PlayerId,
        payment: &Payment,
        owed: i64,
        selected: &[ObjectId],
        only: Option<PermanentId>,
    ) -> Vec<(PermanentId, i64)> {
        // A permanent's ability cannot tap its own source; a spell's
        // teamwork (CR 702.194a) has none.
        let source = match payment.operation {
            Operation::Activation {
                source: ActivationSource::Permanent(source),
                ..
            } => Some(source),
            _ => None,
        };
        let teamwork = source.is_none() && payment.owes_mana();
        let toward = match payment.owed.first() {
            Some(CostComponent::TapPower { toward, .. }) => *toward,
            _ => Toward::Teamwork,
        };
        let mut available = 0;
        let mut candidates: Vec<_> = self
            .untapped_creature_powers(player, source, toward)
            .filter(|(id, _)| !selected.contains(&self.live_permanent(*id).object))
            .inspect(|(_, power)| available += (*power).max(0))
            .filter(|(id, _)| only.is_none_or(|chosen| chosen == *id))
            .collect();
        candidates.retain(|(_, power)| available + (*power).min(0) >= owed);
        if teamwork {
            self.retain_payable_teamwork_taps(player, payment, owed, selected, &mut candidates);
        }
        candidates
    }

    pub(super) fn untapped_creature_powers(
        &self,
        player: PlayerId,
        source: Option<PermanentId>,
        toward: Toward,
    ) -> impl Iterator<Item = (PermanentId, i64)> + '_ {
        self.iter_battlefield_permanents(player)
            .filter_map(move |id| {
                let permanent = self.state.permanents[id].as_ref()?;
                if Some(id) == source || permanent.tapped {
                    return None;
                }
                let view = self.characteristics(id);
                view.is_creature()
                    .then(|| (id, self.crew_saddle_contribution(id, &view, toward)))
            })
    }

    pub(super) fn exile_total_candidates<A>(
        &self,
        player: PlayerId,
        payment: &Payment<A>,
    ) -> Vec<(PermanentId, u8)> {
        let Some(CostComponent::ExileTotalManaValue {
            predicate,
            another,
            owed,
        }) = payment.owed.first()
        else {
            return Vec::new();
        };
        let source = self.payment_source_object(&payment.operation);
        let claimed = self.claimed_departures(source, &payment.receipt, &payment.owed[1..]);
        self.cost_candidates(player, How::Exiled, predicate, Asker::if_present(source))
            .filter(|id| !claimed.contains(id))
            .filter_map(|id| {
                let object = self.permanent_object(id)?;
                let value = self.object_mana_value(object);
                (value <= *owed && !(*another && Some(object) == source)).then_some((id, value))
            })
            .collect()
    }

    fn sacrifice_power(&self, id: PermanentId) -> Option<i64> {
        if !self.can_be_sacrificed(id) {
            return None;
        }
        let view = self.characteristics(id);
        view.is_creature().then_some(i64::from(view.power))
    }

    /// Creatures `player` controls that can still be chosen to sacrifice for
    /// `owed` power: choosing one must leave the rest able to cover what is
    /// then owed, so no choice dead-ends (CR 107.1b: negative power counts
    /// against the total, but nothing is chosen for less than it gives).
    pub(crate) fn sacrifice_power_choices(
        &self,
        player: PlayerId,
        owed: i64,
        receipt: &PaymentReceipt,
    ) -> Vec<ObjectId> {
        // Use the front of the output buffer as a sorted receipt index.
        // Only the prefix is sorted, so offers keep battlefield order.
        let board = self.state.zones.battlefield_objects(player);
        let mut choices = Vec::with_capacity(board.len() + receipt.contributions().len());
        choices.extend(receipt.paid_as(How::Sacrificed));
        choices.sort_unstable();
        let paid = choices.len();
        let mut available = 0;
        let mut negative = Vec::new();
        for id in self.iter_battlefield_permanents(player) {
            let object = self.live_permanent(id).object;
            if choices[..paid].binary_search(&object).is_ok() {
                continue;
            }
            let Some(power) = self.sacrifice_power(id) else {
                continue;
            };
            if power < 0 {
                negative.push((object, power));
            } else {
                available += power;
            }
            choices.push(object);
        }
        if available < owed {
            return Vec::new();
        }
        choices.drain(..paid);
        if !negative.is_empty() {
            let mut penalties = negative.into_iter().peekable();
            choices.retain(|object| {
                penalties
                    .next_if(|(id, _)| id == object)
                    .is_none_or(|(_, power)| available + power >= owed)
            });
        }
        choices
    }

    pub(crate) fn crew_power_available(
        &self,
        player: PlayerId,
        source: PermanentId,
        toward: Toward,
    ) -> i64 {
        self.untapped_creature_powers(player, Some(source), toward)
            .map(|(_, power)| power.max(0))
            .sum()
    }

    /// Untapped artifacts/creatures `player` controls, as the layers see
    /// them — the permanents that can each pay {1} of a waterbend cost.
    pub(crate) fn waterbend_candidates(&self, player: PlayerId) -> Vec<PermanentId> {
        let board = self.layer_board();
        self.iter_battlefield_permanents(player)
            .filter(|&id| !self.live_permanent(id).tapped && board.view(id).has_waterbend_type())
            .collect()
    }

    fn craft_materials<'a>(
        &'a self,
        player: PlayerId,
        source: Option<ObjectId>,
        frame: &'a Frame,
        predicate: &'a CardPredicate,
        receipt: &'a PaymentReceipt,
    ) -> impl Iterator<Item = ObjectId> + 'a {
        self.cost_candidates(player, How::Exiled, predicate, Asker::Frame(frame))
            .filter_map(|id| self.permanent_object(id))
            .filter(move |&object| Some(object) != source)
            .chain(self.graveyard_exile_matches(player, source, None, predicate))
            .filter(unreserved_exiles(receipt))
    }

    /// CR 702.167a: the pool cards that keep every craft slot fillable. The
    /// chosen materials plus the offered card must each fill a distinct slot,
    /// and the rest of the pool must be able to fill the slots still empty,
    /// so no offer dead-ends. Nothing is offered once every slot is chosen.
    fn craft_slot_offers(
        &self,
        slots: &[CardPredicate],
        receipt: &PaymentReceipt,
        mut pool: Vec<ObjectId>,
        asker: Asker<'_>,
    ) -> Vec<ObjectId> {
        let chosen: SmallVec<[ObjectId; 8]> = receipt
            .contributions()
            .iter()
            .filter(|paid| paid.how == How::Exiled && paid.toward == Toward::Craft)
            .map(|paid| paid.object)
            .collect();
        if chosen.len() >= slots.len() {
            return Vec::new();
        }
        // The chosen materials and the whole pool must fill every slot; this
        // holds for every offer alike, so it is checked once.
        let all = chosen.iter().copied().chain(pool.iter().copied());
        if self.filled_selection_slots(slots.iter(), all, asker) != slots.len() {
            return Vec::new();
        }
        // With a full matching possible, any distinct assignment of the picks
        // and one candidate can be augmented to fill the remaining slots.
        let open = self.open_selection_slots(slots, &chosen, asker);
        pool.retain(|&card| {
            open.iter()
                .any(|slot| self.object_matches_predicate(card, slot, asker))
        });
        pool
    }

    /// The objects that can pay `component` of an announced spell or
    /// ability's payment.
    pub(crate) fn announced_cost_objects(
        &self,
        player: PlayerId,
        payment: &Payment,
        component: &CostComponent,
    ) -> Vec<ObjectId> {
        if let CostComponent::Sacrifice(cost, toward) | CostComponent::ReturnToHand(cost, toward) =
            component
        {
            return self
                .sacrifice_payment_choices(
                    player,
                    payment,
                    component.object_cost_how(),
                    cost,
                    *toward,
                    None,
                )
                .filter_map(|permanent| self.permanent_object(permanent))
                .collect();
        }
        if let CostComponent::Exile { what, .. } = component {
            return self.exile_payment_choices(player, payment, what, None);
        }
        let source = self.payment_source_object(&payment.operation);
        let frame = self.cost_frame(player, source);
        self.cost_objects(
            player,
            source,
            &frame,
            component,
            &payment.receipt,
            &payment.owed,
        )
    }

    pub(crate) fn payment_source_object<A>(&self, operation: &Operation<A>) -> Option<ObjectId> {
        match operation {
            Operation::Spell { object, .. } => Some(*object),
            Operation::Activation { source, .. } => self.activation_object(*source),
        }
    }

    /// The untapped artifacts and creatures a player may pay `payment` with
    /// (waterbend, convoke or improvise), less a source it taps anyway.
    pub(crate) fn help_tap_candidates(
        &self,
        player: PlayerId,
        payment: &Payment,
    ) -> Vec<PermanentId> {
        let mut candidates = self.waterbend_candidates(player);
        let source = payment.tapped_source();
        // A permanent chosen for a counted tap cost (conspire, station) stays
        // untapped until the costs are made, and is spoken for.
        let chosen: Vec<_> = payment
            .receipt
            .contributions()
            .iter()
            .filter(|paid| paid.how == How::Tapped && paid.toward.is_counted_tap())
            .filter_map(|paid| self.state.permanent_of(paid.object))
            .collect();
        candidates.retain(|candidate| Some(*candidate) != source && !chosen.contains(candidate));
        candidates
    }

    /// Pay `life` as a cost (CR 119.4) and record it on `receipt`. The
    /// caller has offered it only to a player who can pay it.
    pub(crate) fn pay_life_cost(
        &mut self,
        player: PlayerId,
        life: u32,
        receipt: &mut PaymentReceipt,
    ) -> Result<(), AgentError> {
        self.pay_life(player, life)?;
        receipt.pay_life(life);
        Ok(())
    }

    fn retained_help_taps(
        &self,
        player: PlayerId,
        payment: &Payment,
    ) -> Option<HelpTapChoices<'_>> {
        let table = self.state.help_taps.get()?;
        (self.state.suspended_decision.is_none()
            && table.player == player
            && table.payment == *payment)
            .then(|| HelpTapChoices(Cow::Borrowed(&table.alternatives)))
    }

    pub(crate) fn published_help_taps(
        &self,
        player: PlayerId,
        payment: &Payment,
        actions: &[Action],
    ) -> HelpTapChoices<'_> {
        let solve = |candidates: &[PermanentId]| {
            let mut taps = self.help_tap_payments(player, payment, candidates);
            taps.sort_unstable_by_key(|(id, _)| *id);
            taps
        };
        if let Some(taps) = self.retained_help_taps(player, payment) {
            // Policy input may project only a prefix of the published actions.
            debug_assert_eq!(
                taps.0.as_ref(),
                solve(&self.help_tap_candidates(player, payment)),
                "stale help tap alternatives"
            );
            return taps;
        }
        let candidates: Vec<_> = actions
            .iter()
            .filter_map(|a| match a {
                Action::WaterbendTap { permanent, .. } => Some(*permanent),
                _ => None,
            })
            .collect();
        HelpTapChoices(Cow::Owned(solve(&candidates)))
    }

    /// What tapping `tapped` may pay of the pending cost; see `help_taps`.
    /// Empty unless `tapped` is a tap the payment offers.
    pub(crate) fn help_tap_options(
        &self,
        player: PlayerId,
        payment: &Payment,
        tapped: PermanentId,
    ) -> Vec<TapPayment> {
        let fresh = || self.compute_help_tap_options(player, payment, tapped);
        let retained = self.retained_help_taps(player, payment);
        if let Some(options) = retained.as_ref().and_then(|table| table.get(tapped)) {
            debug_assert_eq!(options, &fresh(), "stale help tap alternatives");
            return options.to_vec();
        }
        fresh()
    }

    fn compute_help_tap_options(
        &self,
        player: PlayerId,
        payment: &Payment,
        tapped: PermanentId,
    ) -> Vec<TapPayment> {
        if !self.help_tap_candidates(player, payment).contains(&tapped) {
            return Vec::new();
        }
        self.help_tap_payments(player, payment, &[tapped])
            .pop()
            .map_or_else(Vec::new, |(_, options)| options)
    }

    /// Resolve direct payments for eligible permanents with one payment model.
    fn help_tap_payments(
        &self,
        player: PlayerId,
        payment: &Payment,
        candidates: &[PermanentId],
    ) -> Vec<(PermanentId, Vec<TapPayment>)> {
        if candidates.is_empty() {
            return Vec::new();
        }
        let (cost, _) = payment.mana();
        let permissions = self
            .payment_mana_permissions(player, payment)
            .with_reserved_tap(payment.tapped_source());
        self.help_taps(player, cost, permissions, candidates)
    }

    /// The taps and exiles that may pay part of the pending mana cost by
    /// convoke, improvise, waterbend or delve, each leaving the rest payable.
    pub(super) fn help_actions(
        &self,
        player: PlayerId,
        payment: &Payment,
        retained: Option<&RetainedHelpTaps>,
    ) -> Vec<Action> {
        let help = self.payment_help(player, payment);
        if help == Help::default() {
            return Vec::new();
        }
        let mut alternatives =
            self.help_tap_payments(player, payment, &self.help_tap_candidates(player, payment));
        let mut actions: Vec<Action> = alternatives
            .iter()
            .map(|&(permanent, _)| Action::WaterbendTap { player, permanent })
            .collect();
        // Coupled models execute rules transitions on a fork. Independent models
        // can retain the same alternatives as the playout advances its RNG.
        if let Some(table) =
            retained.filter(|_| !alternatives.is_empty() && self.state.suspended_decision.is_none())
        {
            table.get_or_init(|| {
                alternatives.sort_unstable_by_key(|(id, _)| *id);
                std::sync::Arc::new(OfferedHelpTaps {
                    player,
                    payment: payment.clone(),
                    alternatives,
                })
            });
        }
        if help.delve.is_some() {
            actions.extend(
                self.delve_payment_objects(player, payment, None)
                    .into_iter()
                    .map(|object| Action::SelectCard { player, object }),
            );
        }
        actions
    }

    /// Tap `tapped` to pay part of the pending cost: {1} or a pip of its
    /// color by convoke, {1} by improvise or {1} of a waterbend cost (CR
    /// 702.51a, 702.126a, 701.67). Tapping pays without activating a mana
    /// ability. A permanent that could pay more than one thing is tapped now
    /// and what it pays chosen next.
    pub(crate) fn help_tap_action(
        &mut self,
        player: PlayerId,
        tapped: PermanentId,
    ) -> Result<(), AgentError> {
        let mut payment = self.pending_payment(player)?.clone();
        if !payment.paying_mana() {
            return Err(AgentError("no mana payment is pending".to_string()));
        }
        let options = self.help_tap_options(player, &payment, tapped);
        let object = self
            .permanent_object(tapped)
            .filter(|_| !options.is_empty())
            .ok_or_else(|| AgentError("permanent cannot help pay this cost".to_string()))?;
        self.pending_choice = None;
        self.tap_permanent(tapped, false, Some(player));
        payment.begin_costs();
        match options[..] {
            [paid] => payment.help_tap_paid(object, paid),
            _ => {
                payment.owed.insert(
                    0,
                    CostComponent::TapPays {
                        tapped: object,
                        options,
                    },
                );
                return self.advance_payment(player, payment);
            }
        }
        self.advance_payment(player, payment)
    }

    /// Choose what the permanent just tapped pays, by its mode
    /// (`TapPayment::mode`); a mode not among its options is rejected.
    pub(crate) fn tap_pays_action(
        &mut self,
        player: PlayerId,
        mode: usize,
    ) -> Result<(), AgentError> {
        let mut payment = self.pending_payment(player)?.clone();
        let CostComponent::TapPays { tapped, options } = payment.owed[0].clone() else {
            return Err(AgentError("no tap payment is being chosen".into()));
        };
        let paid = *options
            .iter()
            .find(|paid| paid.mode() == mode)
            .ok_or_else(|| AgentError("not something this tap can pay".into()))?;
        payment.owed.remove(0);
        payment.help_tap_paid(tapped, paid);
        self.advance_payment(player, payment)
    }

    /// Tap `tapped` to pay {1} of a payment made during resolution: only
    /// waterbend helps one (`CostComponent::resolving`), so a tap pays one
    /// thing. The receipt names the permanent tapped.
    pub(crate) fn resolution_help_tap(
        &mut self,
        player: PlayerId,
        tapped: PermanentId,
        cost: &mut ManaCost,
        permissions: CostPermissionContext,
        receipt: &mut PaymentReceipt,
    ) -> Result<(), AgentError> {
        let paid = self
            .waterbend_candidates(player)
            .contains(&tapped)
            .then(|| self.help_taps(player, cost, permissions, &[tapped]))
            .and_then(|mut found| found.pop())
            .and_then(|(_, options)| options.first().copied());
        let (Some(paid), Some(object)) = (paid, self.permanent_object(tapped)) else {
            return Err(AgentError(
                "permanent cannot be tapped for waterbend".to_string(),
            ));
        };
        self.tap_permanent(tapped, false, Some(player));
        *cost = paid.remaining(cost);
        receipt.contribute(object, How::Tapped, paid.toward);
        Ok(())
    }
}

/// Index the receipt once, preserving candidate order across zones.
fn unreserved_exiles(receipt: &PaymentReceipt) -> impl Fn(&ObjectId) -> bool {
    enum Reserved {
        Few(SmallVec<[ObjectId; 8]>),
        Table(Vec<Option<ObjectId>>),
    }

    let mut exiles = reserved_exiles(receipt);
    let few: SmallVec<[_; 8]> = exiles.by_ref().take(8).collect();
    let reserved = if let Some(ninth) = exiles.next() {
        // At most half full, even if every contribution is a graveyard exile.
        // Slots choose the starting bucket. Only the exact appearance matches.
        let size = (2 * receipt.contributions().len()).next_power_of_two();
        let mut table = vec![None; size];
        for object in few.into_iter().chain([ninth]).chain(exiles) {
            let mut index = object.slot() & (size - 1);
            while table[index].is_some() {
                index = (index + 1) & (size - 1);
            }
            table[index] = Some(object);
        }
        Reserved::Table(table)
    } else {
        Reserved::Few(few)
    };
    move |object| match &reserved {
        Reserved::Few(cards) => cards.is_empty() || !cards.contains(object),
        Reserved::Table(table) => {
            let mask = table.len() - 1;
            let mut index = object.slot() & mask;
            while let Some(card) = table[index] {
                if card == *object {
                    return false;
                }
                index = (index + 1) & mask;
            }
            true
        }
    }
}

/// The cards forage exiles from a graveyard (CR 701.61a).
pub(crate) const FORAGE_CARDS: u8 = 3;

/// Close the collect evidence component that just finished: the evidence
/// cards reserved since the previous one are its exile event (CR 701.59a).
fn close_evidence_batch(
    owed: &[CostComponent],
    receipt: &PaymentReceipt,
    batches: &mut Vec<Vec<ObjectId>>,
) {
    if !matches!(owed.first(), Some(CostComponent::CollectEvidence { .. })) {
        return;
    }
    let batch: Vec<_> = receipt
        .contributions()
        .iter()
        .filter(|paid| {
            paid.how == How::Exiled
                && matches!(
                    paid.toward,
                    Toward::GraveyardExile | Toward::LinkedGraveyardExile
                )
                && !batches.iter().any(|done| done.contains(&paid.object))
        })
        .map(|paid| paid.object)
        .collect();
    batches.push(batch);
}

/// Objects reserved for exile stay in their zones until payment completes.
fn reserved_exiles(receipt: &PaymentReceipt) -> impl Iterator<Item = ObjectId> + '_ {
    receipt
        .contributions()
        .iter()
        .filter(|paid| {
            paid.how == How::Exiled
                && matches!(
                    paid.toward,
                    Toward::GraveyardExile
                        | Toward::Forage
                        | Toward::Delve
                        | Toward::LinkedGraveyardExile
                        | Toward::Craft
                )
        })
        .map(|paid| paid.object)
        .chain(
            receipt
                .contributions()
                .iter()
                .filter(|paid| paid.how == How::Exiled && paid.toward == Toward::Printed)
                .map(|paid| paid.object),
        )
}

pub(super) static FORAGE_FOOD: LazyLock<SacrificeCost> = LazyLock::new(|| SacrificeCost {
    count: 1,
    predicate: CardPredicate::subtype("Food"),
    another: false,
    attached_to_source: false,
    distinct_names: false,
});

/// Station and `another` tap costs tap a permanent other than their source.
fn excluded_tap_source<A>(
    operation: &Operation<A>,
    cost: &TapCost,
    toward: Toward,
) -> Option<PermanentId> {
    match (cost.another || toward == Toward::Station, operation) {
        (
            true,
            Operation::Activation {
                source: ActivationSource::Permanent(source),
                ..
            },
        ) => Some(*source),
        _ => None,
    }
}

/// Whether every slot can take a distinct available candidate.
pub(super) fn every_slot_fills<T: Copy + PartialEq>(
    slots: &[Vec<T>],
    available: impl Fn(T) -> bool,
) -> bool {
    match slots {
        [] => return true,
        [only] => return only.iter().copied().any(available),
        _ => {}
    }
    let takes = |candidate| (0..slots.len()).filter(move |&slot| slots[slot].contains(&candidate));
    let mut remaining = slots.len();
    let mut assigned = vec![None; slots.len()];
    let mut seen = vec![false; slots.len()];
    let mut tried = Vec::new();
    for &candidate in slots.iter().flatten() {
        if !tried.contains(&candidate) && available(candidate) {
            tried.push(candidate);
            seen.fill(false);
            if super::matching::augment(candidate, &takes, &mut assigned, &mut seen) {
                remaining -= 1;
                if remaining == 0 {
                    return true;
                }
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::{every_slot_fills, CostComponent};
    use crate::state::predicate::{CardPredicate, SourceRelation};

    #[test]
    fn graveyard_reservations_distinguish_collisions_and_new_appearances() {
        use super::{unreserved_exiles, How, PaymentReceipt, Toward};
        use crate::state::zone::ZoneManager;

        let mut zones = ZoneManager::default();
        // Nine reservations all start in the final bucket and wrap around.
        let cards: Vec<_> = (0..320)
            .map(|_| zones.allocate())
            .skip(31)
            .step_by(32)
            .collect();
        let successor = ZoneManager::successor_id(cards[0]).unwrap();
        let mut receipt = PaymentReceipt::default();
        for (i, &card) in cards.iter().enumerate() {
            let available = unreserved_exiles(&receipt);
            assert!(available(&successor));
            assert_eq!(
                cards.iter().copied().filter(available).collect::<Vec<_>>(),
                cards[i..]
            );
            receipt.contribute(card, How::Exiled, Toward::GraveyardExile);
        }
    }

    #[test]
    fn remaining_costs_need_distinct_unreserved_objects() {
        assert!(every_slot_fills::<i32>(&[], |id| id != 1));
        assert!(!every_slot_fills(&[vec![1]], |id| id != 1));
        assert!(every_slot_fills(&[vec![1, 2]], |id| id != 1));
        // Move 1 to the second slot so 2 can take the first.
        let slots = [vec![1, 2], vec![1]];
        assert!(every_slot_fills(&slots, |_| true));
        assert!(!every_slot_fills(&slots, |id| id != 2));
    }

    /// CR 118.9: a Dream Halls discard reads differently from a plain discard.
    #[test]
    fn a_matching_discard_names_its_predicate() {
        let matching = CostComponent::DiscardMatching(Box::new(
            CardPredicate::default().with_source(SourceRelation::SharesColorWithSource),
        ));
        assert_ne!(matching.label(), CostComponent::Discard.label());
        assert!(
            matching.label().contains("shares a color"),
            "{}",
            matching.label()
        );
    }
}
