//! PaymentProblem checks whether a sequence of costs can be paid and builds a
//! witness when execution needs one. Independent taps match owed pips and
//! counted costs, with exact search for shapes the match cannot settle. When
//! one step changes the rules for another, the search runs native transitions.
//!
//! Game executes production and spending through explicit decisions. Exact
//! game states share unreserved sources across payment queries. The bounded
//! PaymentCache retains pure witnesses and debug builds recompute each hit.

mod autotapper;
mod coupled;
mod hand;
mod help;
mod interchangeable;
mod matcher;
mod preview;
mod problem;
mod profile;
use super::ability_coverage::{AbilityKind, CoverageKey};
use super::history_reads::HistoryMask;
use super::payment::{SacrificeCandidate, FORAGE_CARDS};
use crate::cards::content_pack::{default_content_pack, spell_face};
use crate::compiler::{FactMask, StateReads};
use crate::fast_hash::{FastHashMap, FastHashSet, FastHasher};
pub(crate) use autotapper::{choose_fixed_taps, PaymentProbe, Reluctance, FOLLOWUPS};
use coupled::{CoupledPayment, HelpedCost, PaymentCandidate};
use hand::HandMana;
use matcher::{CountedTaps, Demand, SupplyIndex};
pub use preview::PaymentPreview;
#[cfg(test)]
pub(crate) use preview::{preview as preview_action, PaymentPreviewState};
use problem::{PaymentProblem, SearchMode};
use profile::ActivationFacts;
pub(crate) use profile::PaymentProfileBuilder;
pub(super) use profile::{
    activation_cost_is_dynamic, keywords_payment_inert, BoardArithmeticProfile, PaymentMask,
};
use smallvec::SmallVec;

use crate::state::player::{ManaFloats, ManaPayment};
use std::{
    borrow::{Borrow, Cow},
    cell::{LazyCell, RefCell},
    collections::VecDeque,
    num::NonZeroUsize,
    sync::{Arc, OnceLock},
};

use crate::{
    agent::{
        action::{Action, ActionSpace, AgentError},
        observation::PooledManaSource,
    },
    decision_view::VisibleReference,
    flow::{
        decision::{
            Decision, Frame, ManaProduction, ManaUpfrontActivation, PendingManaBonus,
            PendingManaOutput, ResolutionRef, RootCompletion, SpendCompletion, SuspendedResolution,
            TappedForMana,
        },
        game::{ActivationSource, Game, PendingChoice},
        knowledge::Announcement,
        payment::{
            CostComponent, CostPermissionContext, CostPip, CostStage, GraveyardExile, Help,
            HelpSource, LifeCost, LifePayment, Operation, Payment, RetainedHelpTaps, TappedReturn,
        },
        proposed_event::{
            CounterProvenance, DiscardCause, EventBinding, EventCause, ProposedEvent,
        },
        statics::{Asker, BoardFeature, Characteristics, LayerBoard},
        turn::StepKind,
    },
    state::{
        ability::{
            ContextMask, DelayedEvent, Effect, EffectValue, ManaTypeSource, ObjectSelector,
            PaymentCost, PlayerSelector,
        },
        card::{
            fixed_tap, mana_output_choices, ActivatedAbilityDefinition, ActivationZone,
            EffectiveActivation, FixedTap, Keyword, ReplacementEffect, SacrificeCost, TapCost,
            TriggeredManaOutput,
        },
        effect::{ContinuousEffect, Modification},
        game_object::{ObjectId, PermanentId, PlayerId},
        mana::{
            Color, EmptyDisposition, Mana, ManaClass, ManaCost, ManaExpiry, ManaPool,
            ManaRestriction, ManaSpendChoice, ManaTypeSet, SpellSnapshot, SpendOrder,
            SpendingContext,
        },
        payment::{How, ManaOrigin, PaymentReceipt, SpentMana, Toward},
        permanent::{CounterKind, ValueChoice},
        predicate::CardPredicate,
        zone::ZoneType,
    },
};

impl ManaProduction {
    fn is_plain_output(&self) -> bool {
        matches!(self, Self::Output { then, tapped, .. }
            if then.is_empty() && tapped.as_ref().is_none_or(|tap| tap.matched.is_empty()))
    }
}

fn one_mana_of_type(index: usize) -> Mana {
    let mut mana = Mana::default();
    mana.mana[index] = 1;
    mana
}

/// The types present in `mana`, restricted or not (CR 106.1b).
fn mana_types_of(mana: &Mana) -> ManaTypeSet {
    let mut types = ManaTypeSet::EMPTY;
    for (_, amounts) in mana.amounts_by_class() {
        for (index, &amount) in amounts.iter().enumerate() {
            if amount > 0 {
                types.insert(ManaTypeSet::bit(index));
            }
        }
    }
    types
}

/// Whether a mana suffix has no effect during mana payment: empty, a
/// reflexive trigger (CR 603.12), or a delayed trigger other than
/// `TappedForMana`. Those only register a waiting trigger (CR 603.3).
pub(super) fn is_payment_inert_mana_suffix(suffix: &[Effect]) -> bool {
    suffix.is_empty()
        || matches!(suffix, [Effect::WhenYouDo { .. }])
        || matches!(
            suffix,
            [Effect::CreateDelayedTrigger { event, .. }]
                if !matches!(event, DelayedEvent::Whenever(condition) if condition.mana_tap().is_some())
        )
}

/// CR 605.3b. The sole trailing instruction tests this source after
/// removal. The source scan can price that departure from its own counters.
pub(crate) fn last_counter_sacrifice(suffix: &[Effect]) -> Option<CounterKind> {
    use crate::state::ability::{CompareOp, Condition, ObjectProperty};
    let [Effect::If {
        condition,
        then,
        otherwise,
    }] = suffix
    else {
        return None;
    };
    let Condition::Compare {
        left,
        op: CompareOp::Eq,
        right,
    } = condition.as_ref()
    else {
        return None;
    };
    let EffectValue::Property {
        of,
        property: ObjectProperty::Counters(kind),
        ..
    } = left.as_ref()
    else {
        return None;
    };
    (matches!(of.as_ref(), ObjectSelector::This)
        && matches!(right.as_ref(), EffectValue::Fixed(0))
        && otherwise.is_empty()
        && matches!(
            then.as_slice(),
            [Effect::Sacrifice {
                who: PlayerSelector::You,
                what: ObjectSelector::This,
                optional: false,
                exploit: false,
            }]
        ))
    .then_some(*kind)
}

/// Whether a mana suffix sacrifices its own source, including inside an
/// `Effect::If` branch (Gemstone Mine's "if there are no mining counters").
fn suffix_sacrifices_source(suffix: &[Effect]) -> bool {
    suffix.iter().any(|effect| match effect {
        Effect::Sacrifice {
            what: ObjectSelector::This,
            ..
        } => true,
        Effect::If {
            then, otherwise, ..
        } => suffix_sacrifices_source(then) || suffix_sacrifices_source(otherwise),
        _ => false,
    })
}

/// Bitset of which reachable `SpendingContext`s allow a `ManaRestriction`.
/// Inline `u64` covers up to 64 distinct reachable purposes without heap work;
/// `Wide` handles larger sets with no upper cap.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum PurposeMask {
    Inline(u64),
    Wide(Vec<u64>),
    Nongeneric,
}

impl PurposeMask {
    fn of(restriction: &ManaRestriction, purposes: &[SpendingContext]) -> Self {
        if *restriction == ManaRestriction::CannotPayGeneric {
            return Self::Nongeneric;
        }
        if purposes.len() <= 64 {
            let mut bits = 0_u64;
            for (index, purpose) in purposes.iter().enumerate() {
                if purpose.admits(Some(restriction), false) {
                    bits |= 1_u64 << index;
                }
            }
            Self::Inline(bits)
        } else {
            let mut words = vec![0_u64; purposes.len().div_ceil(64)];
            for (index, purpose) in purposes.iter().enumerate() {
                if purpose.admits(Some(restriction), false) {
                    words[index / 64] |= 1_u64 << (index % 64);
                }
            }
            Self::Wide(words)
        }
    }

    fn is_all(&self, count: usize) -> bool {
        match self {
            Self::Nongeneric => false,
            Self::Inline(bits) => {
                let all = if count >= 64 {
                    u64::MAX
                } else {
                    (1_u64 << count) - 1
                };
                *bits == all
            }
            Self::Wide(words) => {
                let full = count / 64;
                let rem = count % 64;
                words[..full].iter().all(|&word| word == u64::MAX)
                    && (rem == 0 || words[full] == (1_u64 << rem) - 1)
            }
        }
    }
}

/// Non-ordinary restricted classes on a feasibility-only `ProjectedMana`.
/// `ManaExpiry` and `SpendEffect` are stripped in feasibility search, so
/// unrestricted classes merge directly into `ProjectedMana.mana`. Inline
/// single-class storage avoids per-mode `Box` allocations for uniform
/// restricted sources such as `Secluded Courtyard` and `Hermitic Herbalist`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
enum ProjectedClasses {
    #[default]
    None,
    One(PurposeMask, [u8; 6]),
    Many(Box<[(PurposeMask, [u8; 6])]>),
}

/// Canonical `Mana` projected onto reachable spending purposes for pure
/// feasibility search (`PaymentSearch`). Unrestricted non-ordinary classes
/// (differing only in `ManaExpiry` or `SpendEffect`) and restrictions that
/// admit every reachable purpose merge into `mana`; remaining restrictions
/// merge by `PurposeMask`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
struct ProjectedMana {
    mana: [u8; 6],
    classes: ProjectedClasses,
}

/// Immutable choice list with a precomputed hash digest so search states,
/// obligations and projected outputs compare and hash in O(1).
#[derive(Debug)]
struct Choices<T>(Arc<ChoicesInner<T>>);

#[derive(Debug)]
struct ChoicesInner<T> {
    modes: Vec<T>,
    digest: u64,
}

impl<T> Clone for Choices<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T: std::hash::Hash> From<Vec<T>> for Choices<T> {
    fn from(modes: Vec<T>) -> Self {
        use std::hash::{Hash, Hasher};
        let mut hasher = FastHasher::default();
        modes.hash(&mut hasher);
        Self(Arc::new(ChoicesInner {
            modes,
            digest: hasher.finish(),
        }))
    }
}

impl<T> std::ops::Deref for Choices<T> {
    type Target = [T];
    fn deref(&self) -> &Self::Target {
        &self.0.modes
    }
}

impl<T: PartialEq> PartialEq for Choices<T> {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
            || (self.0.digest == other.0.digest && self.0.modes == other.0.modes)
    }
}

impl<T: Eq> Eq for Choices<T> {}

impl<T> std::hash::Hash for Choices<T> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        state.write_u64(self.0.digest);
    }
}

type ManaChoices = Choices<Mana>;
type ProjectedChoices = Choices<ProjectedMana>;

/// Projects `ManaRestriction`s onto the finite set of `SpendingContext`s
/// reachable in a payment query (pending obligations plus nonzero-cost mana
/// abilities), interning projected output choice lists so identically-usable
/// restricted sources compare in O(1).
struct PurposeProjection {
    purposes: Vec<SpendingContext>,
    masks: FastHashMap<ManaRestriction, PurposeMask>,
    choices: FastHashMap<ManaChoices, ProjectedChoices>,
    interned: FastHashSet<ProjectedChoices>,
}

impl PurposeProjection {
    fn for_model(
        model: &PaymentModel,
        obligations: &[Obligation],
        extra: &[SpendingContext],
    ) -> Self {
        let mut purposes = Vec::new();
        let mut push = |purpose: &SpendingContext| {
            if !purposes.contains(purpose) {
                purposes.push(purpose.clone());
            }
        };
        for purpose in extra {
            push(purpose);
        }
        for obligation in obligations {
            let cost = match obligation {
                Obligation::Pay { cost, .. } => cost,
                Obligation::Helped(helped) => &helped.cost,
                _ => continue,
            };
            if cost.mana_value > 0 {
                push(&cost.purpose);
            }
        }
        for source in model.sources.iter() {
            for ability in &source.abilities {
                if ability.cost.mana_value > 0 {
                    push(&ability.cost.purpose);
                }
            }
        }
        Self {
            purposes,
            masks: FastHashMap::default(),
            choices: FastHashMap::default(),
            interned: FastHashSet::default(),
        }
    }

    fn mask(&mut self, restriction: &ManaRestriction) -> PurposeMask {
        if let Some(mask) = self.masks.get(restriction) {
            return mask.clone();
        }
        let mask = PurposeMask::of(restriction, &self.purposes);
        self.masks.insert(restriction.clone(), mask.clone());
        mask
    }

    /// The restriction's bitset when it actually excludes at least one
    /// reachable spending purpose; `None` when `class` can spend everywhere
    /// in this query and therefore merges into ordinary `ProjectedMana.mana`.
    fn effective_mask(&mut self, class: &ManaClass) -> Option<PurposeMask> {
        let restriction = class.restriction.as_ref()?;
        let mask = self.mask(restriction);
        (!mask.is_all(self.purposes.len())).then_some(mask)
    }

    /// The single shared `ManaClass` when every mode carries exactly one class
    /// and all modes share it (e.g. restricted five-color lands).
    fn uniform_class(modes: &[Mana]) -> Option<&ManaClass> {
        let first = modes.first()?;
        let [(class, _)] = first.classes() else {
            return None;
        };
        modes[1..]
            .iter()
            .all(|m| matches!(m.classes(), [(other, _)] if other == class))
            .then_some(class)
    }

    fn project_mana(&mut self, mana: &Mana) -> ProjectedMana {
        let mut plain = mana.mana;
        let raw_classes = mana.classes();
        if raw_classes.is_empty() {
            return ProjectedMana {
                mana: plain,
                classes: ProjectedClasses::None,
            };
        }
        if let [(class, amounts)] = raw_classes {
            let classes = match self.effective_mask(class) {
                Some(mask) => ProjectedClasses::One(mask, *amounts),
                None => {
                    add_amounts(&mut plain, amounts);
                    ProjectedClasses::None
                }
            };
            return ProjectedMana {
                mana: plain,
                classes,
            };
        }
        let mut classes: Vec<(PurposeMask, [u8; 6])> = Vec::new();
        for (class, amounts) in raw_classes {
            let Some(mask) = self.effective_mask(class) else {
                add_amounts(&mut plain, amounts);
                continue;
            };
            match classes.binary_search_by(|(existing, _)| existing.cmp(&mask)) {
                Ok(index) => add_amounts(&mut classes[index].1, amounts),
                Err(index) => classes.insert(index, (mask, *amounts)),
            }
        }
        let classes = match classes.len() {
            0 => ProjectedClasses::None,
            1 => {
                let (mask, amounts) = classes.pop().unwrap();
                ProjectedClasses::One(mask, amounts)
            }
            _ => ProjectedClasses::Many(classes.into_boxed_slice()),
        };
        ProjectedMana {
            mana: plain,
            classes,
        }
    }

    fn project_choices(&mut self, raw: &ManaChoices) -> ProjectedChoices {
        if let Some(cached) = self.choices.get(raw) {
            return cached.clone();
        }
        let modes: Vec<ProjectedMana> = if let Some(uniform) = Self::uniform_class(raw) {
            match self.effective_mask(uniform) {
                Some(mask) => raw
                    .iter()
                    .map(|m| ProjectedMana {
                        mana: m.mana,
                        classes: ProjectedClasses::One(mask.clone(), m.classes()[0].1),
                    })
                    .collect(),
                None => raw
                    .iter()
                    .map(|m| {
                        let mut plain = m.mana;
                        add_amounts(&mut plain, &m.classes()[0].1);
                        ProjectedMana {
                            mana: plain,
                            classes: ProjectedClasses::None,
                        }
                    })
                    .collect(),
            }
        } else {
            raw.iter().map(|m| self.project_mana(m)).collect()
        };
        let candidate = ProjectedChoices::from(modes);
        let interned = if let Some(existing) = self.interned.get(&candidate) {
            existing.clone()
        } else {
            self.interned.insert(candidate.clone());
            candidate
        };
        self.choices.insert(raw.clone(), interned.clone());
        interned
    }

    /// Whether two sources have identical feasibility behavior, lazily
    /// constructing or borrowing a `PurposeProjection` only when non-ordinary
    /// outputs differ in raw representation (excluding `untapped`, which
    /// search canonicalizes in `PaymentResources`). `ManaExpiry` and
    /// `SpendEffect` never affect payment feasibility, so both `PaymentSearch`
    /// and `SourceClassCache` project through this single check.
    fn sources_equivalent<'a>(
        projection: impl FnOnce() -> Option<&'a mut PurposeProjection>,
        a: &ManaSource,
        b: &ManaSource,
        candidates: &[&ChosenCandidates],
    ) -> bool {
        if a.waterbend != b.waterbend
            || a.keyword != b.keyword
            || a.convoke_colors != b.convoke_colors
            || a.owed != b.owed
            || a.abilities.len() != b.abilities.len()
            || !candidates
                .iter()
                .all(|set| set.contains(&a.permanent) == set.contains(&b.permanent))
        {
            return false;
        }
        let mut fixed_pair = None;
        if a.fixed != b.fixed {
            let (Some(af), Some(bf)) = (&a.fixed, &b.fixed) else {
                return false;
            };
            if !mana_has_classes(af) && !mana_has_classes(bf) {
                return false;
            }
            fixed_pair = Some((af, bf));
        }
        let mut need_ability_proj = false;
        for (x, y) in a.abilities.iter().zip(&b.abilities) {
            if x.tap_source != y.tap_source
                || x.chosen != y.chosen
                || x.limited != y.limited
                || x.source_departure != y.source_departure
                || x.counter_cost != y.counter_cost
                || x.life_cost != y.life_cost
                || x.life_delta != y.life_delta
                || x.graveyard_exile != y.graveyard_exile
                || x.collect_evidence != y.collect_evidence
                || x.facts.forage != y.facts.forage
                || !((x.cost.mana_value == 0 && y.cost.mana_value == 0) || x.cost == y.cost)
                || x.outputs.len() != y.outputs.len()
            {
                return false;
            }
            if x.outputs != y.outputs {
                if !x.outputs.iter().any(mana_has_classes)
                    && !y.outputs.iter().any(mana_has_classes)
                {
                    return false;
                }
                need_ability_proj = true;
            }
        }
        if fixed_pair.is_none() && !need_ability_proj {
            return true;
        }
        let Some(proj) = projection() else {
            return false;
        };
        if let Some((af, bf)) = fixed_pair {
            if proj.project_mana(af) != proj.project_mana(bf) {
                return false;
            }
        }
        if need_ability_proj {
            for (x, y) in a.abilities.iter().zip(&b.abilities) {
                if x.outputs != y.outputs
                    && proj.project_choices(&x.outputs) != proj.project_choices(&y.outputs)
                {
                    return false;
                }
            }
        }
        true
    }
}

/// Memoizes a per-source feasibility answer across purpose-equivalent sources,
/// lazily building a `PurposeProjection` only when non-ordinary outputs differ
/// in raw representation. Callers still emit each source's own action.
struct SourceClassCache<'a, V, K = u8> {
    model: &'a PaymentModel<'a>,
    obligations: &'a [Obligation],
    extra: &'a [SpendingContext],
    candidates: Vec<&'a ChosenCandidates>,
    projection: Option<PurposeProjection>,
    classes: Vec<(usize, K, V)>,
    land_outputs: Option<&'a LandOutputs>,
}

impl<'a, V: Copy, K: Copy + Eq> SourceClassCache<'a, V, K> {
    fn new(
        model: &'a PaymentModel<'a>,
        obligations: &'a [Obligation],
        extra: &'a [SpendingContext],
    ) -> Self {
        Self {
            candidates: model.chosen_candidate_sets(
                obligations.iter().filter_map(Obligation::chosen_candidates),
            ),
            model,
            obligations,
            extra,
            projection: None,
            classes: Vec::new(),
            land_outputs: None,
        }
    }

    /// Cached value for an equivalent representative, or `None` if
    /// `source_index` starts a new equivalence class.
    fn get(&mut self, source_index: usize, key: K) -> Option<V> {
        self.get_matching(source_index, key, |_, _, _| true)
    }

    fn get_matching(
        &mut self,
        source_index: usize,
        key: K,
        interchangeable: impl Fn(usize, &ManaSource, &ManaSource) -> bool,
    ) -> Option<V> {
        let source = &self.model.sources[source_index];
        self.classes
            .iter()
            .find(|(rep_index, rep_key, _)| {
                let rep = &self.model.sources[*rep_index];
                rep.untapped == source.untapped
                    && *rep_key == key
                    && PurposeProjection::sources_equivalent(
                        || {
                            Some(self.projection.get_or_insert_with(|| {
                                PurposeProjection::for_model(
                                    self.model,
                                    self.obligations,
                                    self.extra,
                                )
                            }))
                        },
                        rep,
                        source,
                        &self.candidates,
                    )
                    && interchangeable(*rep_index, rep, source)
            })
            .map(|(_, _, value)| *value)
    }

    fn insert(&mut self, source_index: usize, key: K, value: V) {
        self.classes.push((source_index, key, value));
    }
}

fn add_amounts(dst: &mut [u8; 6], src: &[u8; 6]) {
    for (slot, &more) in dst.iter_mut().zip(src) {
        *slot = slot.saturating_add(more);
    }
}

fn mana_has_classes(mana: &Mana) -> bool {
    !mana.classes().is_empty()
}

fn obligation_has_classes(obligation: &Obligation) -> bool {
    matches!(obligation, Obligation::Output { choices, .. } if choices.iter().any(mana_has_classes))
}

fn state_has_classes(state: &PaymentSearchState) -> bool {
    mana_has_classes(&state.pool) || state.obligations.iter().any(obligation_has_classes)
}

fn model_has_classes(model: &PaymentModel) -> bool {
    model.sources.iter().any(|source| {
        source.fixed.as_ref().is_some_and(mana_has_classes)
            || source
                .abilities
                .iter()
                .any(|ability| ability.outputs.iter().any(mana_has_classes))
    })
}

/// What a payment may spend besides mana: life (the payer's actual total can
/// go below zero while paying for a spell) and graveyard cards, counted
/// because exiling any card is interchangeable.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct CostBudget {
    pub(super) life: i32,
    pub(super) cant_change: bool,
    pub(super) graveyard: u32,
    /// Library size while "if you would pay life while your library has at
    /// least that many cards, exile that many cards instead" applies
    /// (CR 614.1a, 118.11). A payment of `n` still needs `n` life to be offered
    /// but exiles `n` cards instead of spending it when `library >= n`.
    pub(super) library_for_life: Option<u32>,
}

impl CostBudget {
    pub(super) fn can_pay(self, amount: u32) -> bool {
        amount <= self.most_payable()
    }

    /// The largest single payment this budget can offer: never more than the
    /// life total (CR 119.4), even when exile pays it.
    pub(super) fn most_payable(self) -> u32 {
        if self.cant_change {
            0
        } else {
            self.life.max(0) as u32
        }
    }

    fn substitutions(
        self,
        cost: &ManaCost,
        colors: u8,
        owed: u32,
    ) -> impl Iterator<Item = LifePayment> + '_ {
        let can_substitute = (cost.has_phyrexian() || colors != 0)
            && self.can_pay(owed.saturating_add(LifePayment::LIFE));
        can_substitute
            .then_some(cost)
            .into_iter()
            .flat_map(move |cost| LifePayment::candidates(cost, colors))
    }

    fn owed_substitutions(
        self,
        obligations: &[Obligation],
        colors: u8,
    ) -> impl Iterator<Item = LifePayment> + '_ {
        let current = match obligations {
            [Obligation::Pay { cost, .. }, tail @ ..] => {
                let mut life = LifeCost::default();
                for owed in tail {
                    match owed {
                        Obligation::Pay { .. } => {}
                        Obligation::PayLife(cost) => life = life.plus(*cost),
                        Obligation::Output { life_cost, .. } => {
                            life = life.plus(*life_cost);
                            break;
                        }
                        _ => break,
                    }
                }
                Some((cost, life))
            }
            [Obligation::Helped(helped), ..] => Some((&helped.cost, helped.life)),
            _ => None,
        };
        current
            .into_iter()
            .flat_map(move |(cost, owed)| self.substitutions(cost, colors, owed.amount))
    }

    fn exile(self, count: u32) -> Option<Self> {
        Some(Self {
            graveyard: self.graveyard.checked_sub(count)?,
            ..self
        })
    }

    fn pay(self, amount: u32) -> Option<Self> {
        if !self.can_pay(amount) {
            return None;
        }
        Some(match self.library_for_life {
            Some(library) if library >= amount => Self {
                library_for_life: Some(library - amount),
                ..self
            },
            _ => Self {
                life: self.life - amount as i32,
                ..self
            },
        })
    }

    fn activate(self, cost: u32, delta: i32) -> Option<Self> {
        let paid = self.pay(cost)?;
        Some(Self {
            life: paid.life.saturating_add(delta),
            ..paid
        })
    }
}

/// Keep choice order for payment witnesses. Reservations share the same
/// membership index, but change which sources are available to pay.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct ChosenCandidates(Arc<CandidateList>);

#[derive(Debug, PartialEq, Eq, Hash)]
struct CandidateList {
    ordered: Vec<PermanentId>,
    membership: Vec<u64>,
}

impl From<Vec<PermanentId>> for ChosenCandidates {
    fn from(ordered: Vec<PermanentId>) -> Self {
        let mut membership = Vec::new();
        if ordered.len() >= 16 {
            let words = ordered.iter().map(|id| id.0 / 64).max().unwrap_or(0) + 1;
            // Sparse IDs must never allocate more than the list itself.
            if words <= ordered.len() {
                membership.resize(words, 0);
                for id in &ordered {
                    membership[id.0 / 64] |= 1 << (id.0 % 64);
                }
            }
        }
        Self(Arc::new(CandidateList {
            ordered,
            membership,
        }))
    }
}

impl ChosenCandidates {
    fn contains(&self, id: &PermanentId) -> bool {
        if self.0.membership.is_empty() {
            return self.0.ordered.contains(id);
        }
        self.0
            .membership
            .get(id.0 / 64)
            .is_some_and(|word| word & (1 << (id.0 % 64)) != 0)
    }

    fn iter(&self) -> std::slice::Iter<'_, PermanentId> {
        self.0.ordered.iter()
    }

    fn len(&self) -> usize {
        self.0.ordered.len()
    }
}

/// "Tap N untapped [predicate] you control" or "Sacrifice [another]
/// [predicate]" on a mana ability or an unpaid obligation.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct ChosenObjects {
    how: How,
    remaining: usize,
    candidates: ChosenCandidates,
}

impl ChosenObjects {
    fn can_pay_with(
        &self,
        source: &ManaSource,
        resources: &PaymentResources,
        index: usize,
    ) -> bool {
        resources.present[index]
            && match self.how {
                How::Sacrificed | How::Exiled => !source.owed,
                How::Tapped => resources.untapped[index],
                _ => unreachable!("mana object costs tap or remove permanents"),
            }
            && self.candidates.contains(&source.permanent)
    }

    fn after_paying(&self, index: usize, resources: &mut PaymentResources) -> Self {
        match self.how {
            How::Sacrificed | How::Exiled => resources.present[index] = false,
            How::Tapped => resources.untapped[index] = false,
            _ => unreachable!("mana object costs tap or remove permanents"),
        }
        Self {
            remaining: self.remaining - 1,
            ..self.clone()
        }
    }
}

/// One finite resource transition model. A source is reserved before its
/// upfront obligation, so filters cannot finance themselves or form seedless
/// cycles. Witnesses retain identities and concrete typed pool remainders.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Obligation<C = ManaChoices> {
    Pay {
        cost: ManaCost,
        taps: Taps,
    },
    /// Native help steps can change each other's eligibility and output.
    Helped(Box<HelpedCost>),
    Output {
        // Alternatives and candidate sets are immutable query payloads. Branches
        // and memo keys share them while keeping their own progress and pool.
        choices: C,
        life_cost: LifeCost,
        life_delta: i32,
    },
    PayLife(LifeCost),
    /// Cards a mana ability exiles from the payer's graveyard.
    Exile(u32),
    /// Distinct permanents a cost taps (untapped ones) or sacrifices.
    Choose(ChosenObjects),
}

impl Obligation {
    /// `cost`, paid only with mana.
    fn mana(cost: ManaCost) -> Self {
        Obligation::Pay {
            cost,
            taps: Taps::None,
        }
    }

    fn mana_only(obligations: &[Self]) -> Option<&ManaCost> {
        match obligations {
            [Self::Pay {
                cost,
                taps: Taps::None,
            }] => Some(cost),
            _ => None,
        }
    }

    fn mana_and_life(cost: &ManaCost, life: LifeCost) -> Vec<Self> {
        let mut obligations = vec![Self::mana(cost.clone())];
        obligations.extend(Self::life(life));
        obligations
    }

    fn life(cost: LifeCost) -> Option<Self> {
        (cost.amount > 0).then_some(Self::PayLife(cost))
    }

    /// A `{0}` payment, which every board can make without a source.
    fn owes_nothing(&self) -> bool {
        matches!(self, Self::Pay { cost, .. } if cost.mana_value == 0 && cost.x == 0)
    }
}

impl<C> Obligation<C> {
    fn chosen_candidates(&self) -> Option<&ChosenCandidates> {
        match self {
            Self::Choose(choice) => Some(&choice.candidates),
            _ => None,
        }
    }

    fn map_choices<D>(&self, f: impl FnOnce(&C) -> D) -> Obligation<D> {
        match self {
            Self::Pay { cost, taps } => Obligation::Pay {
                cost: cost.clone(),
                taps: *taps,
            },
            Self::Helped(_) => unreachable!("pure search receives lowered help tiers"),
            Self::Output {
                choices,
                life_cost,
                life_delta,
            } => Obligation::Output {
                choices: f(choices),
                life_cost: *life_cost,
                life_delta: *life_delta,
            },
            Self::PayLife(amount) => Obligation::PayLife(*amount),
            Self::Exile(count) => Obligation::Exile(*count),
            Self::Choose(choice) => Obligation::Choose(choice.clone()),
        }
    }
}

/// Which untapped artifacts and creatures may pay a `Pay` obligation's
/// generic mana or fixed-color pips by tapping instead of with mana.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Taps {
    /// None: the cost is paid with mana.
    None,
    /// A creature may pay a fixed-color pip matching one of its colors.
    Convoke,
    /// Those the cost's convoke or improvise names (`ManaSource::keyword`).
    Keyword,
    /// Any of them: a waterbend cost (`ManaSource::waterbend`).
    Any,
}

impl Taps {
    fn convoke_pips(self, cost: &ManaCost) -> ManaTypeSet {
        let mut colors = ManaTypeSet::EMPTY;
        if self == Self::Convoke {
            for &pair in &cost.hybrid {
                colors.insert(ManaTypeSet::hybrid(pair));
            }
            for (color, &pips) in cost.cost[..Color::Colorless as usize].iter().enumerate() {
                if pips > 0 || cost.phyrexian[color] > 0 {
                    colors.insert(ManaTypeSet::bit(color));
                }
            }
        }
        colors
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ManaSource {
    permanent: PermanentId,
    object: ObjectId,
    untapped: bool,
    fixed: Option<Mana>,
    abilities: Vec<ManaActivation>,
    /// An untapped artifact or creature, whose tap can pay {1} of a
    /// waterbend cost.
    waterbend: bool,
    /// Whether the cost being paid lets this tap pay any of its generic
    /// mana (convoke, improvise; `Game::mark_help_taps`).
    keyword: bool,
    convoke_colors: ManaTypeSet,
    /// Owed to a cost that taps it or makes it leave, so no mana ability may
    /// sacrifice it (CR 601.2h).
    owed: bool,
}

impl ManaSource {
    /// Permanents this source can remove to produce mana.
    fn departures(&self) -> impl Iterator<Item = PermanentId> + '_ {
        self.abilities.iter().flat_map(|ability| {
            let source = ability.source_departure.map(|_| self.permanent);
            let chosen = ability
                .chosen
                .iter()
                .filter(|cost| matches!(cost.how, How::Sacrificed | How::Exiled))
                .flat_map(|cost| cost.candidates.iter().copied());
            source.into_iter().chain(chosen)
        })
    }

    fn reserve_tap(&mut self) {
        self.untapped = false;
        self.fixed = None;
        self.waterbend = false;
        self.keyword = false;
        self.convoke_colors = ManaTypeSet::EMPTY;
    }

    fn direct_tap(&self, cost: &ManaCost, taps: Taps) -> DirectTap<'_> {
        let output = self
            .fixed
            .as_ref()
            .filter(|_| self.untapped && cost.purpose.allows_mana());
        DirectTap {
            permanent: self.permanent,
            output,
            mana: output.map_or(0, |output| output.usable_total(cost).into()),
            waterbend: self.untapped && self.pays_by_tap(taps),
        }
    }

    /// Whether this source's own tap can pay part of a cost, `waterbend`
    /// saying whether the cost takes waterbend taps.
    fn pays_tapped(&self, waterbend: bool) -> bool {
        self.untapped
            && (self.fixed.is_some()
                || self.abilities.iter().any(|ability| ability.tap_source)
                || waterbend && self.waterbend
                || self.keyword
                || self.convoke_colors != ManaTypeSet::EMPTY)
    }

    fn same_payment_profile(&self, other: &Self) -> bool {
        self.fixed == other.fixed
            && self.abilities == other.abilities
            && self.waterbend == other.waterbend
            && self.keyword == other.keyword
            && self.convoke_colors == other.convoke_colors
            && self.owed == other.owed
    }

    /// Whether tapping this source may pay {1} of an obligation that `taps`
    /// may pay.
    fn pays_by_tap(&self, taps: Taps) -> bool {
        match taps {
            Taps::None | Taps::Convoke => false,
            Taps::Keyword => self.keyword,
            Taps::Any => self.waterbend,
        }
    }
}

/// One representative output of a useful tap. A determined payment keeps
/// the first members of each interchangeable class in battlefield order so
/// two residual costs can compare counts and spend effects directly.
#[derive(Clone, Copy)]
struct UsefulTap<'a> {
    source: &'a ManaSource,
    output: &'a Mana,
}

/// Index one payment's sources in battlefield order. A creature may also
/// pay for another permanent's mana ability (e.g. Springleaf Drum).
pub(super) struct TeamworkSources<'a> {
    sources: &'a [ManaSource],
    positions: FastHashMap<PermanentId, usize>,
    chosen_by: FastHashMap<PermanentId, Vec<usize>>,
    waterbend: bool,
    stateful: bool,
}

impl TeamworkSources<'_> {
    fn source(&self, id: PermanentId) -> Option<&ManaSource> {
        self.positions.get(&id).map(|&index| &self.sources[index])
    }

    fn competes(&self, id: PermanentId) -> bool {
        self.stateful
            || self.chosen_by.contains_key(&id)
            || self
                .source(id)
                .is_some_and(|s| s.pays_tapped(self.waterbend))
    }
}

/// What one creature's tap takes from the mana that could pay a spell.
pub(super) struct TapUse {
    /// Position of an earlier creature of equal power whose tap takes the same.
    pub like: Option<usize>,
    /// Whether the tap takes no mana.
    pub free: bool,
}

enum PaymentTaps<'a> {
    Determined(Vec<UsefulTap<'a>>),
    Choose(Vec<Action>),
}

#[derive(Clone, Copy, Default)]
struct TapOptions {
    fixed_payable: bool,
    explicit: bool,
    other_choice: bool,
    need_taps: bool,
}

/// Each land can supply one of its types once. ChosenCandidates owns the order.
type LandOutputs = FastHashMap<PermanentId, ManaTypeSet>;

#[derive(Clone, Debug, PartialEq, Eq)]
struct ManaActivation {
    kind: ManaActivationKind,
    /// An unrestricted-use tap with no other costs, effects or triggered output choice.
    automatic: bool,
    tap_source: bool,
    /// Distinct other permanents the activation taps or sacrifices.
    chosen: Option<ChosenObjects>,
    repeat_outputs: Option<Arc<LandOutputs>>,
    limited: bool,
    source_departure: Option<How>,
    counter_cost: Option<ManaCounterCost>,
    cost: ManaCost,
    outputs: ManaChoices,
    life_cost: u32,
    life_delta: i32,
    /// Cards the activation exiles from its controller's graveyard.
    graveyard_exile: u32,
    collect_evidence: Option<u16>,
    facts: ActivationFacts,
}

/// The permanents a mana ability's tap cost may choose, when it has enough.
fn tapped_by_cost(ability: &ManaActivation) -> Option<&ChosenObjects> {
    ability.chosen.as_ref().filter(|chosen| {
        chosen.how == How::Tapped && chosen.candidates.len() >= chosen.remaining as usize
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ManaActivationKind {
    FixedTap,
    Activated(usize),
}

impl ManaActivationKind {
    fn step(self, permanent: PermanentId) -> PaymentStep {
        match self {
            Self::FixedTap => PaymentStep::Fixed(permanent),
            Self::Activated(index) => PaymentStep::Activate(permanent, index),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ManaCounterCost {
    kind: CounterKind,
    amount: u16,
    available: i32,
}

impl ManaActivation {
    fn obligations(&self) -> Vec<Obligation> {
        let mut obligations = Vec::new();
        if let Some(chosen) = self.chosen.as_ref().filter(|chosen| chosen.remaining > 0) {
            obligations.push(Obligation::Choose(chosen.clone()));
        }
        if self.graveyard_exile > 0 {
            obligations.push(Obligation::Exile(self.graveyard_exile));
        }
        obligations.push(Obligation::mana(self.cost.clone()));
        obligations.push(Obligation::Output {
            choices: self.outputs.clone(),
            life_cost: self.life_cost.into(),
            life_delta: self.life_delta,
        });
        obligations
    }

    fn affects_life(&self) -> bool {
        self.life_delta != 0 || self.facts.life
    }

    fn is_bare_tap(&self) -> bool {
        !self.facts.chooses_graveyard()
            && self.tap_source
            && self.cost.mana_value == 0
            && self.chosen.is_none()
            && self.source_departure.is_none()
            && !self.limited
            && self.counter_cost.is_none()
            && self.life_cost == 0
    }

    fn max_net(&self) -> u64 {
        let mana = self
            .cost
            .mana_value
            .saturating_sub(self.cost.phyrexian_pips());
        max_output(&self.outputs).saturating_sub(u64::from(mana))
    }
}

fn max_output(choices: &[Mana]) -> u64 {
    u64::from(choices.iter().map(Mana::total).max().unwrap_or(0))
}

/// Optimistic color upper bound and maximum single-mode usable total over
/// `outputs`, projected onto one spending purpose. Maxima are taken within
/// each allowed class *before* combining classes so two modes with different
/// classes both contribute to the bound.
fn optimistic_supply(outputs: &[Mana], supply: &mut PurposeSupply) -> ([u8; 6], u64) {
    if !supply.purpose.allows_mana() {
        return ([0; 6], 0);
    }
    let mut upper = [0_u8; 6];
    let mut max_usable = 0_u64;
    let mut has_classes = false;
    let single = outputs.len() == 1;
    for output in outputs {
        let mut mode_usable = 0_u64;
        for (amount, more) in upper.iter_mut().zip(output.mana) {
            *amount = (*amount).max(more);
            mode_usable += u64::from(more);
        }
        for (class, amounts) in output.classes() {
            has_classes = true;
            if supply.allows(class) {
                for (amount, &more) in upper.iter_mut().zip(amounts) {
                    mode_usable += u64::from(more);
                    if single {
                        *amount = amount.saturating_add(more);
                    }
                }
            }
        }
        max_usable = max_usable.max(mode_usable);
    }
    if single || !has_classes {
        return (upper, max_usable);
    }
    for (index, output) in outputs.iter().enumerate() {
        for (class, _) in output.classes() {
            if !supply.allows(class)
                || outputs[..index]
                    .iter()
                    .any(|previous| previous.classes().iter().any(|(seen, _)| seen == class))
            {
                continue;
            }
            let mut amounts = [0_u8; 6];
            for mode in &outputs[index..] {
                for (amount, more) in amounts.iter_mut().zip(mode.class_of(class)) {
                    *amount = (*amount).max(more);
                }
            }
            for (amount, more) in upper.iter_mut().zip(amounts) {
                *amount = amount.saturating_add(more);
            }
        }
    }
    (upper, max_usable)
}

/// Reserve incompatible uses, not the whole object. A tapped mana creature
/// can still be sacrificed later, but an announced tap cannot be spent twice.
#[derive(Clone, Copy)]
enum SourceReservation {
    Tapped(PermanentId),
    Counters {
        permanent: PermanentId,
        kind: CounterKind,
        amount: i32,
    },
    Owed {
        permanent: PermanentId,
        tap: bool,
        leaves: bool,
    },
}

impl SourceReservation {
    /// `permanent` is tapped for something other than mana.
    fn tap(permanent: PermanentId) -> Self {
        Self::Tapped(permanent)
    }

    /// `permanent` is owed to a cost that taps it or makes it leave. Either
    /// way it cannot also leave to pay another cost.
    fn owed(permanent: PermanentId, tap: bool, leaves: bool) -> Self {
        Self::Owed {
            permanent,
            tap,
            leaves,
        }
    }

    fn mana_activation(
        permanent: PermanentId,
        tap: bool,
        leaves: bool,
        remove_counters: Option<(CounterKind, u16)>,
    ) -> impl Iterator<Item = Self> {
        let counters = remove_counters
            .filter(|&(_, amount)| amount > 0)
            .map(|(kind, amount)| Self::Counters {
                permanent,
                kind,
                amount: i32::from(amount),
            });
        [Some(Self::owed(permanent, tap, leaves)), counters]
            .into_iter()
            .flatten()
    }

    fn permanent(self) -> PermanentId {
        match self {
            Self::Tapped(permanent)
            | Self::Owed { permanent, .. }
            | Self::Counters { permanent, .. } => permanent,
        }
    }

    fn taps(self) -> bool {
        matches!(self, Self::Tapped(_) | Self::Owed { tap: true, .. })
    }

    fn leaves(self) -> bool {
        matches!(self, Self::Owed { leaves: true, .. })
    }

    fn holds_in_place(self) -> bool {
        matches!(self, Self::Owed { tap: true, .. } | Self::Counters { .. }) || self.leaves()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "benchmark", derive(serde::Serialize))]
enum PaymentStep {
    Fixed(PermanentId),
    Activate(PermanentId, usize),
    ActivateCard(ObjectId, usize),
    Spend,
    Output(usize),
    Waterbend(PermanentId),
    Convoke(PermanentId),
    /// Select a permanent a cost taps or sacrifices.
    Choose(ObjectId),
    PayLife(LifePayment),
    PayLifeToAddMana,
}

/// The next payment query expected after a fixed tap in this tick.
pub(super) struct PaymentCompletion {
    player: PlayerId,
    cost: ManaCost,
    pool: Mana,
    life: CostBudget,
    life_colors: u8,
    sources: Arc<Vec<ManaSource>>,
    tapped: PermanentId,
    remaining: std::vec::IntoIter<PaymentStep>,
}

impl PaymentStep {
    fn action(&self, player: PlayerId) -> Option<Action> {
        match self {
            Self::PayLifeToAddMana => Some(Action::PayLifeToAddMana { player }),
            Self::Fixed(permanent) => Some(Action::TapForMana {
                player,
                permanent: *permanent,
            }),
            Self::ActivateCard(object, ability_index) => Some(Action::ActivateCardAbility {
                player,
                object: *object,
                ability_index: *ability_index,
            }),
            Self::Activate(permanent, ability_index) => Some(Action::ActivateAbility {
                player,
                permanent: *permanent,
                ability_index: *ability_index,
            }),
            Self::Choose(object) => Some(Action::SelectCard {
                player,
                object: *object,
            }),
            Self::Output(mode) => Some(Action::ChooseMode {
                player,
                mode: *mode,
            }),
            Self::Waterbend(permanent) => Some(Action::WaterbendTap {
                player,
                permanent: *permanent,
            }),
            Self::PayLife(payment) => Some(payment.action(player)),
            Self::Convoke(_) | Self::Spend => None,
        }
    }
}

/// Optimistic extra production from a shared graveyard. For each bound
/// independently, take the best outputs first. Mixed fees can only reduce
/// the number of activations below the count allowed by the cheapest fee.
struct GraveyardSupply<T> {
    capacity: u64,
    outputs: Vec<(T, u64)>,
}

impl<T> GraveyardSupply<T> {
    fn new() -> Self {
        Self {
            capacity: 0,
            outputs: Vec::new(),
        }
    }

    fn add(&mut self, capacity: u32, uses: u64, output: T) {
        if capacity != 0 {
            self.capacity = self.capacity.max(u64::from(capacity));
            self.outputs.push((output, uses.min(u64::from(capacity))));
        }
    }

    fn total(&mut self, units: impl Fn(&T) -> u64) -> u64 {
        self.outputs
            .sort_unstable_by_key(|(output, _)| std::cmp::Reverse(units(output)));
        let mut remaining = self.capacity;
        let mut total = 0;
        for (output, uses) in &self.outputs {
            let count = (*uses).min(remaining);
            total += units(output) * count;
            remaining -= count;
            if remaining == 0 {
                break;
            }
        }
        total
    }
}

/// A source's presence, untapped resource and per-ability limited uses are
/// independent. A tapped source can still pay a sacrifice cost; a repeatable
/// ability can consume other objects without consuming its own source.
#[derive(Clone, Debug, PartialEq, Eq)]
struct PaymentResources {
    present: Vec<bool>,
    untapped: Vec<bool>,
    /// Per-source bitmasks for limited abilities (`ability < 64`). Empty until
    /// the first limited use, so ordinary transitions allocate nothing.
    used_masks: Vec<u64>,
    /// Counters removed so far as activation costs (CR 602.2), by source and
    /// kind, sorted. Empty until the first removal, so counter-free payments
    /// allocate nothing; abilities of one kind on one source share its pool.
    removed: Vec<(usize, CounterKind, u32)>,
}

impl std::hash::Hash for PaymentResources {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        fn hash_bits<H: std::hash::Hasher>(bits: &[bool], state: &mut H) {
            state.write_usize(bits.len());
            for chunk in bits.chunks(64) {
                let mut word = 0_u64;
                for (bit, &flag) in chunk.iter().enumerate() {
                    word |= u64::from(flag) << bit;
                }
                state.write_u64(word);
            }
        }
        hash_bits(&self.present, state);
        hash_bits(&self.untapped, state);
        state.write_usize(self.used_masks.len());
        for &mask in &self.used_masks {
            state.write_u64(mask);
        }
        self.removed.hash(state);
    }
}

impl PaymentResources {
    #[inline]
    fn used_mask(&self, source: usize) -> u64 {
        self.used_masks.get(source).copied().unwrap_or(0)
    }

    #[inline]
    fn is_used(&self, source: usize, ability: usize) -> bool {
        self.used_masks.get(source).is_some_and(|&mask| {
            assert!(ability < 64, "source has >= 64 activated mana abilities");
            mask & (1_u64 << ability) != 0
        })
    }

    /// Counters of `kind` already removed from `source`.
    fn removed_counters(&self, source: usize, kind: CounterKind) -> u32 {
        self.removed_from(source)
            .find(|&(k, _)| k == kind)
            .map_or(0, |(_, amount)| amount)
    }

    fn removed_from(&self, source: usize) -> impl Iterator<Item = (CounterKind, u32)> + '_ {
        let start = self.removed.partition_point(|&(s, ..)| s < source);
        self.removed[start..]
            .iter()
            .take_while(move |&&(s, ..)| s == source)
            .map(|&(_, kind, amount)| (kind, amount))
    }

    #[inline]
    fn source_state(&self, index: usize) -> (bool, bool, u64) {
        (
            self.present[index],
            self.untapped[index],
            self.used_mask(index),
        )
    }

    fn remove_counters(&mut self, source: usize, kind: CounterKind, amount: u16) {
        let at = self
            .removed
            .partition_point(|&(s, k, _)| (s, k) < (source, kind));
        match self.removed.get_mut(at) {
            Some((s, k, total)) if (*s, *k) == (source, kind) => *total += u32::from(amount),
            _ => self.removed.insert(at, (source, kind, u32::from(amount))),
        }
    }

    /// Order interchangeable sources by all resources left to spend.
    #[inline]
    fn cmp_source(&self, a: usize, b: usize) -> std::cmp::Ordering {
        self.source_state(a)
            .cmp(&self.source_state(b))
            .then_with(|| self.removed_from(a).cmp(self.removed_from(b)))
    }

    fn use_ability(&mut self, source: usize, ability: usize) {
        assert!(ability < 64, "source has >= 64 activated mana abilities");
        if self.used_masks.is_empty() {
            self.used_masks.resize(self.present.len(), 0);
        }
        self.used_masks[source] |= 1_u64 << ability;
    }
}

/// Source contributions still needed after pooled mana and pending outputs.
struct PaymentDemand {
    purposes: Vec<usize>,
    usable_needed: u64,
    net_needed: u64,
    convoke_pips: ManaTypeSet,
}

#[derive(Default)]
struct OutputSupply {
    upper: [u8; 6],
    max_usable: u64,
    max_net: u64,
}

impl OutputSupply {
    fn units(&self) -> (u64, u64) {
        (self.max_usable, self.max_net)
    }
}

struct SourceSupply {
    fixed: OutputSupply,
    abilities: std::ops::Range<usize>,
}

/// Per-`SpendingContext` supply memo for one `PaymentSearch`: caches
/// `ManaRestriction::allows` and each immutable source/ability's optimistic
/// color and usable-total bounds.
struct PurposeSupply {
    purpose: SpendingContext,
    allows: FastHashMap<ManaRestriction, bool>,
    sources: Vec<SourceSupply>,
    abilities: Vec<OutputSupply>,
}

impl PurposeSupply {
    fn allows(&mut self, class: &ManaClass) -> bool {
        let Some(restriction) = &class.restriction else {
            return self.purpose.allows_mana();
        };
        if let Some(&allowed) = self.allows.get(restriction) {
            return allowed;
        }
        let allowed = self.purpose.admits(Some(restriction), false);
        self.allows.insert(restriction.clone(), allowed);
        allowed
    }

    fn allows_cached(&self, class: &ManaClass) -> bool {
        class
            .restriction
            .as_ref()
            .and_then(|r| self.allows.get(r))
            .copied()
            .unwrap_or_else(|| class.allows(&self.purpose))
    }

    fn abilities_of(&self, source: usize) -> &[OutputSupply] {
        &self.abilities[self.sources[source].abilities.clone()]
    }

    fn output_supply(&mut self, outputs: &[Mana], max_net: u64) -> OutputSupply {
        let (upper, max_usable) = optimistic_supply(outputs, self);
        OutputSupply {
            upper,
            max_usable,
            max_net,
        }
    }

    fn build(model: &PaymentModel, purpose: &SpendingContext) -> Self {
        let mut supply = Self {
            purpose: purpose.clone(),
            allows: FastHashMap::default(),
            sources: Vec::with_capacity(model.sources.len()),
            abilities: Vec::new(),
        };
        for source in model.sources.iter() {
            let fixed = source
                .fixed
                .as_ref()
                .map(|mana| {
                    supply.output_supply(std::slice::from_ref(mana), u64::from(mana.total()))
                })
                .unwrap_or_default();
            let start = supply.abilities.len();
            for ability in &source.abilities {
                let output = supply.output_supply(&ability.outputs, ability.max_net());
                supply.abilities.push(output);
            }
            supply.sources.push(SourceSupply {
                fixed,
                abilities: start..supply.abilities.len(),
            });
        }
        supply
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct SearchState<M = Mana, C = ManaChoices> {
    resources: PaymentResources,
    pool: M,
    life: CostBudget,
    obligations: Vec<Obligation<C>>,
    /// Fixed-source budget until the first Spend, or zero after a spend starts.
    prefix: Option<usize>,
    /// CR 601.2g-h: once a cost tap (waterbend/convoke) is taken, mana abilities
    /// may no longer be activated, so a permanent tapped for cost is not also
    /// sacrificed or tapped for mana.
    mana_abilities_closed: bool,
}

type PaymentSearchState = SearchState;

type ProjectedSearchState = SearchState<ProjectedMana, ProjectedChoices>;

impl PaymentSearchState {
    fn with_resources(&self, resources: PaymentResources) -> Self {
        Self {
            resources,
            pool: self.pool.clone(),
            life: self.life,
            obligations: self.obligations.clone(),
            prefix: self.prefix,
            mana_abilities_closed: self.mana_abilities_closed,
        }
    }
}

/// Equivalence and purpose-projection state allocated only once a search
/// grows past `PaymentSearch::GROWTH`, keeping ordinary small searches small
/// on the stack and free of extra table setup/teardown.
///
/// While `projection` is `Some` (any non-ordinary `ManaClass` present), every
/// visited state routes into `projected_visited` so unrestricted classed mana
/// collapses with ordinary mana; otherwise states stay in `PaymentSearch::visited`.
struct SearchEquivalence {
    groups: Vec<Vec<usize>>,
    /// Equivalence group index per source (`u32::MAX` for singletons).
    source_group: Vec<u32>,
    projection: Option<PurposeProjection>,
    projected_visited: FastHashSet<ProjectedSearchState>,
    order_buf: Vec<usize>,
}

impl SearchEquivalence {
    /// Whether an earlier sibling in the same equivalence group with identical
    /// resource state was already tried and failed in the current ascending
    /// source loop. Preserves the first concrete witness in source order
    /// because `prev < index` is always tried first.
    #[inline]
    fn has_tried_sibling(&self, resources: &PaymentResources, index: usize) -> bool {
        let Some(&group_id) = self.source_group.get(index) else {
            return false;
        };
        if group_id == u32::MAX {
            return false;
        }
        self.groups[group_id as usize]
            .iter()
            .take_while(|&&prev| prev < index)
            .any(|&prev| resources.cmp_source(prev, index).is_eq())
    }

    /// Sort interchangeable source groups in `resources`. Returns `None` when
    /// every group is already in non-decreasing order so the caller avoids
    /// cloning the state.
    fn canonical_resources(&mut self, resources: &PaymentResources) -> Option<PaymentResources> {
        let mut permuted: Option<PaymentResources> = None;
        let has_masks = !resources.used_masks.is_empty();
        for group in &self.groups {
            // Source-order success usually consumes an already sorted prefix.
            // Permute only for branches that need one.
            if group
                .windows(2)
                .all(|pair| resources.cmp_source(pair[0], pair[1]) != std::cmp::Ordering::Greater)
            {
                continue;
            }
            self.order_buf.clear();
            self.order_buf.extend_from_slice(group);
            self.order_buf
                .sort_unstable_by(|&a, &b| resources.cmp_source(a, b));
            let dst = permuted.get_or_insert_with(|| resources.clone());
            for (&to, &from) in group.iter().zip(self.order_buf.iter()) {
                dst.present[to] = resources.present[from];
                dst.untapped[to] = resources.untapped[from];
                if has_masks {
                    dst.used_masks[to] = resources.used_masks[from];
                }
            }
            // Move each permuted source's removed counters to its new slot.
            if !resources.removed.is_empty() {
                dst.removed.retain(|&(s, ..)| !group.contains(&s));
                for (&to, &from) in group.iter().zip(self.order_buf.iter()) {
                    dst.removed
                        .extend(resources.removed_from(from).map(|(k, n)| (to, k, n)));
                }
                dst.removed.sort_unstable_by_key(|&(s, k, _)| (s, k));
            }
        }
        permuted
    }

    /// Insert `state` into `projected_visited` when feasibility projection is
    /// active (any non-ordinary `ManaClass` present in the query). Routes every
    /// state while active so unrestricted classed mana collapses with ordinary
    /// mana into one table; returns `None` when projection is inactive so
    /// ordinary-only searches stay in exact `visited`.
    fn insert_projected(&mut self, state: &PaymentSearchState) -> Option<bool> {
        if self.projection.is_none() {
            return None;
        }
        let resources = self
            .canonical_resources(&state.resources)
            .unwrap_or_else(|| state.resources.clone());
        let projection = self.projection.as_mut().unwrap();
        let pool = projection.project_mana(&state.pool);
        let obligations = state
            .obligations
            .iter()
            .map(|obligation| obligation.map_choices(|c| projection.project_choices(c)))
            .collect();
        Some(self.projected_visited.insert(ProjectedSearchState {
            resources,
            pool,
            life: state.life,
            obligations,
            prefix: state.prefix,
            mana_abilities_closed: state.mana_abilities_closed,
        }))
    }
}

/// Live branch state held during `witness`: shared in `Arc` when inserted
/// unmodified into `PaymentSearch::visited`, and kept unboxed on the stack when
/// resources are permuted or projected into `SearchEquivalence::projected_visited`.
enum LiveState {
    Owned(PaymentSearchState),
    Shared(Arc<PaymentSearchState>),
}

impl std::ops::Deref for LiveState {
    type Target = PaymentSearchState;
    #[inline]
    fn deref(&self) -> &Self::Target {
        match self {
            Self::Owned(state) => state,
            Self::Shared(state) => state,
        }
    }
}

/// Which transitions may be automatic at the caller's current boundary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SourcePolicy {
    All,
    ManaOnly,
    FixedOnly,
    AutomaticPrefix,
}

impl SourcePolicy {
    fn allows_activations(self) -> bool {
        matches!(self, Self::All | Self::ManaOnly)
    }

    fn allows_life(self) -> bool {
        matches!(self, Self::All | Self::AutomaticPrefix)
    }
}

/// Memoize feasibility modulo interchangeable resources, but never rewrite the
/// live state or a returned witness. The first concrete DFS path still wins.
///
/// Ordinary plans expand a handful of states, so a search starts with exact
/// identity keys and only the root's color-set check. Once it has expanded
/// `GROWTH` states it classifies the interchangeable sources once (projecting
/// `ManaRestriction`s onto the reachable `SpendingContext`s), re-keys what it
/// visited and from then on canonicalizes every key and applies the color-set
/// bound to every state. Both protections only reject states with no witness,
/// so when they start does not change the path returned.
#[derive(Default)]
struct PaymentSearch {
    /// Chosen-object sets of the root obligations; with the abilities' own sets
    /// they decide which sources are interchangeable.
    root_chosen: Vec<ChosenCandidates>,
    /// Exact visited states (all states before `GROWTH`, and restriction-free
    /// canonical states after `GROWTH`).
    visited: FastHashSet<Arc<PaymentSearchState>>,
    /// Allocated once the search reaches `GROWTH`.
    equivalence: Option<Box<SearchEquivalence>>,
    /// Per-purpose supply and restriction-allowance memos for this search.
    /// Populated on the first branching state before any nonzero `Pay` pops,
    /// so it already holds every root nonzero spending context at `GROWTH`.
    purposes: Vec<PurposeSupply>,
    #[cfg(test)]
    max_states: Option<usize>,
    /// Reference search for tests: skip the color-set bound.
    #[cfg(test)]
    total_bound_only: bool,
    #[cfg(test)]
    gross_bound_only: bool,
}

impl PaymentSearch {
    /// Visited states after which a search pays for source classes and the
    /// per-state color-set bound.
    const GROWTH: usize = 16;

    fn new(obligations: &[Obligation]) -> Self {
        Self {
            root_chosen: obligations
                .iter()
                .filter_map(Obligation::chosen_candidates)
                .cloned()
                .collect(),
            ..Default::default()
        }
    }

    #[cfg(test)]
    fn identity_only(gross_bound_only: bool, max_states: usize) -> Self {
        Self {
            equivalence: Some(Box::new(SearchEquivalence {
                groups: Vec::new(),
                source_group: Vec::new(),
                projection: None,
                projected_visited: FastHashSet::default(),
                order_buf: Vec::new(),
            })),
            gross_bound_only,
            max_states: Some(max_states),
            ..Default::default()
        }
    }

    #[cfg(test)]
    fn visited_len(&self) -> usize {
        self.visited.len()
            + self
                .equivalence
                .as_deref()
                .map_or(0, |eq| eq.projected_visited.len())
    }

    fn visited_is_empty(&self) -> bool {
        self.visited.is_empty()
            && self
                .equivalence
                .as_deref()
                .is_none_or(|eq| eq.projected_visited.is_empty())
    }

    fn clear_visited(&mut self) {
        self.visited.clear();
        if let Some(eq) = self.equivalence.as_deref_mut() {
            eq.projected_visited.clear();
        }
    }

    /// Whether the color-set bound applies to the state about to be checked:
    /// at the root, and everywhere once the search has grown.
    fn bounds_colors(&self) -> bool {
        self.visited_is_empty() || self.equivalence.is_some()
    }

    #[cfg(test)]
    fn groups(&mut self, model: &PaymentModel) -> Vec<Vec<usize>> {
        self.groups_for(model, &[])
    }

    #[cfg(test)]
    fn groups_for(&mut self, model: &PaymentModel, obligations: &[Obligation]) -> Vec<Vec<usize>> {
        let project = model_has_classes(model) || obligations.iter().any(obligation_has_classes);
        let eq = self.classify_sources(model, obligations, project);
        let groups = eq.groups.clone();
        self.equivalence = Some(Box::new(eq));
        groups
    }

    #[inline]
    fn has_tried_sibling(&self, resources: &PaymentResources, index: usize) -> bool {
        self.equivalence
            .as_deref()
            .is_some_and(|eq| eq.has_tried_sibling(resources, index))
    }

    fn classify_sources(
        &self,
        model: &PaymentModel,
        obligations: &[Obligation],
        project: bool,
    ) -> SearchEquivalence {
        // Membership in every possible counted-tap set is part of identity:
        // equal mana producers need not be equal candidates for a saved cost.
        let candidates = model.chosen_candidate_sets(&self.root_chosen);
        let mut projection = project.then(|| {
            let extra: Vec<SpendingContext> = self
                .purposes
                .iter()
                .map(|entry| entry.purpose.clone())
                .collect();
            PurposeProjection::for_model(model, obligations, &extra)
        });
        // Most boards have few duplicates. Do not allocate a member vector
        // for every singleton just to discard it after classification.
        let mut representatives: Vec<(usize, Option<usize>)> = Vec::new();
        let mut groups: Vec<Vec<usize>> = Vec::new();
        for (index, source) in model.sources.iter().enumerate() {
            let equivalent = representatives.iter_mut().find(|(representative, _)| {
                let other = &model.sources[*representative];
                PurposeProjection::sources_equivalent(
                    || projection.as_mut(),
                    source,
                    other,
                    &candidates,
                )
            });
            if let Some((representative, group)) = equivalent {
                let group = group.get_or_insert_with(|| {
                    groups.push(vec![*representative]);
                    groups.len() - 1
                });
                groups[*group].push(index);
            } else {
                representatives.push((index, None));
            }
        }
        let mut source_group = vec![u32::MAX; model.sources.len()];
        for (gid, group) in groups.iter().enumerate() {
            for &index in group {
                source_group[index] = gid as u32;
            }
        }
        SearchEquivalence {
            groups,
            source_group,
            projection,
            projected_visited: FastHashSet::default(),
            order_buf: Vec::new(),
        }
    }

    fn purpose_index(&mut self, model: &PaymentModel, purpose: &SpendingContext) -> usize {
        if let Some(index) = self
            .purposes
            .iter()
            .position(|entry| entry.purpose == *purpose)
        {
            return index;
        }
        self.purposes.push(PurposeSupply::build(model, purpose));
        self.purposes.len() - 1
    }

    fn remaining_demand(
        &mut self,
        model: &PaymentModel,
        state: &PaymentSearchState,
    ) -> PaymentDemand {
        let mut purposes = Vec::new();
        let mut convoke_pips = ManaTypeSet::EMPTY;
        let mut owed = 0_u64;
        for obligation in &state.obligations {
            if let Obligation::Pay { cost, taps } = obligation {
                owed += u64::from(cost.mana_value);
                convoke_pips.insert(taps.convoke_pips(cost));
                if cost.mana_value > 0 {
                    let index = self.purpose_index(model, &cost.purpose);
                    if !purposes.contains(&index) {
                        purposes.push(index);
                    }
                }
            }
        }
        let mut usable_on_hand = self.usable_total(&purposes, &state.pool);
        let mut total_on_hand = u64::from(state.pool.total());
        // Saved outputs contribute in full because their fees are already owed.
        for obligation in &state.obligations {
            if let Obligation::Output { choices, .. } = obligation {
                usable_on_hand += choices
                    .iter()
                    .map(|mana| self.usable_total(&purposes, mana))
                    .max()
                    .unwrap_or(0);
                total_on_hand += max_output(choices);
            }
        }
        let usable_needed = owed.saturating_sub(usable_on_hand);
        // Restricted pool classes can fund filters. Count all of them against
        // the net requirement, and count only new units from the sources.
        let net_needed = owed.saturating_sub(total_on_hand);
        #[cfg(test)]
        let net_needed = if self.gross_bound_only { 0 } else { net_needed };
        PaymentDemand {
            purposes,
            usable_needed,
            net_needed,
            convoke_pips,
        }
    }

    fn needs_mana(&self, indices: &[usize]) -> bool {
        indices
            .iter()
            .any(|&i| self.purposes[i].purpose.allows_mana())
    }

    /// Mana by kind that any pending cost in `purpose_indices` could spend,
    /// reading cached restriction allowances.
    fn usable_for(&mut self, purpose_indices: &[usize], mana: &Mana) -> [u64; 6] {
        if !self.needs_mana(purpose_indices) {
            return [0; 6];
        }
        let mut usable = mana.mana.map(u64::from);
        for (class, amounts) in mana.classes() {
            if purpose_indices
                .iter()
                .any(|&pi| self.purposes[pi].allows(class))
            {
                for (amount, more) in usable.iter_mut().zip(amounts) {
                    *amount += u64::from(*more);
                }
            }
        }
        usable
    }

    fn usable_total(&mut self, purpose_indices: &[usize], mana: &Mana) -> u64 {
        self.usable_for(purpose_indices, mana).iter().sum()
    }

    fn usable_total_cached(&self, purpose_indices: &[usize], mana: &Mana) -> u64 {
        if !self.needs_mana(purpose_indices) {
            return 0;
        }
        let mut total: u64 = mana.mana.iter().map(|&n| u64::from(n)).sum();
        for (class, amounts) in mana.classes() {
            if purpose_indices
                .iter()
                .any(|&pi| self.purposes[pi].allows_cached(class))
            {
                total += amounts.iter().map(|&n| u64::from(n)).sum::<u64>();
            }
        }
        total
    }

    fn rekey_visited(&mut self) {
        let Some(eq) = self.equivalence.as_deref_mut() else {
            return;
        };
        if eq.groups.is_empty() && eq.projection.is_none() {
            return;
        }
        let exact = std::mem::take(&mut self.visited);
        self.visited.reserve(exact.len() + 1);
        for key in exact {
            if eq.insert_projected(&key).is_some() {
                continue;
            }
            let key = match eq.canonical_resources(&key.resources) {
                Some(resources) => Arc::new(key.with_resources(resources)),
                None => key,
            };
            self.visited.insert(key);
        }
    }

    fn insert(&mut self, model: &PaymentModel, state: PaymentSearchState) -> Option<LiveState> {
        if self.equivalence.is_none() && self.visited.len() >= Self::GROWTH {
            // A visited identity state failed or is being expanded, and so is
            // every state interchangeable with it: its canonical key is one
            // the grouped search would hold too.
            let has_classes = model_has_classes(model)
                || state_has_classes(&state)
                || self.visited.iter().any(|s| state_has_classes(s));
            let eq = self.classify_sources(model, &state.obligations, has_classes);
            self.equivalence = Some(Box::new(eq));
            self.rekey_visited();
        }
        let live = 'insert: {
            if let Some(eq) = self.equivalence.as_deref_mut() {
                if let Some(fresh) = eq.insert_projected(&state) {
                    if !fresh {
                        return None;
                    }
                    break 'insert LiveState::Owned(state);
                }
                if let Some(resources) = eq.canonical_resources(&state.resources) {
                    if !self
                        .visited
                        .insert(Arc::new(state.with_resources(resources)))
                    {
                        return None;
                    }
                    break 'insert LiveState::Owned(state);
                }
            }
            // Once the first table fills, leave room for the exact keys
            // collected before source equivalence is computed.
            let len = self.visited.len();
            if (1..Self::GROWTH).contains(&len) && len == self.visited.capacity() {
                self.visited.reserve(Self::GROWTH - len);
            }
            let shared = Arc::new(state);
            if !self.visited.insert(shared.clone()) {
                return None;
            }
            LiveState::Shared(shared)
        };
        #[cfg(test)]
        if let Some(limit) = self.max_states {
            assert!(
                self.visited_len() <= limit,
                "payment exceeded {limit} states"
            );
        }
        Some(live)
    }
}

/// Exact derived queries, copied by value with a fork and excluded from rules
/// state. Each fork owns its FIFO; immutable entries can share their payload.
/// FIFO bounds retention; equality includes ordered sources and callers,
/// not just board revisions.
#[derive(Clone, Debug, Default)]
pub(crate) struct PaymentCache {
    entries: VecDeque<Arc<CachedPayment>>,
    // Keep unit-test instrumentation within the same inline Game budget.
    #[cfg(test)]
    coupled: Box<CoupledSearchCounts>,
}

#[cfg(test)]
#[derive(Clone, Debug, Default)]
struct CoupledSearchCounts {
    searches: usize,
    states: usize,
    memo_hits: usize,
    source_models: usize,
    replacement_models: usize,
}

#[cfg(feature = "benchmark")]
impl PaymentCache {
    pub(crate) fn clear(&mut self) {
        self.entries.clear();
    }
}

#[derive(Debug)]
struct CachedPayment {
    sources: Arc<Vec<ManaSource>>,
    life: CostBudget,
    life_colors: u8,
    pool: Mana,
    obligations: Vec<Obligation>,
    policy: SourcePolicy,
    path: Option<Vec<PaymentStep>>,
}

impl CachedPayment {
    /// A sacrifice reservation can leave a different source inert each time.
    /// For a plain mana bill with no chosen costs, search sees only the ordered
    /// remaining taps and abilities. Preserve that order even when the first
    /// witness activates more sources than the bill needs.
    fn path_for(&self, sources: &Arc<Vec<ManaSource>>) -> Option<Option<Vec<PaymentStep>>> {
        if Arc::ptr_eq(&self.sources, sources) || self.sources == *sources {
            return Some(self.path.clone());
        }
        if self.sources.len() != sources.len()
            || Obligation::mana_only(&self.obligations).is_none()
            || !sources.iter().any(|s| s.owed)
        {
            return None;
        }

        fn active(sources: &[ManaSource]) -> impl Iterator<Item = &ManaSource> {
            sources
                .iter()
                .filter(|s| !s.owed || s.fixed.is_some() || !s.abilities.is_empty())
        }
        let mut ids = FastHashMap::default();
        let mut current = active(sources);
        for old in active(&self.sources) {
            let new = current.next()?;
            if old.untapped != new.untapped
                || old.waterbend != new.waterbend
                || old.keyword != new.keyword
                || old.convoke_colors != new.convoke_colors
                || old.owed != new.owed
                || old.fixed != new.fixed
                || old.abilities != new.abilities
                || old.abilities.iter().any(|a| a.chosen.is_some())
            {
                return None;
            }
            if old.permanent != new.permanent {
                ids.insert(old.permanent, new.permanent);
            }
        }
        if current.next().is_some() {
            return None;
        }
        let mut path = self.path.clone();
        for step in path.iter_mut().flatten() {
            match step {
                PaymentStep::Activate(id, _) | PaymentStep::Fixed(id) => {
                    if let Some(&replacement) = ids.get(id) {
                        *id = replacement;
                    }
                }
                PaymentStep::Spend | PaymentStep::Output(_) | PaymentStep::PayLife(_) => {}
                _ => return None,
            }
        }
        Some(path)
    }
}

/// What can be shared across competing picks in one exile menu.
enum ExileMana {
    Fixed,
    Individual,
    Shared {
        sources: Vec<PermanentId>,
        path: Option<Vec<PaymentStep>>,
    },
}

impl ExileMana {
    fn for_sacrifices(
        model: &PaymentModel<'_>,
        pool: &Mana,
        obligations: &[Obligation],
        first: PermanentId,
    ) -> Self {
        if model.coupled.is_some() {
            return Self::Individual;
        }
        // Reserving any one of these sources removes its only use. Ignore
        // inert objects, but never skip a different producer in search order.
        let mut sources = Vec::new();
        let mut profile = None;
        for source in model.sources.iter() {
            if source.fixed.is_some() {
                return Self::Individual;
            }
            if source.abilities.is_empty() {
                continue;
            }
            let [ability] = source.abilities.as_slice() else {
                return Self::Individual;
            };
            if !source.untapped
                || !matches!(ability.kind, ManaActivationKind::Activated(_))
                || ability.source_departure != Some(How::Sacrificed)
                || ability.chosen.is_some()
                || !source.same_payment_profile(profile.get_or_insert(source))
            {
                return Self::Individual;
            }
            sources.push(source.permanent);
        }
        if sources.len() < 2 {
            return Self::Individual;
        }
        let reserved = model.reserving_sacrifice(first);
        // Arithmetic proofs have no ordered witness. Leave them on the
        // ordinary feasibility path.
        if reserved
            .problem(pool, obligations)
            .independent_match(&OnceLock::new())
            .is_some()
        {
            return Self::Individual;
        }
        #[cfg(feature = "benchmark")]
        crate::benchmark_payments::begin_plan(model.sources.len());
        let path = reserved.cached_search(pool.clone(), obligations.to_vec(), SourcePolicy::All);
        #[cfg(feature = "benchmark")]
        crate::benchmark_payments::end_plan(&path);
        Self::Shared { sources, path }
    }

    /// DFS takes the first remaining copy for each activation. Its modes
    /// and spending steps stay in exactly the same order.
    fn bind(sources: &[PermanentId], path: &mut [PaymentStep], reserved: PermanentId) {
        let activations = path.iter_mut().filter_map(|step| match step {
            PaymentStep::Activate(id, _) => Some(id),
            _ => None,
        });
        let available = sources.iter().copied().filter(|&id| id != reserved);
        for (id, next) in activations.zip(available) {
            *id = next;
        }
    }
}

/// Reachable exile totals over the full u8 domain. Bit zero requires an
/// actual pick, even though a new permanent can always start a subset.
struct ExileTotals {
    low: u128,
    high: u128,
    competing: Vec<(PermanentId, u8)>,
}

impl ExileTotals {
    /// A forced pick already satisfies the nonempty requirement. Only
    /// permanents that could also pay for mana need individual reservations.
    fn new(
        candidates: &[(PermanentId, u8)],
        range: std::ops::RangeInclusive<u8>,
        pick: Option<PermanentId>,
        competes: impl Fn(PermanentId) -> bool,
    ) -> Self {
        let mut totals = Self {
            low: u128::from(pick.is_some()),
            high: 0,
            competing: Vec::new(),
        };
        // A zero-value departure only helps start a nonempty X=0 subset.
        let needs_zero = pick.is_none() && range.contains(&0);
        for &(id, value) in candidates {
            if Some(id) == pick || value > *range.end() || (value == 0 && !needs_zero) {
                continue;
            }
            if competes(id) {
                totals.competing.push((id, value));
            } else {
                totals.include(value);
            }
        }
        totals
    }

    /// The base model already covers the fixed costs (CR 601.2g-h).
    fn payable<'a>(
        &self,
        model: &PaymentModel<'a>,
        owed: u8,
        payable: &impl Fn(&PaymentModel<'a>) -> bool,
    ) -> bool {
        self.choose(model, owed, &self.competing, payable)
    }

    fn choose<'a>(
        &self,
        model: &PaymentModel<'a>,
        owed: u8,
        remaining: &[(PermanentId, u8)],
        payable: &impl Fn(&PaymentModel<'a>) -> bool,
    ) -> bool {
        self.contains(owed)
            || remaining.iter().enumerate().any(|(index, &(id, value))| {
                if value > owed || (value == 0 && owed > 0) {
                    return false;
                }
                let next = model.reserving_sacrifice(id);
                payable(&next)
                    && (value == owed
                        || self.choose(&next, owed - value, &remaining[index + 1..], payable))
            })
    }

    fn include(&mut self, value: u8) {
        // Shift the old totals before merging so each permanent counts once.
        let starts = self.low | 1;
        match value {
            0 => self.low = starts,
            1..=127 => {
                self.high |= (self.high << value) | (starts >> (128 - value));
                self.low |= starts << value;
            }
            128.. => self.high |= starts << (value - 128),
        }
    }

    fn contains(&self, total: u8) -> bool {
        let word = if total < 128 { self.low } else { self.high };
        word & (1 << (total % 128)) != 0
    }
}

#[derive(Clone)]
pub(super) struct PaymentModel<'a> {
    scan: Option<&'a ScannedSources>,
    cache: Option<&'a RefCell<PaymentCache>>,
    sources: Arc<Vec<ManaSource>>,
    life: CostBudget,
    life_colors: u8,
    coupled: Option<Box<CoupledPayment<'a>>>,
}

/// A question the direct answer covers: `cost` paid with mana, then `split`,
/// generic that mana or the taps `taps` names may pay.
struct DirectPayment<'a> {
    cost: &'a ManaCost,
    split: Option<&'a ManaCost>,
    taps: Taps,
}

impl DirectPayment<'_> {
    fn split_generic(&self) -> u32 {
        self.split.map_or(0, |split| u32::from(split.generic()))
    }

    /// Usable mana left after the mana-only cost, if it and the spare taps
    /// can cover the generic split.
    fn margin(&self, total: &Mana, spare_taps: u32) -> Option<u32> {
        if !total.can_pay(self.cost) {
            return None;
        }
        let slack =
            u32::from(total.usable_total(self.cost)).checked_sub(self.cost.mana_value.into())?;
        (slack + spare_taps >= self.split_generic()).then_some(slack)
    }
}

/// What tapping one source offers a direct payment.
#[derive(Clone, Copy)]
struct DirectTap<'a> {
    permanent: PermanentId,
    /// The fixed output of an untapped source, tapped in source order even
    /// when the cost can spend none of it.
    output: Option<&'a Mana>,
    /// How much of `output` the cost's purpose may spend.
    mana: u32,
    /// Whether the tap may instead pay {1} of the split.
    waterbend: bool,
}

impl DirectTap<'_> {
    /// A waterbend tap that gives up no mana. A source worth mana is never
    /// better tapped for waterbend, which pays exactly {1}.
    fn spare(self) -> bool {
        self.waterbend && self.mana == 0
    }

    /// The most this tap adds towards the split.
    fn worth(self) -> u32 {
        self.mana.max(self.waterbend.into())
    }
}

/// Unreserved sources and their lazily built supply indices for one player.
#[derive(Clone, Debug)]
pub(super) struct ScannedSources {
    /// Extra dependencies beyond battlefield, controller's tap status and rules.
    /// None means dynamic activation terms require eviction on every rules write.
    pub(super) reads: Option<StateReads>,
    sources: Arc<Vec<ManaSource>>,
    tap_ceiling: Option<u64>,
    fixed_total: Mana,
    has_abilities: bool,
    independent_time_taps: bool,
    /// Every activation's facts, for asking whether any of them can mutate
    /// the board.
    activation_facts: ActivationFacts,
    supply: OnceLock<SupplyIndex>,
    fixed_supply: OnceLock<SupplyIndex>,
}

impl ScannedSources {
    // CR 601.2g–h: independent fixed taps only add mana. A shortfall
    // is conclusive only if no other activation can contribute.
    fn fixed_payable(&self, pool: &Mana, cost: &ManaCost, policy: SourcePolicy) -> Option<bool> {
        if pool.can_pay(cost) {
            return Some(true);
        }
        let mut total = pool.clone();
        total.add(&self.fixed_total);
        if total.can_pay(cost) {
            Some(true)
        } else if !self.has_abilities || !policy.allows_activations() {
            Some(false)
        } else {
            None
        }
    }

    fn new(sources: Vec<ManaSource>, reads: Option<StateReads>) -> Self {
        let mut scan = Self {
            reads,
            sources: Arc::new(sources),
            tap_ceiling: None,
            fixed_total: Mana::default(),
            has_abilities: false,
            independent_time_taps: false,
            activation_facts: ActivationFacts::default(),
            supply: OnceLock::new(),
            fixed_supply: OnceLock::new(),
        };
        scan.refresh_totals();
        // A non-tapping activation may remain usable after its source taps.
        if let Some(reads) = &mut scan.reads {
            reads
                .facts
                .include_if(FactMask::TAPPED, scan.tap_ceiling.is_none());
        }
        scan
    }

    /// Called after evicting scans whose rules depend on tap status.
    pub(super) fn without_tap(&mut self, permanent: PermanentId) {
        debug_assert!(self.tap_ceiling.is_some());
        let Some(index) = self.sources.iter().position(|s| s.permanent == permanent) else {
            return;
        };
        let source = &mut Arc::make_mut(&mut self.sources)[index];
        source.untapped = false;
        source.waterbend = false;
        source.fixed = None;
        source.abilities.clear();
        self.refresh_totals();
        self.fixed_supply.take();
        if let Some(supply) = self.supply.get_mut() {
            if !supply.without_tap(&self.sources, permanent) {
                self.supply.take();
            } else {
                debug_assert_eq!(*supply, SupplyIndex::all(&self.sources));
            }
        }
    }

    fn refresh_totals(&mut self) {
        // A permanent can contribute its best mana output or one help tap.
        // A non-tapping activation can produce more, even on a tapped source.
        self.tap_ceiling = self.sources.iter().try_fold(0, |total, source| {
            let mut units = u64::from(source.waterbend);
            if let Some(output) = &source.fixed {
                units = units.max(u64::from(output.total()));
            }
            for ability in &source.abilities {
                if !ability.tap_source {
                    return None;
                }
                units = units.max(max_output(&ability.outputs));
            }
            Some(total + units)
        });
        let mut fixed_total = Mana::default();
        let mut has_abilities = false;
        let mut activation_facts = ActivationFacts::default();
        for source in self.sources.iter() {
            if let Some(output) = source.fixed.as_ref().filter(|_| source.untapped) {
                fixed_total.add(output);
            }
            for ability in &source.abilities {
                has_abilities = true;
                activation_facts = activation_facts.union(ability.facts);
            }
        }
        self.fixed_total = fixed_total;
        self.has_abilities = has_abilities;
        self.activation_facts = activation_facts;
    }
}

#[derive(Debug)]
pub(crate) struct StagedAnnouncedActions {
    player: PlayerId,
    floats: ManaFloats,
    automatic: bool,
    actions: Vec<Action>,
}

impl PaymentModel<'_> {
    fn has_life_pips(&self, obligations: &[Obligation], policy: SourcePolicy) -> bool {
        policy.allows_life()
            && obligations.iter().any(|owed| {
                let cost = match owed {
                    Obligation::Pay { cost, .. } => cost,
                    Obligation::Helped(helped) => &helped.cost,
                    _ => return false,
                };
                LifePayment::available(cost, self.life_colors)
            })
    }

    /// The choice is made before spending mana. Its life is owed after the
    /// mana tiers, so a mana ability still sees the player's actual total.
    fn substitute_life(obligations: &[Obligation], payment: LifePayment) -> Vec<Obligation> {
        let mut next = obligations.to_vec();
        let cost = match &mut next[0] {
            Obligation::Pay { cost, .. } => cost,
            Obligation::Helped(helped) => {
                helped.life = helped.life.substitute(payment);
                &mut helped.cost
            }
            _ => unreachable!("life substitution requires an owed mana cost"),
        };
        *cost = payment.pip.remaining(cost);
        if matches!(next[0], Obligation::Pay { .. }) {
            let end = next
                .iter()
                .take_while(|owed| matches!(owed, Obligation::Pay { .. }))
                .count();
            next.insert(
                end,
                Obligation::PayLife(LifeCost::default().substitute(payment)),
            );
        }
        next
    }

    /// CR 601.2g is over: no mana ability may be activated any more. A
    /// fixed tap that nothing on the board reads (tapped state or mana)
    /// commutes with the costs already paid, so it stays as if it had been
    /// tapped first; every other source keeps only its convoke, improvise
    /// or waterbend tap. This is the coupled search's line between a
    /// mutating fixed tap and the rest.
    fn close_mana_abilities(
        &mut self,
        game: &Game,
        profile: BoardArithmeticProfile,
        awaiting_return: bool,
    ) {
        let can_keep_fixed = |id| {
            !profile.stateful_tap()
                && !(awaiting_return && game.permanent_is_battlefield_creature(id))
        };
        if self.sources.iter().all(|source| {
            source.abilities.is_empty()
                && (source.fixed.is_none() || can_keep_fixed(source.permanent))
        }) {
            return;
        }
        for source in Arc::make_mut(&mut self.sources) {
            source.abilities.clear();
            if source.fixed.is_some() && !can_keep_fixed(source.permanent) {
                source.fixed = None;
            }
        }
    }

    fn reserve(&mut self, reservation: SourceReservation) {
        if let Some(coupled) = &mut self.coupled {
            coupled.reservations.push(reservation);
        }
        self.reserve_source(reservation);
    }

    /// Independent mana abilities can compete for a departing permanent
    /// by consuming their source or by sacrificing a chosen object.
    /// A coupled payment can acquire either ability during search.
    fn competing_sacrifices(&self) -> impl Fn(PermanentId) -> bool {
        let sources = self.coupled.is_none().then(|| {
            self.sources
                .iter()
                .flat_map(ManaSource::departures)
                .collect::<FastHashSet<_>>()
        });
        move |id| sources.as_ref().is_none_or(|ids| ids.contains(&id))
    }

    /// Reserve enough distinct candidates while keeping the other costs
    /// payable. A chosen permanent may still tap for mana or another cost.
    /// Carry names between delve and other sacrifices (CR 201.2a).
    fn sacrifice_choice_exists(
        &self,
        candidates: impl Iterator<Item = SacrificeCandidate>,
        count: usize,
        taken: &[usize],
        payable: impl Fn(&Self, &[usize]) -> bool,
    ) -> bool {
        if count == 0 {
            return payable(self, taken);
        }
        let competes = self.competing_sacrifices();
        let mut needed = count;
        let mut competing = Vec::new();
        let mut used = taken.to_vec();
        for candidate in candidates {
            let SacrificeCandidate { id, name } = candidate;
            if name.as_ref().is_some_and(|name| used.contains(name)) {
                continue;
            }
            if competes(id) {
                competing.push(candidate);
                continue;
            }
            // Prefer a sacrifice that leaves all mana sources available.
            used.extend(name);
            needed -= 1;
            if needed == 0 {
                return payable(self, &used);
            }
        }

        fn choose<'a>(
            model: &PaymentModel<'a>,
            from: &[SacrificeCandidate],
            needed: usize,
            used: &mut Vec<usize>,
            payable: &impl Fn(&PaymentModel<'a>, &[usize]) -> bool,
        ) -> bool {
            if needed == 0 {
                return payable(model, used);
            }
            if from.len() < needed {
                return false;
            }
            (0..=from.len() - needed).any(|index| {
                let SacrificeCandidate { id, name } = from[index];
                if name.as_ref().is_some_and(|name| used.contains(name)) {
                    return false;
                }
                used.extend(name);
                let model = model.reserving_sacrifice(id);
                let found = choose(&model, &from[index + 1..], needed - 1, used, payable);
                if name.is_some() {
                    used.pop();
                }
                found
            })
        }
        choose(self, &competing, needed, &mut used, &payable)
    }

    fn reserving_sacrifice(&self, permanent: PermanentId) -> Self {
        let mut model = self.clone();
        model.reserve(SourceReservation::owed(permanent, false, true));
        model
    }

    fn reserve_source(&mut self, reservation: SourceReservation) {
        let Some(index) = self.sources.iter().position(|source| {
            source.permanent == reservation.permanent()
                && (reservation.taps()
                    && (source.untapped || source.fixed.is_some() || source.waterbend)
                    || reservation.holds_in_place() && !source.owed
                    || source.abilities.iter().any(|ability| {
                        reservation.taps() && ability.tap_source
                            || reservation.holds_in_place() && ability.source_departure.is_some()
                            || matches!(reservation, SourceReservation::Counters { kind, .. }
                                if ability.counter_cost.as_ref().is_some_and(|cost| cost.kind == kind))
                    }))
        }) else {
            return;
        };
        #[cfg(feature = "benchmark")]
        if Arc::strong_count(&self.sources) > 1 {
            crate::benchmark_payments::reserved_source_copy();
        }
        let source = &mut Arc::make_mut(&mut self.sources)[index];
        if reservation.taps() {
            source.reserve_tap();
        }
        if reservation.holds_in_place() {
            source.owed = true;
        }
        source.abilities.retain_mut(|ability| {
            if reservation.taps() && ability.tap_source
                || reservation.holds_in_place() && ability.source_departure.is_some()
            {
                return false;
            }
            if let SourceReservation::Counters { kind, amount, .. } = reservation {
                if let Some(cost) = ability
                    .counter_cost
                    .as_mut()
                    .filter(|cost| cost.kind == kind)
                {
                    cost.available -= amount;
                    if ability.facts.counter_tap
                        && ability.facts.sacrifices
                        && cost.available == i32::from(cost.amount)
                    {
                        ability.source_departure = Some(How::Sacrificed);
                        return !source.owed;
                    }
                    return i32::from(cost.amount) <= cost.available;
                }
            }
            true
        });
    }

    fn reserve_mana_activation(
        &mut self,
        permanent: PermanentId,
        tap: bool,
        sacrifice: bool,
        remove_counters: Option<(CounterKind, u16)>,
    ) {
        for reservation in
            SourceReservation::mana_activation(permanent, tap, sacrifice, remove_counters)
        {
            self.reserve_source(reservation);
        }
    }

    /// Gross usable output and net new units. Each tap can choose one mode.
    /// A witness needs only enough supply to cover its debt. Capture needs
    /// the entire board's net supply and always continues. It checks each
    /// source independently rather than sharing a payment's graveyard.
    fn source_bounds(
        &self,
        resources: &PaymentResources,
        graveyard: Option<u32>,
        mut fixed_supply: impl FnMut(usize, &Mana) -> (u64, u64),
        mut ability_supply: impl FnMut(usize, usize, &ManaActivation) -> (u64, u64),
        pays_by_tap: impl Fn(&ManaSource) -> bool,
        enough: impl Fn(u64, u64) -> bool,
    ) -> (u64, u64) {
        let mut net_total = 0;
        let mut total = 0;
        let mut exiles = GraveyardSupply::new();
        for (index, source) in self.sources.iter().enumerate().rev() {
            if enough(total, net_total) {
                break;
            }
            if !resources.present[index] {
                continue;
            }
            // Fixed mana, tapping abilities and waterbending compete for the
            // same tap. Non-tapping activations can still use this object later.
            let mut tap_total = 0;
            let mut net_tap_total = 0;
            let (mut capacity_limit, mut exile_gross, mut exile_net) = (0, 0_u64, 0_u64);
            if resources.untapped[index] {
                if let Some(output) = &source.fixed {
                    (tap_total, net_tap_total) = fixed_supply(index, output);
                }
                if pays_by_tap(source) {
                    tap_total = tap_total.max(1);
                    net_tap_total = net_tap_total.max(1);
                }
            }
            for (ability_index, ability) in source.abilities.iter().enumerate() {
                let uses = self.uses(resources, index, ability_index) as u64;
                if uses == 0 || graveyard.is_some_and(|cards| ability.graveyard_exile > cards) {
                    continue;
                }
                let (usable, net) = ability_supply(index, ability_index, ability);
                if let Some(capacity) =
                    graveyard.and_then(|cards| cards.checked_div(ability.graveyard_exile))
                {
                    if ability.tap_source {
                        capacity_limit = capacity_limit.max(capacity);
                        exile_gross = exile_gross.max(usable);
                        exile_net = exile_net.max(net);
                    } else {
                        exiles.add(capacity, uses, (usable, net));
                    }
                    continue;
                }
                let output = uses * usable;
                let net_output = uses * net;
                if ability.tap_source {
                    net_tap_total = net_tap_total.max(net_output);
                    tap_total = tap_total.max(output);
                } else {
                    total += output;
                    net_total += net_output;
                }
            }
            total += tap_total;
            net_total += net_tap_total;
            // Only the gain over this permanent's best free tap costs cards.
            if capacity_limit > 0 {
                exiles.add(
                    capacity_limit,
                    1,
                    (
                        exile_gross.saturating_sub(tap_total),
                        exile_net.saturating_sub(net_tap_total),
                    ),
                );
            }
        }
        (
            total + exiles.total(|x| x.0),
            net_total + exiles.total(|x| x.1),
        )
    }

    fn resources(&self) -> PaymentResources {
        PaymentResources {
            present: vec![true; self.sources.len()],
            untapped: self.sources.iter().map(|source| source.untapped).collect(),
            used_masks: Vec::new(),
            removed: Vec::new(),
        }
    }

    /// Chosen-object candidate sets from every ability and any extra
    /// obligations; membership in these sets is part of source identity.
    fn chosen_candidate_sets<'a>(
        &'a self,
        extra: impl IntoIterator<Item = &'a ChosenCandidates>,
    ) -> Vec<&'a ChosenCandidates> {
        self.sources
            .iter()
            .flat_map(|source| &source.abilities)
            .filter_map(|ability| ability.chosen.as_ref())
            .map(|chosen| &chosen.candidates)
            .chain(extra)
            .collect()
    }

    /// An optimistic count, ignoring competition between different abilities.
    /// Every activation consumes presence, a tap, a limited use, or counted taps.
    /// Summing these upper bounds also covers multiple uses of one source.
    fn uses(&self, resources: &PaymentResources, index: usize, ability_index: usize) -> usize {
        if !resources.present[index] {
            return 0;
        }
        let ability = &self.sources[index].abilities[ability_index];
        if resources.is_used(index, ability_index)
            || (ability.tap_source && !resources.untapped[index])
        {
            return 0;
        }
        // A tapped, sacrificed or limited source activates at most once.
        let mut cap = if ability.tap_source || ability.source_departure.is_some() || ability.limited
        {
            1
        } else {
            usize::MAX
        };
        // CR 602.2: each activation removes `amount` counters, so the counters
        // on the source bound how many times it activates.
        if let Some(cost) = &ability.counter_cost {
            let left = (cost.available.max(0) as usize)
                .saturating_sub(resources.removed_counters(index, cost.kind) as usize);
            cap = cap.min(left / usize::from(cost.amount.max(1)));
        }
        // Only a chosen-object cost reads the board, and only as far as `cap`
        // activations need: a repeatable cost counts every candidate for its
        // optimistic production bound.
        let uses = match &ability.chosen {
            Some(chosen) if let Some(count) = NonZeroUsize::new(chosen.remaining) => {
                self.chosen_candidates(resources, chosen)
                    .take(cap.saturating_mul(count.get()))
                    .count()
                    / count.get()
            }
            _ => cap,
        };
        assert_ne!(
            uses,
            usize::MAX,
            "mana activation must consume a finite resource"
        );
        uses
    }

    /// Sources among `candidates` still able to pay `how`: an untapped one
    /// to tap, or one no other cost is owed to sacrifice, tapped or not.
    fn chosen_candidates<'a>(
        &'a self,
        resources: &'a PaymentResources,
        choice: &'a ChosenObjects,
    ) -> impl Iterator<Item = usize> + 'a {
        self.sources
            .iter()
            .enumerate()
            .filter_map(move |(index, source)| {
                choice
                    .can_pay_with(source, resources, index)
                    .then_some(index)
            })
    }

    fn search_path(
        &self,
        state: PaymentSearchState,
        policy: SourcePolicy,
        visited: &mut PaymentSearch,
    ) -> Option<Vec<PaymentStep>> {
        #[cfg(feature = "benchmark")]
        crate::benchmark_payments::call();
        if state.obligations.is_empty() {
            return Some(Vec::new());
        }
        // No saved caller reads the final remainder. Exact affordability is
        // enough here; only a payment with later obligations needs to search
        // unit assignments. Execution still offers the native spending choices.
        if let [Obligation::Pay { cost, .. }] = state.obligations.as_slice() {
            if state.pool.can_pay(cost) {
                return Some(vec![PaymentStep::Spend]);
            }
        }
        // These transitions have no branch to memoize or bound. Advance the
        // same ordered obligations before scanning every source; the next
        // branching state still proves affordability and retains every step.
        match &state.obligations[0] {
            Obligation::Pay { cost, .. } if cost.mana_value == 0 => {
                let mut next = state;
                next.obligations.remove(0);
                next.prefix = None;
                return self.search_path(next, policy, visited).map(|mut path| {
                    path.insert(0, PaymentStep::Spend);
                    path
                });
            }
            Obligation::Choose(ChosenObjects { remaining: 0, .. }) => {
                let mut next = state;
                next.obligations.remove(0);
                return self.search_path(next, policy, visited);
            }
            Obligation::Exile(count) => {
                let life = state.life.exile(*count)?;
                let mut next = state;
                next.obligations.remove(0);
                next.life = life;
                return self.search_path(next, policy, visited);
            }
            Obligation::PayLife(amount) => {
                if !amount.permits(self.life_colors) {
                    return None;
                }
                let life = state.life.pay(amount.amount)?;
                let mut next = state;
                next.obligations.remove(0);
                next.life = life;
                return self.search_path(next, policy, visited);
            }
            Obligation::Output {
                choices,
                life_cost,
                life_delta,
            } if choices.len() == 1 => {
                if !life_cost.permits(self.life_colors) {
                    return None;
                }
                let life = state.life.activate(life_cost.amount, *life_delta)?;
                let mut next = state;
                let Obligation::Output { choices, .. } = next.obligations.remove(0) else {
                    unreachable!()
                };
                next.life = life;
                next.pool.add(&choices[0]);
                return self.search_path(next, policy, visited).map(|mut path| {
                    path.insert(0, PaymentStep::Output(0));
                    path
                });
            }
            _ => {}
        }
        // Presence and untapped resources only decrease during payment. Once
        // any saved chosen-object cost lacks candidates, no production or
        // spending order can restore it. Reject before exploring the earlier
        // costs; checking only when that cost becomes first repeats doomed
        // payments.
        if state.obligations.iter().any(|obligation| {
            matches!(obligation, Obligation::Choose(choice)
                if self.chosen_candidates(&state.resources, choice).take(choice.remaining).count() < choice.remaining)
        }) {
            return None;
        }
        // Bound the whole pending payment, not just its first obligation:
        // otherwise an impossible later cost retries every way to fund an
        // earlier one.
        let life_pips = self.has_life_pips(&state.obligations, policy);
        let demand = visited.remaining_demand(self, &state);
        if !life_pips
            && (!self.sources_cover(&state, &demand, visited)
                || (visited.bounds_colors() && !self.colors_coverable(&state, &demand, visited)))
        {
            return None;
        }
        // Only states that need exploration need an owned visited key.
        let state = visited.insert(self, state)?;
        #[cfg(feature = "benchmark")]
        crate::benchmark_payments::state();
        match &state.obligations[0] {
            Obligation::PayLife(_) | Obligation::Exile(_) => {
                unreachable!("advanced before branching")
            }
            Obligation::Helped(_) => unreachable!("pure search receives lowered help tiers"),
            Obligation::Choose(choice) => {
                for index in self.chosen_candidates(&state.resources, choice) {
                    if visited.has_tried_sibling(&state.resources, index) {
                        continue;
                    }
                    let mut next = (*state).clone();
                    next.obligations[0] =
                        Obligation::Choose(choice.after_paying(index, &mut next.resources));
                    if let Some(mut path) = self.search_path(next, policy, visited) {
                        path.insert(0, PaymentStep::Choose(self.sources[index].object));
                        return Some(path);
                    }
                }
            }
            Obligation::Output {
                choices,
                life_cost,
                life_delta,
            } => {
                if !life_cost.permits(self.life_colors) {
                    return None;
                }
                let life = state.life.activate(life_cost.amount, *life_delta)?;
                for (mode, output) in choices.iter().enumerate() {
                    let mut pool = state.pool.clone();
                    pool.add(output);
                    if let Some(mut path) = self.search_path(
                        PaymentSearchState {
                            pool,
                            life,
                            resources: state.resources.clone(),
                            obligations: state.obligations[1..].to_vec(),
                            prefix: state.prefix,
                            mana_abilities_closed: state.mana_abilities_closed,
                        },
                        policy,
                        visited,
                    ) {
                        path.insert(0, PaymentStep::Output(mode));
                        return Some(path);
                    }
                }
            }
            Obligation::Pay { cost, taps } => {
                if life_pips && state.prefix.is_none() {
                    for payment in state
                        .life
                        .owed_substitutions(&state.obligations, self.life_colors)
                    {
                        let mut next = (*state).clone();
                        next.obligations = Self::substitute_life(&state.obligations, payment);
                        if let Some(mut path) = self.search_path(next, policy, visited) {
                            path.insert(0, PaymentStep::PayLife(payment));
                            return Some(path);
                        }
                    }
                }
                let pooled = state.pool.can_pay(cost);
                if !pooled
                    && !life_pips
                    && !self.cost_coverable(
                        &state,
                        cost,
                        *taps,
                        &mut visited.purposes[demand.purposes[0]],
                    )
                {
                    return None;
                }
                // Pool the whole current cost before spending starts;
                // production cannot interleave with its unit choices. If the
                // pool cannot cover it, no first unit can leave a payable rest.
                // In pure feasibility search, classes sharing a `ManaRestriction`
                // (differing only in `expiry`/`SpendEffect`) leave identically
                // feasible pools, so each `(restriction, color)` is tried once.
                if pooled {
                    if let Some((allowed, remaining)) = cost.pop_next_pip() {
                        let mut seen_unrestricted = ManaTypeSet::EMPTY;
                        let mut seen_restricted: Vec<(&ManaRestriction, ManaTypeSet)> = Vec::new();
                        for (class_index, restriction, amounts) in
                            std::iter::once((None, None, &state.pool.mana)).chain(
                                state
                                    .pool
                                    .classes()
                                    .iter()
                                    .enumerate()
                                    .filter(|(_, (class, _))| {
                                        class.allows_pip(
                                            &cost.purpose,
                                            cost.spent_generic(&remaining),
                                        )
                                    })
                                    .map(|(idx, (class, amounts))| {
                                        (Some(idx), class.restriction.as_ref(), amounts)
                                    }),
                            )
                        {
                            for color in allowed.iter() {
                                if amounts[color] == 0 {
                                    continue;
                                }
                                let seen = match restriction {
                                    None => &mut seen_unrestricted,
                                    Some(r) => match seen_restricted
                                        .iter()
                                        .position(|(prev, _)| *prev == r)
                                    {
                                        Some(i) => &mut seen_restricted[i].1,
                                        None => {
                                            seen_restricted.push((r, ManaTypeSet::EMPTY));
                                            &mut seen_restricted.last_mut().unwrap().1
                                        }
                                    },
                                };
                                if seen.contains(color) {
                                    continue;
                                }
                                seen.insert(ManaTypeSet::bit(color));
                                let mut pool = state.pool.clone();
                                pool.spend_one(class_index, color);
                                if !pool.can_pay(&remaining) {
                                    continue;
                                }
                                let mut next = PaymentSearchState {
                                    pool,
                                    resources: state.resources.clone(),
                                    obligations: state.obligations.clone(),
                                    life: state.life,
                                    prefix: Some(0),
                                    mana_abilities_closed: state.mana_abilities_closed,
                                };
                                next.obligations[0] = Obligation::Pay {
                                    cost: remaining.clone(),
                                    taps: *taps,
                                };
                                // The zero-cost arm owns completion and the Spend boundary,
                                // including when this was the last unit of a nonzero cost.
                                if let Some(path) = self.search_path(next, policy, visited) {
                                    return Some(path);
                                }
                            }
                        }
                    }
                }
                if state.prefix == Some(0) {
                    return None;
                }
                let convoke_pips = taps.convoke_pips(cost);
                let needs_mana = visited.needs_mana(&demand.purposes);
                for (index, source) in self.sources.iter().enumerate() {
                    if !state.resources.present[index]
                        || visited.has_tried_sibling(&state.resources, index)
                    {
                        continue;
                    }
                    if needs_mana && state.resources.untapped[index] {
                        if let Some(output) = &source.fixed {
                            let mut next = (*state).clone();
                            next.resources.untapped[index] = false;
                            next.pool.add(output);
                            next.prefix = next.prefix.map(|n| n - 1);
                            if let Some(mut path) = self.search_path(next, policy, visited) {
                                path.insert(0, PaymentStep::Fixed(source.permanent));
                                return Some(path);
                            }
                        }
                    }
                    // Chosen activations cannot nest before the automatic
                    // prefix's first Spend, so its budget needs no depth.
                    if policy == SourcePolicy::FixedOnly
                        || (policy == SourcePolicy::AutomaticPrefix && state.prefix.is_some())
                    {
                        continue;
                    }
                    for (ability_index, ability) in source.abilities.iter().enumerate() {
                        if !needs_mana || state.mana_abilities_closed {
                            break;
                        }
                        if self.uses(&state.resources, index, ability_index) == 0
                            || ability.graveyard_exile > state.life.graveyard
                            || ability.cost.mana_value == 0
                                && !state.life.can_pay(ability.life_cost)
                        {
                            continue;
                        }
                        // A bare tap has only its output mode left to choose.
                        // Try it in printed order with the tap already reserved,
                        // keeping the zero-fee Spend in the executable witness.
                        if ability.is_bare_tap() {
                            // The ability resolves immediately (CR 605.3b). Its damage
                            // changes what can be paid next (CR 119.4).
                            let Some(life) =
                                state.life.exile(ability.graveyard_exile).and_then(|life| {
                                    life.activate(ability.life_cost, ability.life_delta)
                                })
                            else {
                                continue;
                            };
                            for (mode, output) in ability.outputs.iter().enumerate() {
                                let mut next = (*state).clone();
                                next.resources.untapped[index] = false;
                                next.life = life;
                                next.prefix = None;
                                next.pool.add(output);
                                if let Some(mut path) = self.search_path(next, policy, visited) {
                                    path.splice(
                                        0..0,
                                        [
                                            ability.kind.step(source.permanent),
                                            PaymentStep::Spend,
                                            PaymentStep::Output(mode),
                                        ],
                                    );
                                    return Some(path);
                                }
                            }
                            continue;
                        }
                        let mut obligations = ability.obligations();
                        obligations.extend_from_slice(&state.obligations);
                        let mut next = PaymentSearchState {
                            resources: state.resources.clone(),
                            pool: state.pool.clone(),
                            life: state.life,
                            obligations,
                            prefix: None,
                            mana_abilities_closed: state.mana_abilities_closed,
                        };
                        if ability.tap_source {
                            next.resources.untapped[index] = false;
                        }
                        if ability.source_departure.is_some() {
                            next.resources.present[index] = false;
                        }
                        if ability.limited {
                            next.resources.use_ability(index, ability_index);
                        }
                        if let Some(cost) = &ability.counter_cost {
                            next.resources
                                .remove_counters(index, cost.kind, cost.amount);
                        }
                        if let Some(mut path) = self.search_path(next, policy, visited) {
                            path.insert(0, ability.kind.step(source.permanent));
                            return Some(path);
                        }
                    }
                    if state.resources.untapped[index] {
                        let colored = source
                            .convoke_colors
                            .intersection(convoke_pips)
                            .iter()
                            .map(|index| Color::from_index(index as u8));
                        let generic = (source.pays_by_tap(*taps) && cost.generic_requirement() > 0)
                            .then_some(Color::Generic);
                        let pips = colored
                            .flat_map(|color| {
                                [
                                    (cost.cost[color as usize] > 0)
                                        .then_some(CostPip::Fixed { color }),
                                    (cost.phyrexian[color as usize] > 0)
                                        .then_some(CostPip::Phyrexian { phyrexian: color }),
                                ]
                                .into_iter()
                                .flatten()
                            })
                            .chain(cost.hybrid.iter().enumerate().filter_map(|(i, &pair)| {
                                (*taps == Taps::Convoke
                                    && !source
                                        .convoke_colors
                                        .intersection(ManaTypeSet::hybrid(pair))
                                        .is_empty()
                                    && !cost.hybrid[..i].contains(&pair))
                                .then_some(CostPip::Hybrid { hybrid: pair })
                            }))
                            .chain(generic.map(|color| CostPip::Fixed { color }));
                        for pip in pips {
                            let mut next = (*state).clone();
                            next.resources.untapped[index] = false;
                            next.obligations[0] = Obligation::Pay {
                                cost: pip.remaining(cost),
                                taps: *taps,
                            };
                            next.mana_abilities_closed = true;
                            next.prefix = next.prefix.map(|n| n - 1);
                            if let Some(mut path) = self.search_path(next, policy, visited) {
                                let step = if pip
                                    == (CostPip::Fixed {
                                        color: Color::Generic,
                                    }) {
                                    PaymentStep::Waterbend(source.permanent)
                                } else {
                                    PaymentStep::Convoke(source.permanent)
                                };
                                path.insert(0, step);
                                return Some(path);
                            }
                        }
                    }
                }
            }
        }
        None
    }

    fn sources_cover(
        &self,
        state: &PaymentSearchState,
        demand: &PaymentDemand,
        search: &PaymentSearch,
    ) -> bool {
        let enough = |usable, net| usable >= demand.usable_needed && net >= demand.net_needed;
        // Whether some pending cost lets tapping `source` pay one of its pips.
        let pays_by_tap = |source: &ManaSource| {
            !source.convoke_colors.intersection(demand.convoke_pips).is_empty()
                || state.obligations.iter().any(|obligation| {
                    matches!(obligation, Obligation::Pay { taps, .. } if source.pays_by_tap(*taps))
                })
        };
        let (gross, net) = if let [only] = demand.purposes.as_slice() {
            let supply = &search.purposes[*only];
            self.source_bounds(
                &state.resources,
                Some(state.life.graveyard),
                |i, _| supply.sources[i].fixed.units(),
                |i, ai, _| supply.abilities_of(i)[ai].units(),
                pays_by_tap,
                enough,
            )
        } else {
            self.source_bounds(
                &state.resources,
                Some(state.life.graveyard),
                |_, output| {
                    (
                        search.usable_total_cached(&demand.purposes, output),
                        u64::from(output.total()),
                    )
                },
                |_, _, ability| {
                    let max_usable = ability
                        .outputs
                        .iter()
                        .map(|output| search.usable_total_cached(&demand.purposes, output))
                        .max()
                        .unwrap_or(0);
                    (max_usable, ability.max_net())
                },
                pays_by_tap,
                enough,
            )
        };
        enough(gross, net)
    }

    /// Optimistic supply for a cost the current pool cannot pay. Shared
    /// resources are relaxed and every output mode contributes its colors;
    /// the whole-payment and color-set bounds handle competing obligations.
    fn cost_coverable(
        &self,
        state: &PaymentSearchState,
        cost: &ManaCost,
        taps: Taps,
        supply: &mut PurposeSupply,
    ) -> bool {
        let (mut upper, mut usable) = optimistic_supply(std::slice::from_ref(&state.pool), supply);
        let mut exiles = GraveyardSupply::new();
        let convoke_pips = taps.convoke_pips(cost);
        // Witnesses reserve early sources first. Count from the other end
        // when estimating the remaining supply.
        for (index, source) in self.sources.iter().enumerate().rev() {
            if !state.resources.present[index] {
                continue;
            }
            let src = &supply.sources[index];
            if state.resources.untapped[index] {
                if source.fixed.is_some() {
                    for (slot, &more) in upper.iter_mut().zip(&src.fixed.upper) {
                        *slot = slot.saturating_add(more);
                    }
                    usable += src.fixed.max_usable;
                }
                if source.pays_by_tap(taps) {
                    upper[5] = upper[5].saturating_add(1);
                    usable += 1;
                }
                let colors = source.convoke_colors.intersection(convoke_pips);
                for color in colors.iter() {
                    upper[color] = upper[color].saturating_add(1);
                }
                usable += u64::from(!colors.is_empty());
            }
            for (ability_index, ab) in supply.abilities_of(index).iter().enumerate() {
                let uses = self.uses(&state.resources, index, ability_index);
                if uses == 0 {
                    continue;
                }
                let fee = source.abilities[ability_index].graveyard_exile;
                if let Some(capacity) = state.life.graveyard.checked_div(fee) {
                    exiles.add(capacity, uses as u64, ab);
                    continue;
                }
                let mul = uses.min(u8::MAX as usize) as u8;
                for (slot, &more) in upper.iter_mut().zip(&ab.upper) {
                    *slot = slot.saturating_add(more.saturating_mul(mul));
                }
                usable += uses as u64 * ab.max_usable;
            }
            // Later sources can only increase both bounds.
            if usable >= u64::from(cost.mana_value) && Mana::covers(upper, cost) {
                return true;
            }
        }
        if exiles.capacity == 0
            || usable + exiles.total(|ab| ab.max_usable) < u64::from(cost.mana_value)
        {
            return false;
        }
        for (kind, slot) in upper.iter_mut().enumerate() {
            let more = exiles.total(|ab| u64::from(ab.upper[kind]));
            *slot = slot.saturating_add(more.min(u64::from(u8::MAX)) as u8);
        }
        Mana {
            mana: upper,
            classes: None,
        }
        .can_pay(cost)
    }

    /// Hall's condition over the colors owed: for every set S of the mana
    /// kinds named by pending `Pay` pips (W/U/B/R/G and {C}), the pips payable
    /// only from S need that many units of mana in S. A pip is confined to S
    /// when it is a colored or {C} pip of S or a hybrid pip with both halves
    /// in S; generic pips and waterbend taps are left to the total bound.
    ///
    /// Supply is optimistic in the same way as the total bound: mana counts
    /// when the payment could spend it (`PaymentSearch::usable_for`), one tap yields the best
    /// of the fixed output and the tapping abilities, and non-tapping
    /// abilities and pending outputs add their best choice. Unlike the
    /// per-cost check, each use contributes one output choice, not the union
    /// of its modes, so one "U or R" source cannot cover {U}{R}. Mana is never
    /// spent as another color during payment (`Mana::spending_choices`), so
    /// a failed set has no witness and pruning it keeps the first witness.
    fn colors_coverable(
        &self,
        state: &PaymentSearchState,
        demand: &PaymentDemand,
        search: &mut PaymentSearch,
    ) -> bool {
        #[cfg(test)]
        if search.total_bound_only {
            return true;
        }
        const KINDS: usize = 6;
        let mut pips = [0_u64; KINDS];
        let mut hybrid: Vec<ManaTypeSet> = Vec::new();
        let mut owed_kinds = ManaTypeSet::EMPTY;
        let mut pays = 0;
        for obligation in &state.obligations {
            let Obligation::Pay { cost, .. } = obligation else {
                continue;
            };
            pays += 1;
            for (kind, owed) in pips.iter_mut().enumerate() {
                *owed += u64::from(cost.cost[kind]);
                if cost.cost[kind] > 0 {
                    owed_kinds.insert(ManaTypeSet::bit(kind));
                }
            }
            for pair in &cost.hybrid {
                let pip = ManaTypeSet::hybrid(*pair);
                owed_kinds.insert(pip);
                hybrid.push(pip);
            }
        }
        // One color owed by one cost is already bounded by its own check.
        if owed_kinds.is_empty() || (owed_kinds.len() < 2 && pays < 2) {
            return true;
        }
        let pool = search.usable_for(&demand.purposes, &state.pool);
        // A partial matching can prove every subset bound at once. Assign
        // at most one pip per tap, keeping all modes for the full check if
        // a greedy choice strands a pip. This never selects a payment.
        let mut unmatched = pips;
        for (owed, available) in unmatched.iter_mut().zip(pool) {
            *owed = owed.saturating_sub(available);
        }
        // Each group is one exclusive choice: the supply of S is the pool
        // plus, per group, its best member counted inside S.
        let mut choices: Vec<[u64; KINDS]> = Vec::new();
        let mut groups: Vec<usize> = Vec::new();
        let mut exiles = GraveyardSupply::new();
        let mut exile_modes = Vec::new();
        let mut separate = Vec::new();
        for (index, source) in self.sources.iter().enumerate() {
            if !state.resources.present[index] {
                continue;
            }
            // Fixed mana, tapping abilities and convoke compete for one tap.
            let tap_group = choices.len();
            if state.resources.untapped[index] {
                if let Some(output) = &source.fixed {
                    choices.push(search.usable_for(&demand.purposes, output));
                }
                for color in source
                    .convoke_colors
                    .intersection(demand.convoke_pips)
                    .iter()
                {
                    let mut choice = [0; KINDS];
                    choice[color] = 1;
                    choices.push(choice);
                }
            }
            for (ability_index, ability) in source.abilities.iter().enumerate() {
                let uses = self.uses(&state.resources, index, ability_index) as u64;
                if uses == 0 {
                    continue;
                }
                if ability.tap_source && ability.graveyard_exile == 0 {
                    choices.extend(
                        ability
                            .outputs
                            .iter()
                            .map(|output| search.usable_for(&demand.purposes, output)),
                    );
                } else {
                    separate.push((uses, ability));
                }
            }
            let free = tap_group..choices.len();
            if !free.is_empty() {
                if hybrid.is_empty() {
                    for kind in owed_kinds.iter() {
                        if unmatched[kind] > 0
                            && choices[free.clone()].iter().any(|mode| mode[kind] > 0)
                        {
                            unmatched[kind] -= 1;
                            break;
                        }
                    }
                    if unmatched == [0; KINDS] {
                        return true;
                    }
                }
                groups.push(free.end);
            }
            for (uses, ability) in separate.drain(..) {
                let modes = ability
                    .outputs
                    .iter()
                    .map(|output| search.usable_for(&demand.purposes, output));
                match state.life.graveyard.checked_div(ability.graveyard_exile) {
                    Some(0) => continue,
                    Some(capacity) => {
                        let start = exile_modes.len();
                        exile_modes.extend(modes);
                        let alternative = if ability.tap_source {
                            free.clone()
                        } else {
                            0..0
                        };
                        exiles.add(capacity, uses, (start..exile_modes.len(), alternative));
                    }
                    None => {
                        choices.extend(
                            modes.map(|mode| mode.map(|amount| amount.saturating_mul(uses))),
                        );
                        groups.push(choices.len());
                    }
                }
            }
        }
        for obligation in &state.obligations {
            if let Obligation::Output { choices: modes, .. } = obligation {
                choices.extend(
                    modes
                        .iter()
                        .map(|output| search.usable_for(&demand.purposes, output)),
                );
                groups.push(choices.len());
            }
        }
        let within = |amounts: &[u64; KINDS], set: ManaTypeSet| -> u64 {
            set.iter()
                .fold(0_u64, |sum, kind| sum.saturating_add(amounts[kind]))
        };
        // Every non-empty subset of the owed kinds, largest first.
        for set in owed_kinds.nonempty_subsets() {
            let owed = within(&pips, set)
                + hybrid.iter().filter(|pip| pip.is_subset_of(set)).count() as u64;
            let best = |outputs: &[[u64; KINDS]]| {
                outputs
                    .iter()
                    .map(|choice| within(choice, set))
                    .max()
                    .unwrap_or(0)
            };
            let mut supply = within(&pool, set);
            let mut start = 0;
            for &end in &groups {
                if supply >= owed {
                    break;
                }
                supply = supply.saturating_add(best(&choices[start..end]));
                start = end;
            }
            if supply < owed && exiles.capacity > 0 {
                let extra = exiles.total(|(modes, free)| {
                    best(&exile_modes[modes.clone()]).saturating_sub(best(&choices[free.clone()]))
                });
                supply = supply.saturating_add(extra);
            }
            if supply < owed {
                return false;
            }
        }
        true
    }

    /// The over-tap criterion, asked of the board after the payment's taps:
    /// without one source's complete `output` (triggered bonuses included),
    /// `pool` still holds `cost` and the saved callers in `tail` stay payable.
    /// Callers first check that the pool exceeds the cost at all.
    fn is_surplus(&self, pool: &Mana, output: &Mana, cost: &ManaCost, tail: &[Obligation]) -> bool {
        let mut remaining = pool.clone();
        remaining.spend(output);
        if !remaining.can_pay(cost) {
            return false;
        }
        if tail.is_empty() {
            return true;
        }
        let mut obligations = vec![Obligation::mana(cost.clone())];
        obligations.extend_from_slice(tail);
        self.problem(&remaining, &obligations).is_feasible()
    }

    fn cached_search(
        &self,
        pool: Mana,
        obligations: Vec<Obligation>,
        policy: SourcePolicy,
    ) -> Option<Vec<PaymentStep>> {
        let uncached = || {
            #[cfg(test)]
            tests::SEARCHED.with(|searched| searched.set(searched.get() + 1));
            self.search(pool.clone(), obligations.clone(), policy)
        };
        let Some(cache) = self.cache else {
            return uncached();
        };
        let cached = cache
            .borrow()
            .entries
            .iter()
            .rev()
            .filter(|entry| {
                entry.life == self.life
                    && entry.life_colors == self.life_colors
                    && entry.policy == policy
                    && entry.pool == pool
                    && entry.obligations == obligations
            })
            .find_map(|entry| entry.path_for(&self.sources));
        #[cfg(feature = "benchmark")]
        crate::benchmark_payments::cache(cached.is_some());
        if let Some(path) = cached {
            debug_assert_eq!(
                path,
                uncached(),
                "cached payment witness differs from exact query"
            );
            return path;
        }
        let path = uncached();
        let mut cache = cache.borrow_mut();
        if cache.entries.len() == 64 {
            cache.entries.pop_front();
        }
        cache.entries.push_back(Arc::new(CachedPayment {
            sources: self.sources.clone(),
            life: self.life,
            life_colors: self.life_colors,
            pool,
            obligations,
            policy,
            path: path.clone(),
        }));
        path
    }

    /// A single mana-only spend can use the matched pool directly. A saved
    /// caller may need specific units left over, so its ordered witness still
    /// comes from the exact solver.
    fn indexed_plan(
        &self,
        pool: &Mana,
        obligations: &[Obligation],
        policy: SourcePolicy,
    ) -> Option<Option<Vec<PaymentStep>>> {
        let [Obligation::Pay {
            cost,
            taps: Taps::None,
        }, tail @ ..] = obligations
        else {
            return None;
        };
        if !tail
            .iter()
            .all(|owed| matches!(owed, Obligation::PayLife(_)))
        {
            return None;
        }
        if self.has_life_pips(obligations, policy) {
            return None;
        }
        if tail.is_empty() && pool.can_pay(cost) {
            return Some(Some(vec![PaymentStep::Spend]));
        }
        let demand = Demand::new(self.life, obligations, policy, self.life_colors)?;
        if let Some(payable) = demand.without_taps(pool) {
            return Some(payable.then(|| vec![PaymentStep::Spend]));
        }
        self.supply(policy, &OnceLock::new())
            .plan(&self.sources, pool, &demand)
    }

    /// `pool` plus every untapped fixed source's output.
    fn fixed_total(&self, pool: &Mana) -> Mana {
        let mut total = pool.clone();
        if let Some(scan) = self.unmodified_scan() {
            total.add(&scan.fixed_total);
            return total;
        }
        for source in self.sources.iter().filter(|s| s.untapped) {
            if let Some(output) = &source.fixed {
                total.add(output);
            }
        }
        total
    }

    fn unmodified_scan(&self) -> Option<&ScannedSources> {
        self.scan
            .filter(|base| Arc::ptr_eq(&base.sources, &self.sources))
    }

    fn supply<'a>(
        &'a self,
        policy: SourcePolicy,
        local: &'a OnceLock<SupplyIndex>,
    ) -> &'a SupplyIndex {
        let fixed = !policy.allows_activations();
        let supply = match self.unmodified_scan() {
            Some(base) if fixed => &base.fixed_supply,
            Some(base) => &base.supply,
            None => local,
        };
        supply.get_or_init(|| {
            if fixed {
                SupplyIndex::projected(
                    self.sources
                        .iter()
                        .map(|source| (source, true, std::iter::empty())),
                )
            } else {
                SupplyIndex::all(&self.sources)
            }
        })
    }

    /// Direct-class obligation shape, independent of whether `self.sources`
    /// has activated mana abilities.
    fn direct_shape<'a>(
        &self,
        obligations: &'a [Obligation],
        policy: SourcePolicy,
    ) -> Option<DirectPayment<'a>> {
        if self.has_life_pips(obligations, policy) {
            return None;
        }
        match obligations {
            [Obligation::Pay {
                cost,
                taps: Taps::None,
            }] => Some(DirectPayment {
                cost,
                split: None,
                taps: Taps::None,
            }),
            [Obligation::Pay {
                cost,
                taps: Taps::None,
            }, Obligation::Pay { cost: split, taps }]
                if policy.allows_activations()
                    && matches!(taps, Taps::Keyword | Taps::Any)
                    && split.purpose == cost.purpose
                    && split.mana_value == split.generic_requirement() =>
            {
                Some(DirectPayment {
                    cost,
                    split: Some(split),
                    taps: *taps,
                })
            }
            _ => None,
        }
    }

    /// The split shortcut subtracts the first payment from a common pool.
    /// Nongeneric mana can change the generic balance left by that payment.
    fn direct_split_is_fungible(&self, pool: &Mana, payment: &DirectPayment<'_>) -> bool {
        payment.split.is_none()
            || (!pool.has_nongeneric_mana()
                && self
                    .sources
                    .iter()
                    .filter_map(|source| source.fixed.as_ref())
                    .all(|output| !output.has_nongeneric_mana()))
    }

    /// Fixed mana is fungible within one spending purpose. A split tap
    /// adds capacity only if that permanent's mana cannot pay anything.
    fn direct_payable(&self, pool: &Mana, payment: &DirectPayment) -> bool {
        if payment.split.is_none() && pool.can_pay(payment.cost) {
            return true;
        }
        let mut total = pool.clone();
        let mut spare_taps = 0;
        for source in &*self.sources {
            let tap = source.direct_tap(payment.cost, payment.taps);
            if let Some(output) = tap.output {
                total.add(output);
            }
            spare_taps += u32::from(tap.spare());
        }
        payment.margin(&total, spare_taps).is_some()
    }

    /// The question as the direct answer reads it, or `None` when only the
    /// search is exact.
    ///
    /// Direct class: the obligations are one mana cost, optionally followed
    /// by one generic-only split of the same purpose that taps may pay
    /// (`help_obligations`), and no source offers a searched ability.
    /// Tapping a fixed source then only adds mana, and mana of one purpose
    /// only adds ways to pay, so affordability is one sum and the search's
    /// first witness is a single pass in source order. `FixedOnly` never
    /// searches abilities, so a lone cost is direct whatever the sources
    /// offer; it never taps for waterbend, so a split is not. The automatic
    /// prefix minimizes taps instead of taking them in order and stays with
    /// the search, as do counted taps, pending outputs and life.
    fn direct<'a>(
        &self,
        obligations: &'a [Obligation],
        policy: SourcePolicy,
    ) -> Option<DirectPayment<'a>> {
        let direct = self.direct_shape(obligations, policy)?;
        let searched = match policy {
            SourcePolicy::FixedOnly => false,
            SourcePolicy::All | SourcePolicy::ManaOnly => self
                .sources
                .iter()
                .any(|source| !source.abilities.is_empty()),
            SourcePolicy::AutomaticPrefix => true,
        };
        (!searched).then_some(direct)
    }

    /// The witness the search returns first, built without searching.
    ///
    /// The search spends as soon as the pool pays the cost and the split can
    /// still be covered afterwards, and until then taps the first fixed source
    /// whose tap leaves the whole payment possible. That skips only a
    /// worthless mana tap of a waterbend source the split needs. After the
    /// spend it covers the split the same way, preferring each source's mana
    /// tap to its waterbend tap. A feasible state stays feasible along this
    /// path, so the search never backtracks out of it and one pass in source
    /// order visits every decision it makes.
    fn direct_witness(&self, mut pool: Mana, payment: &DirectPayment) -> Option<Vec<PaymentStep>> {
        let cost = payment.cost;
        debug_assert!(
            cost.monocolored_hybrid().is_empty(),
            "monocolored hybrid pips must be announced before payment"
        );
        let owed = u32::from(cost.mana_value);
        let mut need = payment.split_generic();
        // Moving a fixed output into the pool leaves this slack unchanged.
        let mut total = pool.clone();
        let mut spare_taps = 0;
        let mut taps = Vec::with_capacity(self.sources.len());
        for source in self.sources.iter() {
            let tap = source.direct_tap(cost, payment.taps);
            if let Some(output) = tap.output {
                total.add(output);
            }
            spare_taps += u32::from(tap.spare());
            taps.push(tap);
        }
        let slack = payment.margin(&total, spare_taps)?;
        // What the untapped sources can still add towards the split.
        let mut ahead = taps.iter().map(|tap| tap.worth()).sum::<u32>();
        let mut tapped = vec![false; taps.len()];
        let mut path = Vec::new();
        let mut index = 0;
        while !(pool.can_pay(cost) && u32::from(pool.usable_total(cost)) - owed + ahead >= need) {
            let tap = *taps
                .get(index)
                .expect("a payable cost is paid before its fixed sources run out");
            let needed_for_split = tap.spare() && slack + spare_taps <= need;
            if let Some(output) = tap.output.filter(|_| !needed_for_split) {
                pool.add(output);
                ahead -= tap.worth();
                spare_taps -= u32::from(tap.spare());
                tapped[index] = true;
                path.push(PaymentStep::Fixed(tap.permanent));
            }
            index += 1;
        }
        path.push(PaymentStep::Spend);
        let Some(split) = payment.split else {
            return Some(path);
        };
        // Both costs have the same purpose and the split is generic, so every
        // legal spending choice leaves the same usable total. The witness
        // never chooses units or commits a hypothetical pool remainder.
        let mut have = u32::from(pool.usable_total(split)) - owed;
        for (tap, tapped) in taps.iter().zip(tapped) {
            if have >= need {
                break;
            }
            if tapped {
                continue;
            }
            let rest = ahead - tap.worth();
            match tap.output {
                Some(_) if have + tap.mana + rest >= need => {
                    have += tap.mana;
                    path.push(PaymentStep::Fixed(tap.permanent));
                }
                _ if tap.waterbend => {
                    need -= 1;
                    path.push(PaymentStep::Waterbend(tap.permanent));
                }
                _ => continue,
            }
            ahead = rest;
        }
        path.push(PaymentStep::Spend);
        Some(path)
    }

    /// A tap can supply fixed mana or pay a pip directly. Even ignoring
    /// competition between taps, the largest outputs must cover the pool's shortfall.
    /// Budgets below this lower bound have no witness. Other leading
    /// obligations retain the ordinary search's zero start.
    fn prefix_lower_bound(&self, pool: &Mana, obligations: &[Obligation]) -> usize {
        let Some(Obligation::Pay { cost, taps }) = obligations.first() else {
            return 0;
        };
        let mut need =
            u64::from(cost.mana_value).saturating_sub(u64::from(pool.usable_total(cost)));
        if need == 0 {
            return 0;
        }
        let convoke_pips = taps.convoke_pips(cost);
        let mut outputs: Vec<u64> = self
            .sources
            .iter()
            .filter(|source| source.untapped)
            .map(|source| {
                let fixed = source
                    .fixed
                    .as_ref()
                    .map_or(0, |output| u64::from(output.usable_total(cost)));
                let direct = source.pays_by_tap(*taps) && cost.generic_requirement() > 0
                    || !source.convoke_colors.intersection(convoke_pips).is_empty();
                fixed.max(u64::from(direct))
            })
            .collect();
        outputs.sort_unstable_by(|left, right| right.cmp(left));
        for (count, output) in outputs.into_iter().enumerate() {
            need = need.saturating_sub(output);
            if need == 0 {
                return count + 1;
            }
        }
        // No automatic prefix can fill the shortfall.
        self.sources.len() + 1
    }

    fn search(
        &self,
        pool: Mana,
        obligations: Vec<Obligation>,
        policy: SourcePolicy,
    ) -> Option<Vec<PaymentStep>> {
        let mut search = PaymentSearch::new(&obligations);
        // Offers need one executable witness, not a proof of the fewest taps.
        // Only a nested automatic prefix minimizes early commitments.
        if policy != SourcePolicy::AutomaticPrefix {
            return self.search_path(
                PaymentSearchState {
                    resources: self.resources(),
                    pool,
                    life: self.life,
                    obligations,
                    prefix: None,
                    mana_abilities_closed: false,
                },
                policy,
                &mut search,
            );
        }
        // Minimize taps before the first Spend without starving a saved caller.
        for budget in self.prefix_lower_bound(&pool, &obligations)..=self.sources.len() {
            search.clear_visited();
            if let Some(path) = self.search_path(
                PaymentSearchState {
                    resources: self.resources(),
                    pool: pool.clone(),
                    life: self.life,
                    obligations: obligations.clone(),
                    prefix: Some(budget),
                    mana_abilities_closed: false,
                },
                policy,
                &mut search,
            ) {
                return Some(path);
            }
        }
        None
    }
}

/// A pending payment owing only counted taps, and the permanents it already
/// holds for its other taps.
struct FreeTapPayment<'a> {
    cost: &'a TapCost,
    toward: Toward,
    held: SmallVec<[PermanentId; 2]>,
}

impl FreeTapPayment<'_> {
    fn suffices<A>(&self, game: &Game, player: PlayerId, payment: &Payment<A>) -> bool {
        game.tap_component_candidate_iter(player, &payment.operation, self.cost, self.toward)
            .filter(|id| !self.held.contains(id))
            .take(self.cost.count)
            .count()
            == self.cost.count
    }
}

/// A pending payment's hold on its own source, from what it still owes.
fn owed_reservation(payment: &Payment) -> Option<SourceReservation> {
    let Operation::Activation {
        source: ActivationSource::Permanent(permanent),
        ..
    } = payment.operation
    else {
        return None;
    };
    let owes = |how| payment.owes(&CostComponent::Source(how));
    Some(SourceReservation::owed(
        permanent,
        owes(How::Tapped),
        payment
            .owed
            .iter()
            .any(|part| matches!(part, CostComponent::Source(how) if how.leaves_battlefield())),
    ))
}

/// Completed CR 106.7 queries for one immutable target list.
#[derive(Default)]
pub(super) struct IndirectMana(std::cell::RefCell<Vec<(PlayerId, CardPredicate, ManaTypeSet)>>);

impl Game {
    /// A live reader exposes the actual producers on the spell or trigger.
    /// Hidden decklists alone must not introduce extra spend decisions.
    fn mana_sources_in_use(&self) -> bool {
        let reads = |facts: HistoryMask| facts.reads(HistoryMask::MANA_SOURCES);
        self.state.stack_objects.last().is_some_and(|object| {
            object
                .source_definition_id()
                .is_some_and(|id| reads(default_content_pack().transitive_history(id)))
        }) || [PlayerId(0), PlayerId(1)].into_iter().any(|player| {
            self.iter_battlefield_permanents(player)
                .any(|id| reads(self.characteristics(id).source_history_reads))
        })
    }

    /// Even without a current reader, spending one unit can leave a different
    /// kind of mana for a later spell (for example, mana from a Treasure).
    fn same_mana_source_reads(&self, left: ObjectId, right: ObjectId) -> bool {
        HistoryMask::mana_source_predicates()
            .iter()
            .all(|predicate| {
                self.recorded_object_matches_predicate(left, predicate, Asker::SourceNotKept)
                    == self.recorded_object_matches_predicate(
                        right,
                        predicate,
                        Asker::SourceNotKept,
                    )
            })
    }

    fn same_mana_producer(&self, left: ManaOrigin, right: ManaOrigin) -> bool {
        left.definition == right.definition
            && self.equivalent_mana_producers(left.object, right.object)
    }

    /// CR 106.4 and 106.13: amounts still available from each visible producer.
    pub(crate) fn pooled_mana_sources(
        &self,
        player: PlayerId,
        visible: &crate::flow::view::View<'_>,
    ) -> Vec<(ManaOrigin, PooledManaSource)> {
        let pool = &self.state.players[player.0].mana_pool;
        if pool.total() == 0 || !self.history_reads().reads(HistoryMask::MANA_SOURCES) {
            return Vec::new();
        }
        let mut sources: Vec<(ManaOrigin, PooledManaSource)> = Vec::new();
        for (origin, color, count) in pool.producer_runs() {
            let reference = visible.reference(origin.object);
            if reference == VisibleReference::default() {
                continue;
            }
            if let Some((_, pooled)) = sources.iter_mut().find(|(prior, pooled)| {
                *prior == origin
                    || (reference.definition.is_some()
                        && pooled.source.definition == reference.definition
                        && self.same_mana_producer(*prior, origin))
            }) {
                pooled.mana[color] += i32::from(count);
            } else {
                let mut amounts = [0; 6];
                amounts[color] = i32::from(count);
                sources.push((
                    origin,
                    PooledManaSource {
                        source: reference,
                        mana: amounts,
                    },
                ));
            }
        }
        sources
    }

    /// Mana abilities resolve at once (CR 605.3a), so an output that depends
    /// on the game reads the board when offered: a branch between two
    /// immediate outputs, or X mana of one chosen color.
    pub(crate) fn current_mana_output(
        &self,
        effect: &Effect,
        frame: &Frame,
        chosen: Option<&ValueChoice>,
    ) -> Option<Effect> {
        self.mana_output_with(effect, frame, chosen, &mut |of| self.mana_types(of, frame))
    }

    fn mana_output_with(
        &self,
        effect: &Effect,
        frame: &Frame,
        chosen: Option<&ValueChoice>,
        types: &mut impl FnMut(&ManaTypeSource) -> Option<ManaTypeSet>,
    ) -> Option<Effect> {
        match effect {
            Effect::If {
                condition,
                then,
                otherwise,
            } if crate::state::card::is_mana_output(effect) => {
                let holds = match frame.source_ref() {
                    Some(source) => self.check_source_condition(condition, frame.actor, source),
                    None => self.check_static_condition(condition, frame.actor),
                };
                let branch = if holds { then } else { otherwise };
                Some(
                    self.mana_output_with(&branch[0], frame, chosen, types)
                        .unwrap_or_else(|| branch[0].clone()),
                )
            }
            // "Add X {G} or X {W}": each side reads the board on its own.
            Effect::ChooseOne { options } => {
                let mut options = options.clone();
                for option in &mut options {
                    let [effect] = option.as_mut_slice() else {
                        return None;
                    };
                    if let Some(output) = self.mana_output_with(effect, frame, chosen, types) {
                        *effect = output;
                    }
                }
                Some(Effect::ChooseOne { options })
            }
            Effect::AddMana {
                mana,
                amount,
                until_end_of_combat: false,
            } if !matches!(amount, EffectValue::Fixed(1)) => {
                let mut output = Mana::default();
                for _ in 0..self.effect_value(amount, frame) {
                    output.add(mana);
                }
                Some(Effect::add_mana(output))
            }
            Effect::AddOneColorManaValue {
                amount,
                chosen_color,
                restriction,
                spend_effect,
                expiry,
            } => Some(crate::state::card::materialize_one_color_mana(
                self.effect_value(amount, frame),
                *chosen_color,
                restriction.as_ref(),
                spend_effect.as_ref(),
                chosen,
                *expiry,
            )),
            Effect::AddManaCombination {
                amount,
                colors,
                restriction,
            } => Some(crate::state::card::materialize_mana_combination(
                self.effect_value(amount, frame),
                colors,
                restriction.as_ref(),
            )),
            Effect::AddManaPerColor { predicate, of } => {
                let mut output = Mana::default();
                if let Some(of) = of {
                    for index in types(of)?.iter() {
                        output.mana[index] = 1;
                    }
                } else {
                    let colors =
                        self.colors_among_permanents(frame.actor, predicate, Asker::Frame(frame));
                    for color in Color::COLORS {
                        output.mana[color as usize] = u8::from(colors & color.bit() != 0);
                    }
                }
                Some(Effect::add_mana(output))
            }
            Effect::AddManaOfType { of } => {
                let outputs: Vec<Mana> = types(of)?.iter().map(one_mana_of_type).collect();
                Some(match <[Mana; 1]>::try_from(outputs) {
                    Ok([only]) => Effect::add_mana(only),
                    Err(outputs) if outputs.is_empty() => Effect::add_mana(Mana::default()),
                    Err(outputs) => Effect::mana_choice(outputs),
                })
            }
            _ => None,
        }
    }

    /// The types `of` names for the frame's controller as the board stands.
    /// A missing payer is unresolved. A real payer can yield an empty set.
    fn mana_types(&self, of: &ManaTypeSource, frame: &Frame) -> Option<ManaTypeSet> {
        let mut types = ManaTypeSet::EMPTY;
        match of {
            ManaTypeSource::ColorsAmong(predicate) => {
                let colors =
                    self.colors_among_permanents(frame.actor, predicate, Asker::Frame(frame));
                for color in Color::COLORS {
                    if colors & color.bit() != 0 {
                        types.insert(ManaTypeSet::of(color));
                    }
                }
            }
            ManaTypeSource::LastNoted => {
                if let Some(id) = frame
                    .source()
                    .and_then(|source| self.state.permanent_of(source))
                {
                    if let Some(permanent) = self.state.permanents[id].as_ref() {
                        types = permanent.noted_mana_types;
                    }
                }
            }
            ManaTypeSource::ColorsOfExiledWithSource => {
                if let Some(linked) = self.linked_ability_source(frame) {
                    let added = self.global_added_colors();
                    let colors = self.state.exiled_with(linked).fold(0, |colors, object| {
                        colors | self.state[object].color_bits() | added
                    });
                    for color in Color::COLORS {
                        if colors & color.bit() != 0 {
                            types.insert(ManaTypeSet::of(color));
                        }
                    }
                }
            }
            ManaTypeSource::CouldProduce(predicate) => {
                types = self.indirect_mana_types(frame, predicate, None);
            }
            ManaTypeSource::PaidCouldProduce => {
                let object = frame.env.spent.paid_as(How::Sacrificed).next()?;
                let id = self.state.permanent_of(object)?;
                types = self.permanent_producible_mana_types_on(&self.layer_board(), [id]);
            }
        }
        Some(types)
    }

    pub(super) fn indirect_mana_types(
        &self,
        frame: &Frame,
        predicate: &CardPredicate,
        cache: Option<&IndirectMana>,
    ) -> ManaTypeSet {
        // Type-line and color tests cannot depend on the asking object's identity or X.
        let shared = predicate.only_type_line_and_colors();
        let cache = cache.filter(|_| shared);
        if let Some(cache) = cache {
            if let Some((_, _, types)) = cache
                .0
                .borrow()
                .iter()
                .find(|(actor, p, _)| *actor == frame.actor && p == predicate)
            {
                return *types;
            }
        }
        let board = self.layer_board();
        let sources = board
            .matching_permanents(self, frame.actor, predicate, Asker::Frame(frame))
            .map(|(id, _)| id);
        let types =
            self.reachable_mana_types(&board, sources, shared.then_some((frame.actor, predicate)));
        if let Some(cache) = cache {
            cache
                .0
                .borrow_mut()
                .push((frame.actor, predicate.clone(), types));
        }
        types
    }

    /// CR 106.7: union the outputs reachable from these permanents, ignoring
    /// activation costs and restrictions. A cycle contributes only the types
    /// its members can obtain independently, so visit each source once.
    pub(super) fn permanent_producible_mana_types_on(
        &self,
        board: &LayerBoard,
        sources: impl IntoIterator<Item = PermanentId>,
    ) -> ManaTypeSet {
        self.reachable_mana_types(board, sources, None)
    }

    fn reachable_mana_types(
        &self,
        board: &LayerBoard,
        sources: impl IntoIterator<Item = PermanentId>,
        seeded: Option<(PlayerId, &CardPredicate)>,
    ) -> ManaTypeSet {
        let mut sources: SmallVec<[PermanentId; 4]> = sources.into_iter().collect();
        let mut types = ManaTypeSet::EMPTY;
        let mut next = 0;
        while next < sources.len() && types != ManaTypeSet::ANY {
            let id = sources[next];
            next += 1;
            self.collect_view_mana_types(
                id,
                board.view(id),
                &mut types,
                &mut |source, predicate| {
                    // All matches of the initial query are already queued, even in a cycle.
                    if seeded == Some((source.actor, predicate)) {
                        return;
                    }
                    // Queue indirect sources instead of recursing into the same cycle.
                    for (other, _) in board.matching_permanents(
                        self,
                        source.actor,
                        predicate,
                        Asker::Frame(source),
                    ) {
                        if !sources.contains(&other) {
                            sources.push(other);
                        }
                    }
                },
            );
        }
        types
    }

    /// CR 106.7: the types one permanent's abilities could add. Indirect
    /// "could produce" sources go to `indirect`, which decides whether to follow them.
    pub(super) fn collect_view_mana_types(
        &self,
        id: PermanentId,
        view: &Characteristics,
        types: &mut ManaTypeSet,
        indirect: &mut dyn FnMut(&Frame, &CardPredicate),
    ) {
        let permanent = self.live_permanent(id);
        for ability in &view.mana_abilities {
            types.insert(mana_types_of(&ability.mana));
        }
        if view.activated_abilities.is_empty() {
            return;
        }
        let mut source = Frame::new(permanent.controller, Vec::new());
        source.bind_source(Some(permanent.object), Some(permanent.object));
        for ability in &view.activated_abilities {
            if ability.zone != ActivationZone::Battlefield {
                continue;
            }
            source.env_mut().x = i32::from(ability.mana_cost.x > 0);
            let mut resolve_types = |of: &ManaTypeSource| {
                let ManaTypeSource::CouldProduce(predicate) = of else {
                    return self.mana_types(of, &source);
                };
                indirect(&source, predicate);
                Some(ManaTypeSet::EMPTY)
            };
            for effect in ability.effects.all_effects() {
                let current = self.mana_output_with(
                    effect,
                    &source,
                    permanent.chosen.as_deref(),
                    &mut resolve_types,
                );
                for mana in mana_output_choices(current.as_ref().unwrap_or(effect))
                    .iter()
                    .flatten()
                {
                    types.insert(mana_types_of(mana));
                }
            }
        }
    }

    /// Resolve the announced text against the board at this point in payment.
    fn upfront_mana_outputs(
        &self,
        player: PlayerId,
        source: Option<ObjectId>,
        effect: &Effect,
        chosen: Option<&ValueChoice>,
        spent: PaymentReceipt,
    ) -> Vec<Mana> {
        let mut frame = Frame::new(player, Vec::new());
        frame.bind_source(source, source);
        frame.env_mut().spent = spent;
        self.concrete_mana_outputs(effect, &frame, chosen)
    }

    fn concrete_mana_outputs(
        &self,
        effect: &Effect,
        frame: &Frame,
        chosen: Option<&ValueChoice>,
    ) -> Vec<Mana> {
        if let Effect::AddManaCombination {
            amount,
            colors,
            restriction,
        } = effect
        {
            return crate::state::card::mana_combination_outputs(
                self.effect_value(amount, frame),
                colors,
                restriction.as_ref(),
            );
        }
        let output = self.current_mana_output(effect, frame, chosen);
        mana_output_choices(output.as_ref().unwrap_or(effect))
            .expect("an announced mana ability has a mana output")
    }

    pub(crate) fn capture_priority_mana(&mut self, player: PlayerId) {
        if self
            .card_capture
            .as_ref()
            .and_then(|cards| cards.exposure.as_ref())
            .is_none()
            || player != self.active_player()
        {
            return;
        }
        let model = PaymentModel::current(self, player, None);
        let can_forage = LazyCell::new(|| {
            let reserved = self.reserved_graveyard_exiles();
            self.forage_food_candidates(player, Asker::Rules)
                .next()
                .is_some()
                || self
                    .graveyard_objects(player)
                    .filter(|id| !reserved.contains(id))
                    .nth(usize::from(FORAGE_CARDS - 1))
                    .is_some()
        });
        let (_, net) = model.source_bounds(
            &model.resources(),
            None,
            |_, output| (0, u64::from(output.total())),
            |_, _, ability| {
                if model.life.can_pay(ability.life_cost)
                    && model.life.graveyard >= ability.graveyard_exile
                    && (!ability.facts.forage || *can_forage)
                    && ability
                        .collect_evidence
                        .is_none_or(|min| self.has_evidence(self.graveyard_objects(player), min, 0))
                {
                    (0, ability.max_net())
                } else {
                    (0, 0)
                }
            },
            |_| false,
            |_, _| false,
        );
        let supply = net + u64::from(self.pooled_mana(player).total());
        if let Some(turn) = self
            .exposure_mut()
            .and_then(|capture| capture.mana_turns[player.0].last_mut())
        {
            turn.available = turn.available.max(turn.paid + supply);
        }
    }

    fn announced_tapped_return<A>(&self, payment: &Payment<A>) -> Option<TappedReturn> {
        if !payment.owes_mana() {
            return None;
        }
        TappedReturn::owed(
            &payment.owed,
            self.payment_source_object(&payment.operation),
            |cost, toward| self.return_excluded_permanent(&payment.operation, cost, toward),
        )
    }

    /// Resolution callers yield `None` because they owe no announced return cost.
    fn closed_mana_callers<'a>(
        &'a self,
        player: PlayerId,
        decisions: impl Iterator<Item = &'a Decision> + 'a,
    ) -> impl Iterator<Item = Option<&'a Payment>> + 'a {
        let announced = move |payer, payment: &'a Payment| {
            (payer == player && !payment.stage.mana_abilities_open()).then_some(Some(payment))
        };
        let pending = match &self.pending_choice {
            Some(PendingChoice::Pay { player, payment }) => announced(*player, payment),
            _ => None,
        };
        let suspended = decisions.filter_map(move |decision| {
            let progress = match decision {
                Decision::Payment(progress) => progress,
                Decision::ManaSpend {
                    player, completion, ..
                } => match completion.as_ref() {
                    SpendCompletion::Announced(payment) => {
                        return announced(*player, payment);
                    }
                    SpendCompletion::Resolution(progress) => progress,
                    _ => return None,
                },
                _ => return None,
            };
            (progress.player == player && !progress.mana_abilities_open()).then_some(None)
        });
        pending.into_iter().chain(suspended)
    }

    fn close_mana_abilities(
        &self,
        model: &mut PaymentModel<'_>,
        player: PlayerId,
        payment: Option<&Payment>,
    ) {
        let awaiting =
            payment.is_some_and(|payment| self.awaiting_return_needs_tap(player, payment));
        model.close_mana_abilities(
            self,
            self.with_layer_board(|board| board.arithmetic),
            awaiting,
        );
    }

    fn reserve_mana_callers<'a>(
        &self,
        model: &mut PaymentModel<'_>,
        decisions: impl Iterator<Item = &'a Decision>,
    ) {
        for decision in decisions {
            let progress = match decision {
                Decision::ManaSpend { completion, .. } => match completion.as_ref() {
                    SpendCompletion::Announced(payment) => {
                        self.reserve_announced_payment(payment, model);
                        continue;
                    }
                    SpendCompletion::Resolution(progress) => progress,
                    _ => continue,
                },
                Decision::Payment(progress) | Decision::Behold(progress) => progress,
                Decision::ManaUpfront { .. } => {
                    self.reserve_mana_upfront(decision, |r| model.reserve_source(r));
                    continue;
                }
                _ => continue,
            };
            self.reserve_receipt_counters(&progress.receipt, model);
        }
    }

    // The fork replays saved callers separately. Only in-flight activations
    // can change their reservations as search takes steps.
    fn reserve_mana_upfronts(&self, mut reserve: impl FnMut(SourceReservation)) {
        if let Some(suspended) = &self.state.suspended_decision {
            for decision in suspended.decisions().rev() {
                self.reserve_mana_upfront(decision, &mut reserve);
            }
        }
    }

    fn reserve_mana_upfront(
        &self,
        decision: &Decision,
        mut reserve: impl FnMut(SourceReservation),
    ) {
        let Decision::ManaUpfront {
            permanent,
            activation,
            departure_remaining,
            ..
        } = decision
        else {
            return;
        };
        for reservation in SourceReservation::mana_activation(
            *permanent,
            activation.tap_source,
            activation.source_departure.is_some(),
            activation.remove_counters,
        ) {
            reserve(reservation);
        }
        for object in activation.chosen.paid_as(activation.departure_how()) {
            if let Some(chosen) = self.state.permanent_of(object) {
                reserve(SourceReservation::owed(chosen, false, true));
            }
        }
        for object in activation.chosen.paid_as(How::Tapped) {
            if let Some(chosen) = self.state.permanent_of(object) {
                // The activation may tap and then sacrifice the same object.
                reserve(if *departure_remaining == 0 {
                    SourceReservation::owed(chosen, true, false)
                } else {
                    SourceReservation::tap(chosen)
                });
            }
        }
    }

    pub(super) fn teamwork_sources<'a>(
        &self,
        model: &'a PaymentModel<'_>,
        waterbend: bool,
    ) -> TeamworkSources<'a> {
        let sources = model.sources.as_slice();
        let positions = sources
            .iter()
            .enumerate()
            .map(|(index, source)| (source.permanent, index))
            .collect();
        // A distinct ordinal per chosen tap cost preserves both membership
        // and equality of roles without rescanning every ability per creature.
        let mut chosen_by = FastHashMap::<_, Vec<_>>::default();
        for (index, choice) in sources
            .iter()
            .flat_map(|s| &s.abilities)
            .filter_map(|a| a.chosen.as_ref())
            .filter(|c| c.how == How::Tapped)
            .enumerate()
        {
            for &id in choice.candidates.iter() {
                chosen_by.entry(id).or_default().push(index);
            }
        }
        TeamworkSources {
            sources,
            positions,
            chosen_by,
            waterbend,
            stateful: self
                .with_layer_board(|board| board.arithmetic)
                .stateful_tap(),
        }
    }

    /// CR 702.194a: check the mana left by each completing teamwork tap set.
    /// Independent mana sources can reserve these taps in the same model;
    /// ordered or suspended payments, and payments still owing a board cost,
    /// read the board with the taps applied.
    pub(super) fn retain_payable_teamwork_taps(
        &self,
        player: PlayerId,
        payment: &Payment,
        owed: i64,
        selected: &[ObjectId],
        candidates: &mut Vec<(PermanentId, i64)>,
    ) {
        let Some(first) = candidates.first() else {
            return;
        };
        let help = payment.help_source().for_remaining_cost(payment.mana().0);
        let model = PaymentModel::for_payment(self, player, None, payment, help);
        let pool = self.pooled_mana(player);
        let obligations = self.announced_obligations(player, payment, false, 0);
        let independent = model.coupled.is_none()
            && self.state.suspended_decision.is_none()
            && !payment.owed.iter().any(|component| {
                matches!(
                    component,
                    CostComponent::Sacrifice(..)
                        | CostComponent::ReturnToHand(..)
                        | CostComponent::Tap(..)
                )
            });
        let mut taps: Vec<_> = selected
            .iter()
            .filter_map(|object| self.state.permanent_of(*object))
            .collect();
        let sources = self.teamwork_sources(&model, payment.waterbends());
        let mut can_finish = |&(id, power): &(PermanentId, i64)| {
            taps.push(id);
            let mut test = |taps: &[PermanentId]| {
                let on_board = || {
                    self.with_teamwork_tapped(taps)
                        .modeled_payment_possible(player, payment, None)
                };
                if !independent {
                    return on_board();
                }
                let mut remaining = model.clone();
                for &tap in taps {
                    remaining.reserve(SourceReservation::tap(tap));
                }
                let payable = remaining.problem(&pool, &obligations).is_feasible();
                debug_assert_eq!(
                    payable,
                    on_board(),
                    "teamwork tap reservation differs from board"
                );
                payable
            };
            let payable = self.any_teamwork_taps(&sources, player, owed - power, &taps, &mut test);
            taps.pop();
            payable
        };
        // crew_candidates already checked that each first tap leaves enough
        // power. If none compete for mana, they all leave the same payment.
        if candidates.len() == 1
            || independent && candidates.iter().all(|&(id, _)| !sources.competes(id))
        {
            if !can_finish(first) {
                candidates.clear();
            }
            return;
        }
        // With no prior source reservations, equal power and mana profiles
        // leave the same supply, even across different printed creatures.
        let reps = if independent && model.unmodified_scan().is_some() {
            let mut classes = SourceClassCache::new(&model, &obligations, &[]);
            Some(
                candidates
                    .iter()
                    .enumerate()
                    .map(|(position, &(id, power))| {
                        let &index = sources.positions.get(&id)?;
                        let rep =
                            classes.get_matching(index, power, |_, a, b| a.same_payment_profile(b));
                        if rep.is_none() {
                            classes.insert(index, power, position);
                        }
                        rep
                    })
                    .collect(),
            )
        } else {
            self.interchangeable_permanent_reps(candidates.iter().map(|&(id, _)| Some(id)))
        };
        if let Some(reps) = reps {
            let mut answers = Vec::with_capacity(candidates.len());
            candidates.retain(|candidate| {
                let payable = match reps[answers.len()] {
                    Some(rep) => {
                        debug_assert_eq!(answers[rep], can_finish(candidate));
                        answers[rep]
                    }
                    None => can_finish(candidate),
                };
                answers.push(payable);
                payable
            });
        } else {
            candidates.retain(can_finish);
        }
    }

    /// What tapping each of `creatures`, beside its power, as part of casting
    /// `object` takes from the mana that pays for the spell.
    pub(super) fn spell_tap_uses(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: &crate::flow::game::CastChoices,
        creatures: &[(PermanentId, i64)],
    ) -> Vec<TapUse> {
        // An assisting tap, another chosen cost, or a board that reads taps
        // can tell apart creatures that make the same mana.
        let mana_only = self
            .unpriced_spell_cost(player, object, cast)
            .is_some_and(|cost| {
                self.spell_help_source(object, cast, &cost)
                    .live(self, player)
                    .is_empty()
            })
            && self
                .spell_cost_branches(object, cast)
                .iter()
                .flatten()
                .all(|part| matches!(part, CostComponent::Mana { .. }))
            && !self
                .with_layer_board(|board| board.arithmetic)
                .stateful_tap();
        let model = mana_only
            .then(|| PaymentModel::for_teamwork(self, player, HelpSource::Fixed(Help::default())));
        let Some(model) = model.filter(|model| model.coupled.is_none()) else {
            let reps =
                self.interchangeable_permanent_reps(creatures.iter().map(|&(id, _)| Some(id)));
            return (0..creatures.len())
                .map(|index| TapUse {
                    like: reps.as_ref().and_then(|reps| reps[index]),
                    free: false,
                })
                .collect();
        };
        let chosen = model.chosen_candidate_sets([]);
        let sources: Vec<_> = model
            .sources
            .iter()
            .filter(|source| {
                source.pays_tapped(false)
                    || chosen.iter().any(|ids| ids.contains(&source.permanent))
            })
            .collect();
        // The first creature of each kind: its position, power, and mana
        // source unless its tap is free.
        let mut kinds: Vec<(usize, i64, Option<&ManaSource>)> = Vec::new();
        creatures
            .iter()
            .enumerate()
            .map(|(index, &(id, power))| {
                let source = sources
                    .iter()
                    .find(|source| source.permanent == id)
                    .copied();
                let free = source.is_none() && !chosen.iter().any(|ids| ids.contains(&id));
                let like = kinds
                    .iter()
                    .find(|&&(_, kind_power, kind)| {
                        kind_power == power
                            && match (kind, source) {
                                (Some(a), Some(b)) => {
                                    a.untapped == b.untapped
                                        && a.same_payment_profile(b)
                                        && chosen.iter().all(|ids| {
                                            ids.contains(&a.permanent) == ids.contains(&id)
                                        })
                                }
                                (None, None) => free,
                                _ => false,
                            }
                    })
                    .map(|&(position, ..)| position);
                if like.is_none() && (free || source.is_some()) {
                    kinds.push((index, power, source));
                }
                TapUse { like, free }
            })
            .collect()
    }

    /// Splits creatures a teamwork payment may tap into those whose tap can
    /// change the payment, grouped by power and payment role, and those
    /// that tap free.
    pub(super) fn split_teamwork_taps(
        &self,
        sources: &TeamworkSources<'_>,
        player: PlayerId,
        tapped: &[PermanentId],
    ) -> (Vec<(i64, Vec<PermanentId>)>, Vec<(PermanentId, i64)>) {
        let (competing, plain): (Vec<_>, Vec<_>) = self
            .untapped_creature_powers(player, None, crate::state::payment::Toward::Teamwork)
            .filter(|(id, power)| *power > 0 && !tapped.contains(id))
            .partition(|&(id, _)| sources.competes(id));
        // A tap that changes the board is only like another when the two
        // permanents are; otherwise equal mana roles are enough.
        let reps = sources
            .stateful
            .then(|| self.interchangeable_permanent_reps(competing.iter().map(|&(id, _)| Some(id))))
            .flatten();
        let same_role = |left: usize, right: usize| {
            if sources.stateful {
                let class = |index| reps.as_ref().and_then(|reps| reps[index]).unwrap_or(index);
                return class(left) == class(right);
            }
            let (left, right) = (competing[left].0, competing[right].0);
            sources
                .source(left)
                .zip(sources.source(right))
                .is_some_and(|(left, right)| left.same_payment_profile(right))
                && sources.chosen_by.get(&left) == sources.chosen_by.get(&right)
        };
        let mut kinds: Vec<(i64, Vec<PermanentId>)> = Vec::new();
        let mut leaders: Vec<usize> = Vec::new();
        for (index, &(id, power)) in competing.iter().enumerate() {
            match kinds
                .iter_mut()
                .zip(&leaders)
                .find(|((p, _), &leader)| *p == power && same_role(leader, index))
            {
                Some(((_, ids), _)) => ids.push(id),
                None => {
                    kinds.push((power, vec![id]));
                    leaders.push(index);
                }
            }
        }
        (kinds, plain)
    }

    fn shared_payment_sources(&self, player: PlayerId) -> &ScannedSources {
        let slot = &self.state.payment_sources[player.0];
        if let Some(scan) = slot.get() {
            debug_assert_eq!(
                *scan.sources,
                *self.payment_sources(player).sources,
                "stale payment sources"
            );
            return scan;
        }
        slot.get_or_init(|| Arc::new(self.payment_sources(player)))
    }

    /// Resolve the fixed life suffixes through the actual event path,
    /// including damage prevention and life gain replacements.
    fn mana_suffix_life_delta(
        &self,
        player: PlayerId,
        object: ObjectId,
        suffix: &[Effect],
    ) -> Option<i32> {
        if is_payment_inert_mana_suffix(suffix) || last_counter_sacrifice(suffix).is_some() {
            return Some(0);
        }
        if !matches!(
            suffix,
            [Effect::GainLife {
                who: PlayerSelector::You | PlayerSelector::EachOpponent,
                amount: EffectValue::Fixed(_)
            }] | [Effect::DealDamage {
                what: ObjectSelector::Players(PlayerSelector::You),
                amount: EffectValue::Fixed(_),
                by: None,
                ..
            }]
        ) {
            return None;
        }
        let mut fork = self.fork_unobserved();
        *fork.state.suspended_decision_mut() = None;
        let mut frame = Frame::new(player, suffix.to_vec());
        frame.bind_source(Some(object), Some(object));
        fork.run_execution(frame.with_root(RootCompletion::Continue))
            .ok()?;
        let before = self.state.revisions();
        let after = fork.state.revisions();
        // A replacement choice or a write beyond the payer's life, an
        // opponent's life gain and turn history needs a game transition
        // before it can be included in the payment witness.
        if fork.state.suspended_decision.is_some()
            || fork.is_game_over()
            || self.state.players[1 - player.0].life > fork.state.players[1 - player.0].life
            || before
                != (crate::flow::game::Revisions {
                    life: before.life,
                    history: before.history,
                    ..after
                })
        {
            return None;
        }
        let life = self.state.players[player.0].life;
        let delta = fork.state.players[player.0].life.saturating_sub(life);
        // Continue leaves LifeChanged pending, before the source-less Speed
        // trigger can affect the fork's revisions.
        if delta < 0 && self.life_loss_triggers_speed(player) {
            return None;
        }
        Some(delta)
    }

    /// Every permanent `player` controls as a mana source, before any
    /// reservation: a function of the game alone.
    fn payment_sources(&self, player: PlayerId) -> ScannedSources {
        let limits = LazyCell::new(|| self.activation_limits(player));
        let board = self.layer_board();
        let foods = LazyCell::new(|| {
            let mut candidates = self.forage_food_candidates(player, Asker::Rules).peekable();
            let available = candidates.peek().is_some();
            let supplies_rules = candidates.any(|food| {
                self.supplies_payment_rules(self.live_permanent(food).object, board.view(food))
            });
            (available, supplies_rules)
        });
        let delayed = !self.state.delayed_triggers.is_empty();
        let may_trigger = delayed
            || board
                .mana_trigger_sources
                .iter()
                .any(|sources| !sources.is_empty());
        let triggers = LazyCell::new(|| {
            let mut triggers: Vec<_> = self.mana_triggers(&board).collect();
            // Only planning can discard individual trigger origins. Combine before
            // matching the same delayed predicate against every candidate tap.
            if delayed {
                triggers.dedup_by(|next, previous| {
                    if previous.printed_index.is_some()
                        || next.printed_index.is_some()
                        || previous.controller != next.controller
                        || previous.who != next.who
                        || previous.only_for != next.only_for
                        || previous.predicate != next.predicate
                    {
                        return false;
                    }
                    match (&mut previous.output, &next.output) {
                        (
                            Cow::Owned(TriggeredManaOutput::Fixed(total)),
                            Cow::Owned(TriggeredManaOutput::Fixed(extra)),
                        ) => {
                            total.add(extra);
                            true
                        }
                        _ => false,
                    }
                });
            }
            triggers
        });
        let multipliers = board
            .arithmetic
            .flags
            .has(PaymentMask::MANA_MULTIPLIERS)
            .then(|| self.tap_multipliers(player, &board).collect::<Vec<_>>());
        let kind = crate::state::card::Restriction::CantActivateAbilities;
        let barred = self.has_activation_bars(&board, player);
        let restricted =
            self.state.effects.has_restriction(kind) || board.has_restriction(kind) || barred;
        let locked =
            self.activation_lock(player, Some(&board)) == super::effects::ActivationLock::All;
        let mut reads = if locked
            || restricted
            || multipliers.is_some()
            // Releasing a link can change supplies_payment_rules without a board write.
            || !self.state.exile_links.is_empty()
            || (may_trigger && board.has_feature(BoardFeature::TriggerDoubler))
        {
            None
        } else {
            board.fixed_activation_reads(player)
        };
        let mut only_time_taps = !may_trigger && !restricted && multipliers.is_none();
        let mut sources = Vec::with_capacity(self.state.zones.battlefield_objects(player).len());
        let permanents = || {
            self.iter_battlefield_permanents(player)
                .filter_map(|id| board.get(id).map(|raw| (id, raw)))
        };
        // The census compares layered abilities and rules references. Its slots
        // follow the scan, including permanents retained only for other costs.
        let quiet = LazyCell::new(|| {
            !may_trigger
                && self.possible_trigger_kinds() == super::triggers::EventMask::NONE
                && !self.state.effects.has_replacement()
                && board.replacement_sources.iter().all(|ids| ids.is_empty())
        });
        let plain_life = LazyCell::new(|| {
            *quiet
                && self.state.effects.is_empty()
                && board
                    .player_modifications
                    .iter()
                    .all(|rules| rules.is_empty())
                && !board.arithmetic.has_life_modifiers()
                && !self.is_game_over()
        });
        let damage_reps = LazyCell::new(|| {
            if !*quiet {
                return None;
            }
            self.interchangeable_permanent_reps(permanents().map(|(id, _)| Some(id)))
        });
        for (permanent, raw) in permanents() {
            let source = self.state.permanents[permanent].as_ref().unwrap();
            let mut mana_source = ManaSource {
                permanent,
                object: source.object,
                untapped: !source.tapped,
                fixed: None,
                abilities: Vec::new(),
                keyword: false,
                convoke_colors: ManaTypeSet::EMPTY,
                owed: false,
                waterbend: !source.tapped && raw.has_waterbend_type(),
            };
            // Every permanent remains available for other costs (tap, sacrifice, waterbend).
            if locked
                // Intrinsic mana still requires a tap after activation taxes.
                || (raw.activated_abilities.is_empty()
                    && (source.tapped || raw.mana_abilities.is_empty()))
                || (restricted
                    && (self.activations_prohibited_on(&board, permanent)
                        || (barred && self.activation_barred_for(&board, player, permanent))))
            {
                sources.push(mana_source);
                continue;
            }
            let can_tap = LazyCell::new(|| {
                !source.tapped
                    && (!source.without_continuous_control
                        || !self.summoning_sick_for_activation(&board, permanent, raw))
            });
            let multiplier = LazyCell::new(|| {
                multipliers.as_ref().map_or(1, |rules| {
                    self.matching_tap_multiplier(permanent, &board, rules.iter().copied())
                })
            });
            let matched = LazyCell::new(|| self.tap_bonuses(&triggers, player, permanent, raw));
            let tap_bonuses = || if may_trigger { matched.as_slice() } else { &[] };
            let characteristics = self.finalized_view(&board, source.controller, permanent, raw);
            let tap = if source.tapped {
                None
            } else {
                fixed_output(raw, &characteristics)
            };
            let fixed_index = tap.as_ref().and_then(|tap| tap.activation);
            let (fixed, fixed_choice) = if let Some(tap) = tap.filter(|_| *can_tap) {
                Self::fixed_tap_payment(tap.mana, *multiplier, tap_bonuses())
            } else {
                (None, None)
            };
            mana_source.fixed = fixed;
            for (index, ability) in characteristics.activated_abilities.iter().enumerate() {
                if Some(index) == fixed_index || ability.restrictions.requires_priority() {
                    continue;
                }
                let Some((output, suffix)) = ability.mana_parts() else {
                    continue;
                };
                let tap_source = ability.taps_source();
                if tap_source && !*can_tap {
                    continue;
                }
                // Tap and layer changes already invalidate the scan. Other costs,
                // timing and suffixes can read state beyond the board, even when
                // the activation is currently unavailable.
                let remove_counters = ability.remove_counters();
                let source_departure = ability.source_departure();
                if reads.is_some()
                    && (!ability.restrictions.is_none()
                        || ability.ninjutsu
                        || source_departure.is_some()
                        || remove_counters.is_some()
                        || ability.tap_cost().is_some()
                        || ability.mana_exile().is_some()
                        || ability.sacrifice().is_some()
                        || !is_payment_inert_mana_suffix(suffix))
                {
                    reads = None;
                }
                if self
                    .check_activation_terms(player, source.object, ability)
                    .is_err()
                    || self.activation_used(source, ability, *limits)
                    || !source.can_pay_counters(ability, 0)
                {
                    continue;
                }
                let chosen = self.mana_cost_choice(&board, player, permanent, ability);
                let paid = chosen
                    .as_ref()
                    .filter(|_| output.context_reads().reads(ContextMask::PAID_COST));
                let paid_output = paid.is_some();
                let mut repeat_outputs = None;
                let outputs = if let (
                    Some(cost),
                    Effect::AddManaOfType {
                        of: ManaTypeSource::PaidCouldProduce,
                    },
                ) = (paid, output)
                {
                    let mut lands = LandOutputs::with_capacity_and_hasher(
                        cost.candidates.len(),
                        Default::default(),
                    );
                    let mut union = ManaTypeSet::EMPTY;
                    let mut empty = false;
                    for &id in cost.candidates.iter() {
                        let types = self.permanent_producible_mana_types_on(&board, [id]);
                        lands.insert(id, types);
                        union.insert(types);
                        empty |= types.is_empty();
                    }
                    if lands.is_empty() {
                        continue;
                    }
                    // Only single-activation modes can be deduplicated.
                    repeat_outputs = Some(Arc::new(lands));
                    Some(
                        union
                            .iter()
                            .map(one_mana_of_type)
                            .chain(empty.then(Mana::default))
                            .collect(),
                    )
                } else if let Some(cost) = paid {
                    // The ordered search commits the exact choice. The supply
                    // scan only needs distinct possible outputs across payers.
                    let mut seen = FastHashSet::default();
                    let outputs: Vec<_> = cost
                        .candidates
                        .iter()
                        .flat_map(|&candidate| {
                            let mut spent = PaymentReceipt::default();
                            spent.contribute(
                                self.live_permanent(candidate).object,
                                cost.how,
                                Toward::Printed,
                            );
                            self.upfront_mana_outputs(
                                player,
                                Some(source.object),
                                output,
                                source.chosen.as_deref(),
                                spent,
                            )
                        })
                        .filter(|mana| seen.insert(mana.clone()))
                        .collect();
                    (!outputs.is_empty()).then_some(outputs)
                } else if ability.mana_cost.x > 0 {
                    // Only the color domain is known until the fork announces X.
                    reads = None;
                    let mut frame = Frame::new(player, Vec::new());
                    frame.bind_source(Some(source.object), Some(source.object));
                    frame.env_mut().x = 1;
                    Some(self.concrete_mana_outputs(output, &frame, source.chosen.as_deref()))
                } else {
                    mana_output_choices(output)
                };
                let Some(mut outputs) = outputs else {
                    continue;
                };
                let mut automatic = false;
                if tap_source {
                    let bonuses = tap_bonuses();
                    automatic =
                        bonuses.is_empty() && !ability.mana_tap_needs_decision_with_suffix(suffix);
                    scale_mana_choices(&mut outputs, *multiplier);
                    outputs = production_alternatives(outputs, bonuses);
                }
                // CR 605.3b, 609.3. Removing a time counter after production
                // never requires one to be present. Keep this an explicit
                // activation, even when a single spend can count its output.
                only_time_taps = only_time_taps
                    && matches!(
                        suffix,
                        [Effect::RemoveCounters {
                            from: ObjectSelector::This,
                            count: EffectValue::Fixed(1),
                            optional: false,
                            chosen: Some(CounterKind::Time),
                        }]
                    )
                    && tap_source
                    && ability.costs.len() == 1
                    && ability.mana_cost.mana_value == 0
                    && ability.mana_cost.x == 0
                    && ability.restrictions.is_none()
                    && matches!(
                        output,
                        Effect::AddMana {
                            amount: EffectValue::Fixed(1),
                            ..
                        }
                    )
                    && outputs.len() == 1
                    && mana_source.fixed.is_none()
                    && mana_source.abilities.is_empty();
                let life_cost = ability.life_cost();
                // Share only the prediction. Each actual activation still deals
                // its own damage with its own source (CR 605.3b).
                let predict = || self.mana_suffix_life_delta(player, source.object, suffix);
                let life = self.state.players[player.0].life;
                let predicted = match suffix {
                    [Effect::GainLife {
                        who,
                        amount: EffectValue::Fixed(amount),
                    }] if *amount >= 0 && *plain_life => match who {
                        PlayerSelector::You => Some(life.saturating_add(*amount) - life),
                        PlayerSelector::EachOpponent => Some(0),
                        _ => None,
                    },
                    [Effect::DealDamage {
                        what: ObjectSelector::Players(PlayerSelector::You),
                        amount: EffectValue::Fixed(amount),
                        by: None,
                        ..
                    }] if !characteristics.keywords.has(Keyword::Lifelink) => {
                        if *amount > 0
                            && life > *amount
                            && *plain_life
                            && !self.life_loss_triggers_speed(player)
                            && !characteristics.keywords.has(Keyword::Infect)
                        {
                            Some(-*amount)
                        } else if !sources.is_empty() {
                            damage_reps.as_ref().and_then(|reps| {
                                sources[reps[sources.len()]?]
                                    .abilities
                                    .iter()
                                    .find(|a| {
                                        a.kind == ManaActivationKind::Activated(index)
                                            && !a.facts.unverified_suffix
                                    })
                                    .map(|a| a.life_delta)
                            })
                        } else {
                            None
                        }
                    }
                    _ => None,
                };
                let life_delta = if predicted.is_some() {
                    debug_assert_eq!(predict(), predicted);
                    predicted
                } else {
                    predict()
                };
                let suffix_departure = suffix_sacrifices_source(suffix);
                // Keep the counter cost for reservations. Once tapped, this
                // source has no further mana use, even if it survives.
                let counter_tap = remove_counters.filter(|&(kind, _)| {
                    tap_source
                        && ability.add_counters().is_none()
                        && ability.mana_cost.mana_value == 0
                        && ability.mana_cost.x == 0
                        && ability.costs.len() == 2
                        && kind.keyword().is_none()
                        && (is_payment_inert_mana_suffix(suffix)
                            || last_counter_sacrifice(suffix) == Some(kind))
                        && characteristics
                            .activated_abilities
                            .iter()
                            .all(|a| a.mana_parts().is_none() || a.taps_source())
                });
                let source_departure = source_departure.or_else(|| {
                    let (kind, amount) = counter_tap?;
                    (last_counter_sacrifice(suffix) == Some(kind)
                        && source.counter_count(kind) == i32::from(amount))
                    .then_some(How::Sacrificed)
                });
                let forage = ability.has_forage_cost();
                // A departing permanent takes the rules it supplies.
                let rule_source = self.supplies_payment_rules(source.object, raw)
                    || forage && foods.1
                    || chosen.as_ref().is_some_and(|chosen| {
                        matches!(chosen.how, How::Sacrificed | How::Exiled)
                            && chosen.candidates.iter().any(|&candidate| {
                                board
                                    .get(candidate)
                                    .zip(self.permanent_object(candidate))
                                    .is_some_and(|(view, object)| {
                                        self.supplies_payment_rules(object, view)
                                    })
                            })
                    });
                let collect_evidence = ability.mana_collect_evidence();
                if collect_evidence.is_some() || forage {
                    reads = None;
                }
                mana_source.abilities.push(ManaActivation {
                    collect_evidence,
                    kind: ManaActivationKind::Activated(index),
                    automatic,
                    tap_source,
                    limited: ability.is_use_limited(),
                    source_departure,
                    chosen,
                    repeat_outputs,
                    counter_cost: remove_counters.map(|(kind, amount)| ManaCounterCost {
                        kind,
                        amount,
                        available: source.counter_count(kind),
                    }),
                    cost: ability.mana_cost.clone(),
                    outputs: outputs.into(),
                    life_cost,
                    life_delta: life_delta.unwrap_or(0),
                    graveyard_exile: ability.mana_graveyard_exile().map_or(0, u32::from),
                    facts: ActivationFacts {
                        collect_evidence: collect_evidence.is_some(),
                        forage,
                        funded_tap_cost: ability.tap_cost().is_some()
                            && ability.mana_cost.mana_value > 0,
                        exhaust_closes_reuse: ability.restrictions.exhaust && limits.reuse_exhaust,
                        counters: counter_tap.is_none()
                            && (remove_counters.is_some() || ability.add_counters().is_some()),
                        counter_tap: counter_tap.is_some(),
                        life: life_cost > 0
                            || LifePayment::available(
                                &ability.mana_cost,
                                self.life_payment_colors_on(&board, player),
                            )
                            || !is_payment_inert_mana_suffix(suffix) && counter_tap.is_none(),
                        sacrifices: forage && foods.0
                            || source_departure.is_some()
                            || suffix_departure
                            || ability.sacrifice().is_some()
                            || ability.mana_exile().is_some(),
                        announces_x: ability.mana_cost.x > 0,
                        paid_output,
                        rule_source,
                        read_source: (source_departure.is_some() || suffix_departure)
                            && self.mana_departure_reads(&board, player, permanent),
                        discards_hand: ability.discards_hand(),
                        unverified_suffix: life_delta.is_none()
                            || suffix_departure && counter_tap.is_none(),
                        reads: board.arithmetic.mana_ability_reads_board(
                            raw.activated_abilities.get(index).unwrap_or(ability),
                        ),
                    },
                });
            }
            if let Some(choice) = fixed_choice {
                only_time_taps = false;
                mana_source.abilities.push(choice);
            }
            sources.push(mana_source);
        }

        if let (true, Some(reads)) = (may_trigger, &mut reads) {
            let mut bonuses = StateReads::default();
            for trigger in triggers.iter() {
                bonuses.predicate(trigger.predicate);
            }
            reads.merge_state(bonuses);
        }
        let mut scan = ScannedSources::new(sources, reads);
        scan.independent_time_taps =
            only_time_taps && scan.has_abilities && board.arithmetic.independent_counter_taps();
        scan
    }

    /// What a mana ability's chosen tap or sacrifice cost may pick on this
    /// board, before any other cost reserves a permanent.
    fn mana_cost_choice(
        &self,
        board: &LayerBoard,
        player: PlayerId,
        permanent: PermanentId,
        ability: &ActivatedAbilityDefinition,
    ) -> Option<ChosenObjects> {
        if let Some(tap) = ability.tap_cost() {
            let asker = Asker::if_present(self.permanent_object(permanent));
            return Some(ChosenObjects {
                how: How::Tapped,
                remaining: tap.count,
                candidates: self
                    .tap_cost_candidates(player, tap, asker, Some(permanent))
                    .collect::<Vec<_>>()
                    .into(),
            });
        }
        if let Some(clause) = ability.mana_exile() {
            return Some(self.mana_exile_choice(board, player, permanent, clause));
        }
        let sacrifice = ability.sacrifice()?;
        Some(ChosenObjects {
            how: How::Sacrificed,
            remaining: sacrifice.count,
            candidates: self
                .mana_sacrifice_candidates(board, player, permanent, sacrifice)
                .collect::<Vec<_>>()
                .into(),
        })
    }

    fn mana_exile_choice(
        &self,
        board: &LayerBoard,
        player: PlayerId,
        source: PermanentId,
        clause: &crate::state::ability::ObjectClause,
    ) -> ChosenObjects {
        let asker = Asker::if_present(self.permanent_object(source));
        ChosenObjects {
            how: How::Exiled,
            remaining: 1,
            candidates: self
                .iter_battlefield_permanents(player)
                .filter_map(|id| {
                    self.permanent_matches_clause_on_board(id, clause, player, asker, board)
                        .then_some(id)
                })
                .collect::<Vec<_>>()
                .into(),
        }
    }

    /// Permanents `player` controls that a mana ability of `source` may
    /// sacrifice: matching ones, other than the source for "another".
    fn mana_sacrifice_candidates<'a>(
        &'a self,
        board: &'a LayerBoard,
        player: PlayerId,
        source: PermanentId,
        cost: &'a SacrificeCost,
    ) -> impl Iterator<Item = PermanentId> + 'a {
        let asker = Asker::if_present(self.permanent_object(source));
        board
            .matching_permanents(self, player, &cost.predicate, asker)
            .map(|(candidate, _)| candidate)
            .filter(move |&candidate| !(cost.another && candidate == source))
            .filter(|&candidate| self.can_be_sacrificed(candidate))
    }

    fn reserve_receipt_counters(&self, receipt: &PaymentReceipt, model: &mut PaymentModel) {
        for paid in receipt.contributions() {
            if let How::CounterRemoved(kind) = paid.how {
                if let Some(permanent) = self.state.permanent_of(paid.object) {
                    model.reserve(SourceReservation::Counters {
                        permanent,
                        kind,
                        amount: 1,
                    });
                }
            }
        }
    }

    /// Withhold the source's own costs and the chosen permanents from
    /// conflicting mana abilities. The board still shows them before payment.
    fn reserve_announced_payment(&self, payment: &Payment, model: &mut PaymentModel<'_>) {
        if payment.stage != CostStage::ChosenCostsMade {
            self.reserve_receipt_counters(&payment.receipt, model);
            if let Operation::Activation {
                source: ActivationSource::Permanent(permanent),
                ..
            } = payment.operation
            {
                for part in &payment.owed {
                    if let CostComponent::RemoveSourceCounters(kind, amount) = *part {
                        model.reserve(SourceReservation::Counters {
                            permanent,
                            kind,
                            amount,
                        });
                    }
                }
            }
        }
        self.announced_owed_reservations(payment, |reservation| model.reserve(reservation));
    }

    fn announced_owed_reservations(
        &self,
        payment: &Payment,
        mut reserve: impl FnMut(SourceReservation),
    ) {
        if let Some(reservation) = owed_reservation(payment) {
            reserve(reservation);
        }
        let grantors = payment.owed.iter().filter_map(|component| match component {
            CostComponent::Grantor(object, how) => {
                Some((*object, *how == How::Tapped, how.leaves_battlefield()))
            }
            _ => None,
        });
        let chosen = payment
            .receipt
            .contributions()
            .iter()
            .filter_map(|paid| match paid.how {
                how if how.leaves_battlefield() => Some((paid.object, false, true)),
                How::Tapped if paid.toward.is_counted_tap() => Some((paid.object, true, false)),
                _ => None,
            });
        for (object, tap, leaves) in chosen.chain(grantors) {
            if let Some(permanent) = self.state.permanent_of(object) {
                reserve(SourceReservation::owed(permanent, tap, leaves));
            }
        }
    }

    /// Permanents that will leave once in-flight costs commit.
    fn upfront_departures(&self) -> SmallVec<[PermanentId; 4]> {
        let mut departing = SmallVec::new();
        self.reserve_mana_upfronts(|reservation| {
            if reservation.leaves() {
                departing.push(reservation.permanent());
            }
        });
        departing
    }

    fn departing_for_payment(&self, payment: &Payment) -> SmallVec<[PermanentId; 4]> {
        let mut departing = self.upfront_departures();
        self.announced_owed_reservations(payment, |reservation| {
            if reservation.leaves() {
                departing.push(reservation.permanent());
            }
        });
        departing
    }

    fn operation_tapped_return<A: Borrow<EffectiveActivation>>(
        &self,
        operation: &Operation<A>,
    ) -> Option<TappedReturn> {
        let Operation::Activation { ability, .. } = operation else {
            return None;
        };
        ability.borrow().costs.iter().find_map(|cost| match cost {
            PaymentCost::ReturnToHand(cost) if cost.predicate.requires_tapped() => {
                Some(TappedReturn {
                    source: self.payment_source_object(operation),
                    cost: Box::new(cost.clone()),
                    excluded: self.return_excluded_permanent(operation, cost, Toward::Printed),
                    toward: Toward::Printed,
                })
            }
            _ => None,
        })
    }

    pub(super) fn life_payment_colors(&self, player: PlayerId) -> u8 {
        self.life_payment_colors_on(&self.layer_board(), player)
    }

    /// Colors whose pips `player` may pay two life for, from every
    /// functioning rule and effect.
    pub(super) fn life_payment_colors_on(&self, board: &LayerBoard, player: PlayerId) -> u8 {
        use crate::state::effect::Modification;
        let color = |modification: &Modification| match modification {
            Modification::PayLifeForMana(color) => color.bit(),
            _ => 0,
        };
        let from_rules = board.player_modifications[player.0]
            .iter()
            .filter(|rule| rule.applies(self))
            .fold(0, |colors, rule| colors | color(&rule.modification));
        if !self.state.effects.has_player_effect(
            player,
            crate::state::effect::PlayerEffectRecord::PayLifeForMana,
        ) {
            return from_rules;
        }
        self.player_effects(player)
            .fold(from_rules, |colors, effect| {
                colors | color(&effect.modification)
            })
    }

    pub(crate) fn offers_life_for_mana(&self, player: PlayerId, cost: &ManaCost) -> bool {
        LifePayment::available(cost, self.life_payment_colors(player))
    }

    fn payment_life_owed(&self, player: PlayerId) -> LifeCost {
        if let Some(SuspendedResolution {
            decision: Decision::Payment(progress),
            ..
        }) = &self.state.suspended_decision
        {
            if progress.player == player
                && matches!(progress.current(), Some(CostComponent::Mana { .. }))
            {
                return progress.tail_life_cost();
            }
        }
        self.paying()
            .map_or(LifeCost::default(), |(payer, payment, _)| {
                if payer == player {
                    payment.life_cost()
                } else {
                    LifeCost::default()
                }
            })
    }

    fn payment_obligations(&self, player: PlayerId) -> Vec<Obligation> {
        self.payment_obligations_up_to(player, false, false)
    }

    fn payment_obligations_for(
        &self,
        player: PlayerId,
        model: &PaymentModel<'_>,
    ) -> Vec<Obligation> {
        self.payment_obligations_up_to(player, false, model.coupled.is_some())
    }

    fn native_mana_obligations(&self, player: PlayerId) -> Vec<Obligation> {
        self.payment_obligations_up_to(player, true, false)
    }

    // Mirror payment_obligations_up_to(native_only = false) without enumerating
    // mana sources for ordinary replacement choices.
    fn has_payment_obligations(&self, player: PlayerId) -> bool {
        matches!(self.paying(), Some((payer, _, CostComponent::Mana { .. })) if payer == player)
            || self
                .state
                .suspended_decision
                .iter()
                .flat_map(|s| s.decisions())
                .any(|decision| {
                    decision.player() == player
                        && match decision {
                            Decision::ManaSpend { .. } | Decision::ManaUpfront { .. } => true,
                            Decision::Payment(progress) => {
                                !progress.can_decline()
                                    && matches!(
                                        progress.owed.first(),
                                        Some(CostComponent::Mana { .. })
                                    )
                            }
                            _ => false,
                        }
                })
    }

    fn payment_obligations_up_to(
        &self,
        player: PlayerId,
        native_only: bool,
        coupled: bool,
    ) -> Vec<Obligation> {
        let mut result = Vec::new();
        let mut spending_upfront = false;
        for decision in self
            .state
            .suspended_decision
            .iter()
            .flat_map(|suspended| suspended.decisions().rev())
            .filter(|decision| decision.player() == player)
        {
            // The spend decision carries the unpaid part of its immediate
            // caller's fee. The rest of that activation is still owed.
            let fee_in_spend = std::mem::take(&mut spending_upfront);
            match decision {
                Decision::ManaSpend {
                    cost, completion, ..
                } => {
                    if native_only && !matches!(completion.as_ref(), SpendCompletion::Upfront(_)) {
                        break;
                    }
                    result.push(Obligation::mana(cost.clone()));
                    match completion.as_ref() {
                        SpendCompletion::Upfront(_) => spending_upfront = true,
                        SpendCompletion::Announced(payment) => {
                            result.extend(Obligation::life(payment.life_cost()))
                        }
                        SpendCompletion::Resolution(progress) => {
                            result.extend(Obligation::life(progress.tail_life_cost()))
                        }
                        SpendCompletion::Foretell(_)
                        | SpendCompletion::Suspend(_)
                        | SpendCompletion::Plot(_) => {}
                    }
                }
                Decision::ManaUpfront {
                    permanent,
                    activation,
                    tap_remaining,
                    departure_remaining,
                    ..
                } => {
                    let source = self.state.permanents[*permanent].as_ref();
                    // Coupled search replays this activation directly. Never
                    // enumerate the X-color multisets for its obligation prefix.
                    let mut outputs = source
                        .filter(|_| !activation.needs_x() && activation.announced_x.is_none())
                        .filter(|_| {
                            *departure_remaining == 0
                                || !activation
                                    .output
                                    .context_reads()
                                    .reads(ContextMask::PAID_COST)
                        })
                        .map_or_else(Vec::new, |source| {
                            self.upfront_mana_outputs(
                                player,
                                Some(source.object),
                                &activation.output,
                                source.chosen.as_deref(),
                                activation.chosen.clone(),
                            )
                        });
                    if source.is_some() && activation.tap_source {
                        let board = self.layer_board();
                        let bonuses = self.tap_bonuses(
                            &self.mana_triggers(&board).collect::<Vec<_>>(),
                            player,
                            *permanent,
                            board.view(*permanent),
                        );
                        let factor = self.tap_multiplier(player, *permanent);
                        scale_mana_choices(&mut outputs, factor);
                        outputs = production_alternatives(outputs, &bonuses);
                    }
                    result.extend(
                        self.upfront_object_costs(
                            player,
                            *permanent,
                            activation,
                            *tap_remaining,
                            *departure_remaining,
                        )
                        .map(Obligation::Choose),
                    );
                    let life_delta = source
                        .and_then(|source| {
                            self.mana_suffix_life_delta(player, source.object, &activation.suffix)
                        })
                        .unwrap_or(0);
                    if activation.graveyard_exile > 0 {
                        result.push(Obligation::Exile(activation.graveyard_exile.into()));
                    }
                    if !fee_in_spend {
                        result.push(Obligation::mana(activation.mana_cost.clone()));
                    }
                    result.push(Obligation::Output {
                        choices: outputs.into(),
                        life_cost: activation.life,
                        life_delta,
                    });
                }
                Decision::Payment(_) if native_only => break,
                Decision::Payment(progress) if !progress.can_decline() => {
                    if let Some(CostComponent::Mana { cost, help }) = progress.owed.first() {
                        if coupled {
                            let permissions = progress.mana_permissions(*help, cost);
                            result.extend(self.cost_obligations(
                                player,
                                cost,
                                permissions,
                                progress.tail_life_cost(),
                                coupled,
                            ));
                        } else {
                            result.push(Obligation::Pay {
                                cost: cost.clone(),
                                taps: if progress.waterbends() {
                                    Taps::Any
                                } else {
                                    Taps::None
                                },
                            });
                            result.extend(Obligation::life(progress.tail_life_cost()));
                        }
                    }
                }
                _ => {}
            }
        }
        if !native_only {
            if let Some((payer, payment, CostComponent::Mana { .. })) = self.paying() {
                if payer == player {
                    result.extend(self.announced_obligations(player, payment, coupled, 0));
                }
            }
        }
        result
    }

    pub(crate) fn can_activate_mana_ability(
        &self,
        player: PlayerId,
        permanent: PermanentId,
        ability_index: usize,
    ) -> bool {
        let base = PaymentModel::current(self, player, None);
        let Some(source_index) = base
            .sources
            .iter()
            .position(|source| source.permanent == permanent)
        else {
            return false;
        };
        let Some(ability_pos) = base.sources[source_index]
            .abilities
            .iter()
            .position(|ability| ability.kind == ManaActivationKind::Activated(ability_index))
        else {
            return false;
        };
        base.problem(
            &self.pooled_mana(player),
            &self.payment_obligations_for(player, &base),
        )
        .activation_is_legal(source_index, ability_pos)
    }

    /// Legal activated mana abilities in source and ability order. Sources in
    /// the same purpose-projected equivalence class share one feasibility check
    /// while preserving exact action identities and order; debug builds verify
    /// every deduplicated source against an independent query.
    #[cfg(test)]
    fn mana_ability_actions(&self, player: PlayerId, include_simple_taps: bool) -> Vec<Action> {
        let model = PaymentModel::current(self, player, None);
        self.mana_ability_actions_with(&model, player, include_simple_taps)
    }

    fn mana_ability_actions_with(
        &self,
        base: &PaymentModel<'_>,
        player: PlayerId,
        include_simple_taps: bool,
    ) -> Vec<Action> {
        let mut active_sources = base.sources.iter().filter(|s| {
            s.abilities
                .iter()
                .any(|a| include_simple_taps || !a.automatic)
        });
        if active_sources.next().is_none() {
            return Vec::new();
        }
        let pending_obligations = self.payment_obligations_for(player, base);
        // Any independent producer in the full allocation can go first.
        // Keep the normal offer loop for ordering and automatic tap policy.
        let funded = match self.state.suspended_decision.as_ref().map(|s| &s.decision) {
            Some(Decision::ManaUpfront { activation, .. })
                if self.pending_choice.is_some()
                    && base
                        .coupled
                        .as_ref()
                        .is_some_and(|c| c.mana_abilities_open(&pending_obligations)) =>
            {
                activation.announced_x.is_some_and(|x| {
                    self.fixed_mana_x_range(player, base)
                        .is_some_and(|range| range.contains(&usize::from(x)))
                })
            }
            _ => false,
        };
        let multiple = active_sources.next().is_some();
        let rules_reps = base
            .coupled
            .as_ref()
            .filter(|_| multiple)
            .and_then(|coupled| coupled.graveyard_source_reps(&base.sources, include_simple_taps));
        // A coupled probe can change the board. Require interchangeable
        // transitions, leaving payment-local bindings to their exact probes.
        let transitions = multiple
            && base.coupled.as_ref().is_some_and(|payment| {
                payment.graveyard.is_none()
                    && payment.reservations.is_empty()
                    && self.upfront_departures().is_empty()
            });
        let dedup = multiple && (base.coupled.is_none() || rules_reps.is_some() || transitions);
        let pool = self.pooled_mana(player);
        let check_ability = |source_index, pos| {
            funded
                || base
                    .problem(&pool, &pending_obligations)
                    .activation_is_legal(source_index, pos)
        };
        // Only run the reference census if two menu entries match on payment
        // facts. Even when every source is named, one pass covers this menu.
        let transition_reps = LazyCell::new(|| {
            self.interchangeable_permanent_reps(base.sources.iter().map(|s| Some(s.permanent)))
        });
        let mut cache = dedup.then(|| SourceClassCache::new(base, &pending_obligations, &[]));
        let mut actions = Vec::new();
        for (source_index, source) in base.sources.iter().enumerate() {
            if !source
                .abilities
                .iter()
                .any(|a| include_simple_taps || !a.automatic)
            {
                continue;
            }
            let Some(cache) = cache
                .as_mut()
                .filter(|_| source.abilities.len() <= u64::BITS as usize)
            else {
                for (pos, ability) in source.abilities.iter().enumerate() {
                    if (include_simple_taps || !ability.automatic)
                        && check_ability(source_index, pos)
                    {
                        actions.extend(ability.kind.step(source.permanent).action(player));
                    }
                }
                continue;
            };
            let auto_mask = if include_simple_taps {
                0_u64
            } else {
                source
                    .abilities
                    .iter()
                    .enumerate()
                    .fold(0_u64, |mask, (pos, a)| {
                        if a.automatic {
                            mask | (1_u64 << pos)
                        } else {
                            mask
                        }
                    })
            };
            let key = (
                auto_mask,
                rules_reps
                    .as_ref()
                    .map(|reps| reps[source_index].unwrap_or(source_index)),
            );
            let cached = if transitions {
                cache.get_matching(source_index, key, |i, other, source| {
                    let class = |k: usize| transition_reps.as_ref().and_then(|r| r[k]).unwrap_or(k);
                    source.same_transition_state(self, other) && class(i) == class(source_index)
                })
            } else {
                cache.get(source_index, key)
            };
            let feasible_mask = if let Some(cached) = cached {
                #[cfg(debug_assertions)]
                for (pos, ability) in source.abilities.iter().enumerate() {
                    if !include_simple_taps && ability.automatic {
                        continue;
                    }
                    debug_assert_eq!(
                        cached & (1_u64 << pos) != 0,
                        check_ability(source_index, pos),
                        "deduplicated mana ability feasibility differed from exact witness"
                    );
                }
                cached
            } else {
                let mut mask = 0_u64;
                for (pos, ability) in source.abilities.iter().enumerate() {
                    if (include_simple_taps || !ability.automatic)
                        && check_ability(source_index, pos)
                    {
                        mask |= 1_u64 << pos;
                    }
                }
                cache.insert(source_index, key, mask);
                mask
            };
            for (pos, ability) in source.abilities.iter().enumerate() {
                if (include_simple_taps || !ability.automatic)
                    && feasible_mask & (1_u64 << pos) != 0
                {
                    actions.extend(ability.kind.step(source.permanent).action(player));
                }
            }
        }
        actions
    }

    pub(super) fn life_to_mana_permission(&self, player: PlayerId) -> Option<&ContinuousEffect> {
        if !self.state.effects.has_player_effect(
            player,
            crate::state::effect::PlayerEffectRecord::PayLifeToAddMana,
        ) {
            return None;
        }
        self.player_effects(player)
            .find(|effect| effect.modification == Modification::PayLifeToAddMana)
    }

    pub(super) fn pay_life_to_add_mana(&mut self, player: PlayerId) -> Result<(), AgentError> {
        let origin = self
            .life_to_mana_permission(player)
            .map(|effect| effect.source_object.zip(effect.source))
            .ok_or_else(|| AgentError("no permission to pay life for colorless mana".into()))?
            .map(|(object, definition)| ManaOrigin { object, definition });
        self.life_budget(player)
            .pay(1)
            .ok_or_else(|| AgentError("cannot pay 1 life".into()))?;
        self.pay_life(player, 1)?;
        self.state
            .mana_pool_mut(player)
            .add(&Mana::single(Color::Colorless), origin);
        Ok(())
    }

    fn payment_mana_actions(
        &self,
        model: &PaymentModel<'_>,
        player: PlayerId,
        include_simple_taps: bool,
    ) -> Vec<Action> {
        let mut actions = self.mana_ability_actions_with(model, player, include_simple_taps);
        let Some(coupled) = &model.coupled else {
            return actions;
        };
        let life =
            self.life_to_mana_permission(player).is_some() && self.life_budget(player).can_pay(1);
        if !life && coupled.hand.is_none() {
            return actions;
        }
        let owed = self.payment_obligations_for(player, model);
        if !coupled.mana_abilities_open(&owed) {
            return actions;
        }
        let payable = |candidate| {
            model
                .problem(&self.pooled_mana(player), &owed)
                .step_is_legal(candidate)
        };
        if life && payable(PaymentCandidate::PayLifeToAddMana) {
            actions.push(Action::PayLifeToAddMana { player });
        }
        if let Some(hand) = &coupled.hand {
            hand.append_actions(self, player, payable, &mut actions);
        }
        actions
    }

    /// Append fixed sources after the ordinary offers. A committed payment
    /// must still have a witness after the tap, including any saved callers.
    pub(crate) fn append_mana_floats(&self, player: PlayerId, actions: &mut Vec<Action>) {
        if self.mana_float_mode(player).is_off()
            || (self.automatic_mana_payment(player)
                && (self.pending_choice.is_some() || self.state.suspended_decision.is_some()))
        {
            return;
        }
        self.append_fixed_mana_actions(player, &PaymentModel::current(self, player, None), actions);
    }

    fn append_fixed_mana_actions(
        &self,
        player: PlayerId,
        model: &PaymentModel,
        actions: &mut Vec<Action>,
    ) {
        let obligations = self.payment_obligations_for(player, model);
        // The upfront fee and its callers are already in obligations. Share
        // only feasibility, keeping each tap in source order (CR 601.2g, 602.2b).
        let mut classes = (model.coupled.is_some() && !obligations.is_empty())
            .then(|| SourceClassCache::new(model, &obligations, &[]));
        let ordinary_len = actions.len();
        for (index, source) in model.sources.iter().enumerate().filter(|(_, s)| s.untapped) {
            let tap = Action::TapForMana {
                player,
                permanent: source.permanent,
            };
            if actions[..ordinary_len].contains(&tap) {
                continue;
            }
            let payable = if let Some(output) = &source.fixed {
                let probe = || {
                    model
                        .problem(&self.pooled_mana(player), &obligations)
                        .fixed_tap_is_legal(source.permanent, output)
                };
                if let Some(classes) = &mut classes {
                    classes.transition_payable(self, index, (), probe)
                } else {
                    obligations.is_empty() || probe()
                }
            } else if let Some(pos) = source
                .abilities
                .iter()
                .position(|a| a.kind == ManaActivationKind::FixedTap)
            {
                obligations.is_empty()
                    || model
                        .problem(&self.pooled_mana(player), &obligations)
                        .activation_is_legal(index, pos)
            } else {
                false
            };
            if payable {
                actions.push(tap);
            }
        }
    }

    /// Whether the seat deciding for `player` was set up with mana tap offers.
    pub(crate) fn offers_extra_payment_taps(&self, player: PlayerId) -> bool {
        !self.mana_float_mode(player).is_off() && !self.automatic_mana_payment(player)
    }

    pub(crate) fn automatic_mana_payment(&self, player: PlayerId) -> bool {
        self.mana_payment != [ManaPayment::Manual; 2]
            && self.mana_payment[self.decision_controller(player).0] == ManaPayment::Auto
    }

    /// Follow one step of the live payment witness. The automatic payer pays
    /// mandatory mana costs using permanent sources before hand exiles.
    /// When mana alone falls short, the player chooses convoke or improvise
    /// taps and delve exiles. Automatic payment then resumes. Waterbend
    /// taps are the one exception and are still made for the player. Optional
    /// costs still offer Pay/Decline, and a deliberate priority float still
    /// chooses its output.
    pub(super) fn automatic_payment_action(
        &self,
        space: &ActionSpace,
        completion: &mut Option<Box<PaymentCompletion>>,
    ) -> Result<Option<Action>, AgentError> {
        // Any intervening choice or non-payment action ends the fixed prefix.
        let previous = completion.take();
        let Some(player) = space
            .player
            .filter(|&player| self.automatic_mana_payment(player))
        else {
            return Ok(None);
        };
        // Which mana is spent is the player's when the paid object reads the
        // colors spent on it (CR 106.1a, Forge #9167).
        let announced = match self.state.suspended_decision.as_ref().map(|s| &s.decision) {
            Some(Decision::ManaSpend { completion, .. }) => match completion.as_ref() {
                SpendCompletion::Announced(payment) => Some(payment),
                _ => None,
            },
            _ => self.paying().map(|(_, payment, _)| payment),
        };
        if announced.is_some_and(|payment| self.payment_reads_spent_colors(payment)) {
            return Ok(None);
        }
        // Whether convoke, improvise or delve may pay part of this mana step.
        let helped = match self.state.suspended_decision.as_ref().map(|s| &s.decision) {
            Some(Decision::Payment(progress)) if !progress.can_decline() => false,
            Some(Decision::ManaUpfront {
                activation, resume, ..
            }) if activation.needs_x() => {
                return Ok(if resume.is_some() || self.pending_choice.is_some() {
                    space.actions.first().cloned()
                } else {
                    None
                });
            }
            Some(decision) if decision.mana_forage_exiled().is_some() => return Ok(None),
            Some(decision) if decision.mana_evidence_threshold().is_some() => {
                return Ok(space
                    .actions
                    .iter()
                    .find(|a| matches!(a, Action::PayCost { .. }))
                    .cloned());
            }
            Some(Decision::ManaUpfront { .. }) => false,
            // The most specific unit that can pay goes first, so mana only
            // this kind of cost can use is not left floating beside
            // ordinary mana; a rider this cost would waste goes last. The
            // offers keep their order: this is the automatic payer's choice.
            Some(Decision::ManaSpend { cost, .. }) => {
                let order = |choice: &ManaSpendChoice| {
                    choice
                        .unit
                        .classes()
                        .first()
                        .map_or(SpendOrder::Ordinary, |(class, _)| {
                            class.spend_order(&cost.purpose)
                        })
                };
                let choices = self.mana_spend_choices(player, cost);
                let mode = (0..choices.len()).min_by_key(|mode| order(&choices[*mode]));
                return Ok(mode.and_then(|mode| space.actions.get(mode)).cloned());
            }
            Some(Decision::ManaChoice {
                choices, resume, ..
            }) if resume.is_some() || self.pending_choice.is_some() => {
                if space.actions.len() == 1 {
                    return Ok(space.actions.first().cloned());
                }
                let model = PaymentModel::current(self, player, None);
                let shared = self.plain_mana_choice(&model).then(|| {
                    let obligations = self.payment_obligations(player);
                    // Each Pay needs its own Spend, even when the pool covers it.
                    let min_steps = obligations
                        .iter()
                        .filter(|o| matches!(o, Obligation::Pay { .. }))
                        .count();
                    (self.pooled_mana(player), obligations, min_steps)
                });
                let mut best = None;
                for action in &space.actions {
                    let Action::ChooseMode { mode, .. } = action else {
                        unreachable!()
                    };
                    let plan = if let Some((pool, obligations, min_steps)) = &shared {
                        let mut after = pool.clone();
                        after.add(&choices[*mode]);
                        let plan = model.problem(&after, obligations).witness();
                        if let Some(remaining) = &plan {
                            debug_assert!(remaining.len() >= *min_steps);
                            if remaining.len() <= *min_steps {
                                return Ok(Some(action.clone()));
                            }
                        }
                        plan
                    } else {
                        PaymentProblem::for_mana_choice(
                            self,
                            player,
                            &model,
                            choices,
                            *mode,
                            SearchMode::Witness,
                        )
                    };
                    let len = plan.map_or(usize::MAX, |remaining| remaining.len());
                    if best.is_none_or(|(_, shortest)| len < shortest) {
                        best = Some((action, len));
                    }
                }
                return Ok(best.map(|(action, _)| action.clone()));
            }
            None => match self.paying() {
                Some((payer, payment, CostComponent::Mana { .. })) => {
                    self.payment_help(payer, payment).keyworded()
                }
                _ => return Ok(None),
            },
            _ => return Ok(None),
        };
        if space
            .actions
            .iter()
            .any(|action| matches!(action, Action::ChooseMode { .. }))
        {
            return Ok(None);
        }
        // Which creature to tap and return is the player's pick (CR 702.188a).
        if self.paying().is_some_and(|(player, payment, _)| {
            payment.paying_mana() && self.awaiting_return_needs_tap(player, payment)
        }) {
            return Ok(None);
        }
        if let Some(pay) = space
            .actions
            .iter()
            .find(|a| matches!(a, Action::PayCost { .. }))
        {
            return Ok(Some(pay.clone()));
        }
        // Mana alone cannot pay: which creature or artifact to tap, or card
        // to exile, is the player's pick.
        // A committed resolution cost may still owe objects, such as the
        // second creature of "tap three": that pick is the player's too.
        let owes_objects = matches!(
            self.state.suspended_decision.as_ref().map(|s| &s.decision),
            Some(Decision::Payment(progress))
                if !matches!(progress.owed.first(), Some(CostComponent::Mana { .. }))
        ) || matches!(
            self.state.suspended_decision.as_ref().map(|s| &s.decision),
            Some(Decision::ManaUpfront {
                departure_remaining,
                ..
            }) if *departure_remaining > 0 && space.actions.len() > 1
        );
        if helped || owes_objects {
            return Ok(None);
        }
        // Every offered waterbend tap preserves a witness for the full remainder.
        if let Some(tap) = space
            .actions
            .iter()
            .find(|a| matches!(a, Action::WaterbendTap { .. }))
        {
            return Ok(Some(tap.clone()));
        }
        let model = PaymentModel::current(self, player, None);
        let waterbends = match &self.state.suspended_decision {
            Some(suspended) => matches!(
                &suspended.decision,
                Decision::Payment(progress) if progress.waterbends()
            ),
            None => self
                .paying()
                .is_some_and(|(_, payment, _)| payment.waterbends()),
        };
        model
            .problem(
                &self.pooled_mana(player),
                &self.payment_obligations_for(player, &model),
            )
            .next_auto_step(player, waterbends, previous, completion)
    }

    pub(crate) fn mana_float_mode(&self, player: PlayerId) -> ManaFloats {
        if self.mana_floats == [ManaFloats::Off; 2] {
            return ManaFloats::Off;
        }
        self.mana_floats[self.decision_controller(player).0]
    }

    fn has_mana_floats(&self, player: PlayerId) -> bool {
        let mut taps = Vec::new();
        self.append_mana_floats(player, &mut taps);
        !taps.is_empty()
    }

    fn payment_reads_spent_colors(&self, payment: &Payment) -> bool {
        let reads_colors = |object| {
            self.observed_source_definition(object)
                .and_then(|id| self.spent_mana_read(id, Some(object)))
                .is_some_and(|read| read.colors || read.sources)
        };
        self.payment_source_object(&payment.operation)
            .is_some_and(reads_colors)
            || (matches!(payment.operation, Operation::Spell { .. })
                && self
                    .trigger_index()
                    .objects_for(crate::flow::event::EventKind::SpellCast)
                    .any(reads_colors))
    }

    pub(crate) fn clear_staged_announced_actions(&self) {
        *self.staged_announced.borrow_mut() = None;
    }

    pub(crate) fn stage_announced_mana_actions(&self, player: PlayerId, actions: Vec<Action>) {
        if self.state.suspended_decision.is_some() {
            return;
        }
        *self.staged_announced.borrow_mut() = Some(StagedAnnouncedActions {
            player,
            floats: self.mana_float_mode(player),
            automatic: self.automatic_mana_payment(player),
            actions,
        });
    }

    /// Consume the actions just computed by `advance_payment` when publishing
    /// the pending `Pay` space; recompute fresh whenever no staged entry is
    /// present or player payment settings changed.
    pub(crate) fn take_announced_mana_actions(
        &self,
        player: PlayerId,
        payment: &Payment,
    ) -> Vec<Action> {
        let staged = self.staged_announced.borrow_mut().take();
        if let Some(entry) = staged.filter(|entry| {
            self.state.suspended_decision.is_none()
                && entry.player == player
                && entry.floats == self.mana_float_mode(player)
                && entry.automatic == self.automatic_mana_payment(player)
        }) {
            debug_assert_eq!(
                entry.actions,
                self.compute_announced_mana_actions(player, payment, None),
                "stale staged announced_mana_actions"
            );
            return entry.actions;
        }
        self.compute_announced_mana_actions(player, payment, Some(&self.state.help_taps))
    }

    fn tapped_return_holds(
        &self,
        player: PlayerId,
        cost: &SacrificeCost,
        source: Option<ObjectId>,
        excluded: Option<PermanentId>,
        toward: Toward,
        mut eligible: impl FnMut(PermanentId) -> bool,
    ) -> bool {
        self.component_candidates(
            player,
            How::Returned,
            cost,
            toward,
            Asker::if_present(source),
            excluded,
        )
        .filter(|&id| eligible(id))
        .take(cost.count)
        .count()
            == cost.count
    }

    /// Web-slinging returns a creature tapped by now, possibly for this
    /// spell's own mana (CR 702.188a, 601.2h). Keep the mana step open
    /// while more eligible tapped permanents are needed.
    pub(super) fn awaiting_return_needs_tap(&self, player: PlayerId, payment: &Payment) -> bool {
        let mut returns = TappedReturn::components(&payment.owed).peekable();
        if returns.peek().is_none() {
            return false;
        }
        let departing = self.departing_for_payment(payment);
        let source = self.payment_source_object(&payment.operation);
        returns.any(|(cost, toward)| {
            let excluded = self.return_excluded_permanent(&payment.operation, cost, toward);
            !self.tapped_return_holds(player, cost, source, excluded, toward, |id| {
                !departing.contains(&id)
            })
        })
    }

    pub(super) fn compute_announced_mana_actions(
        &self,
        player: PlayerId,
        payment: &Payment,
        retained: Option<&RetainedHelpTaps>,
    ) -> Vec<Action> {
        let cost = payment.mana().0;
        let extra = self.offers_extra_payment_taps(player);
        let model = PaymentModel::current(self, player, None);
        let explicit = extra || payment.waterbends() || model.coupled.is_some();
        let pool = self.pooled_mana(player);
        let mut actions = self.payment_mana_actions(&model, player, explicit);
        actions.extend(
            self.life_payments_for_announced(player, payment, &model, &pool)
                .into_iter()
                .map(|life| life.action(player)),
        );
        let awaiting = payment.paying_mana() && self.awaiting_return_needs_tap(player, payment);
        let help = self.help_actions(
            player,
            payment,
            retained.filter(|_| model.coupled.is_none()),
        );
        let (fixed_payable, can_pay) = self.automatic_payability(&model, &pool, player, cost);
        if !payment.waterbends() || awaiting || model.coupled.is_some() {
            if let PaymentTaps::Choose(taps) = self.useful_payment_taps(
                &model,
                &pool,
                player,
                cost,
                self.payment_help(player, payment),
                TapOptions {
                    fixed_payable,
                    explicit,
                    other_choice: !actions.is_empty() || !help.is_empty() || !can_pay,
                    need_taps: false,
                },
            ) {
                actions.extend(taps);
            }
        }
        actions.extend(help);
        if can_pay && !awaiting {
            actions.push(Action::PayCost { player });
        }
        self.append_mana_floats(player, &mut actions);
        actions
    }

    fn life_payments_for_announced(
        &self,
        player: PlayerId,
        payment: &Payment,
        model: &PaymentModel,
        pool: &Mana,
    ) -> Vec<LifePayment> {
        let cost = payment.mana().0;
        model
            .life
            .substitutions(cost, model.life_colors, payment.life())
            .filter(|&life| {
                let mut after = payment.clone();
                life.apply(&mut after.owed);
                let owed = self.announced_obligations(player, &after, model.coupled.is_some(), 0);
                model.problem(pool, &owed).is_feasible()
            })
            .collect()
    }

    pub(super) fn announced_life_payment_action(
        &mut self,
        player: PlayerId,
        mode: usize,
    ) -> Result<(), AgentError> {
        let payment = self.pending_payment(player)?;
        let choice = self
            .life_payments_for_announced(
                player,
                payment,
                &PaymentModel::current(self, player, None),
                &self.pooled_mana(player),
            )
            .into_iter()
            .find(|choice| choice.mode() == mode)
            .ok_or_else(|| AgentError("illegal life payment for mana".into()))?;
        let mut payment = payment.clone();
        choice.apply(&mut payment.owed);
        if choice.pays_phyrexian() && self.can_enter_compleated(&payment.operation) {
            payment.receipt.pay_phyrexian_with_life();
        }
        self.advance_payment(player, payment)
    }

    // CR 702.150a checks the entering permanent. The caster can choose
    // to copy a permanent with Compleated after paying for the spell.
    fn can_enter_compleated(&self, operation: &Operation) -> bool {
        let Operation::Spell { object, cast, .. } = operation else {
            return false;
        };
        spell_face(&self.state[*object], cast.profile).is_some_and(|face| {
            face.keywords.has(Keyword::Compleated)
                || face
                    .replacement_effects
                    .iter()
                    .any(|effect| matches!(effect, ReplacementEffect::EntersAsCopy { .. }))
        })
    }

    /// Resolution payments share the mana and life offers of announced costs.
    pub(crate) fn resolution_mana_actions(
        &self,
        player: PlayerId,
        payment: &crate::flow::payment::PaymentProgress,
        cost: &ManaCost,
        permissions: crate::flow::payment::CostPermissionContext,
        tail_payable: bool,
    ) -> Vec<Action> {
        let model = PaymentModel::current(self, player, None);
        let pool = self.pooled_mana(player);
        let (fixed_payable, auto_can_pay) = self.automatic_payability(&model, &pool, player, cost);
        let can_pay = tail_payable && auto_can_pay;
        let extra = self.offers_extra_payment_taps(player);
        let explicit = !can_pay || payment.waterbends() || extra || model.coupled.is_some();
        let mut actions = self.payment_mana_actions(&model, player, explicit);
        if tail_payable {
            actions.extend(
                self.resolution_life_payments(payment, &model, &pool, cost, permissions)
                    .into_iter()
                    .map(|life| life.action(player)),
            );
        }
        let help_actions: Vec<Action> =
            if tail_payable && (!permissions.help.is_empty() || permissions.waterbend > 0) {
                self.help_taps(
                    player,
                    cost,
                    permissions,
                    &self.waterbend_candidates(player),
                )
                .into_iter()
                .map(|(permanent, _)| Action::WaterbendTap { player, permanent })
                .collect()
            } else {
                Vec::new()
            };
        if tail_payable
            && (model.coupled.is_some()
                || (!payment.waterbends() && !self.automatic_mana_payment(player)))
        {
            if let PaymentTaps::Choose(taps) = self.useful_payment_taps(
                &model,
                &pool,
                player,
                cost,
                permissions.help,
                TapOptions {
                    fixed_payable,
                    explicit,
                    other_choice: !actions.is_empty() || !help_actions.is_empty() || !can_pay,
                    need_taps: false,
                },
            ) {
                actions.extend(taps);
            }
        }
        actions.extend(help_actions);
        if can_pay {
            actions.push(Action::PayCost { player });
        }
        if payment.can_decline() {
            actions.push(Action::Decline { player });
        }
        self.append_mana_floats(player, &mut actions);
        actions
    }

    fn resolution_life_payments(
        &self,
        payment: &crate::flow::payment::PaymentProgress,
        model: &PaymentModel,
        pool: &Mana,
        cost: &ManaCost,
        permissions: CostPermissionContext,
    ) -> Vec<LifePayment> {
        let life = payment.tail_life_cost();
        model
            .life
            .substitutions(cost, model.life_colors, life.amount)
            .filter(|&choice| {
                let owed = self.cost_obligations(
                    payment.player,
                    &choice.pip.remaining(cost),
                    permissions,
                    life.substitute(choice),
                    model.coupled.is_some(),
                );
                model.problem(pool, &owed).is_feasible()
            })
            .collect()
    }

    pub(super) fn resolution_life_payment(
        &self,
        payment: &crate::flow::payment::PaymentProgress,
        frame: &Frame,
        mode: usize,
    ) -> Result<LifePayment, AgentError> {
        if let Some(CostComponent::Mana { cost, help }) = payment.current() {
            if self.can_pay_remaining_tail(payment, frame) {
                let player = payment.player;
                let permissions = payment.mana_permissions(*help, cost);
                if let Some(choice) = self
                    .resolution_life_payments(
                        payment,
                        &PaymentModel::current(self, player, None),
                        &self.pooled_mana(player),
                        cost,
                        permissions,
                    )
                    .into_iter()
                    .find(|choice| choice.mode() == mode)
                {
                    return Ok(choice);
                }
            }
        }
        Err(AgentError(
            "illegal resolution life payment for mana".into(),
        ))
    }

    /// Count a permanent's best useful output once, even if it has several
    /// abilities. If all units are required there is no source decision,
    /// unless the choice of output can change the receipt or floating pool.
    fn useful_payment_taps<'a>(
        &self,
        model: &'a PaymentModel<'a>,
        pool: &Mana,
        player: PlayerId,
        cost: &ManaCost,
        help: Help,
        options: TapOptions,
    ) -> PaymentTaps<'a> {
        let obligations = || {
            let widened = LifePayment::available(cost, model.life_colors)
                || !help.is_empty()
                || model.coupled.is_some();
            let optional = match self.state.suspended_decision.as_ref().map(|s| &s.decision) {
                Some(Decision::Payment(payment)) if widened && payment.can_decline() => {
                    Some(payment)
                }
                _ => None,
            };
            if let Some(payment) = optional {
                // A declinable payment contributes no obligation of its own to
                // the suspended chain, so its callers follow it.
                let mut obligations = self.cost_obligations(
                    player,
                    cost,
                    payment.mana_permissions(help, cost),
                    payment.tail_life_cost(),
                    model.coupled.is_some(),
                );
                obligations.extend(self.payment_obligations_for(player, model));
                obligations
            } else if widened {
                self.payment_obligations_for(player, model)
            } else {
                let mut obligations = vec![Obligation::mana(cost.clone())];
                obligations.extend(self.saved_obligations(player));
                obligations
            }
        };
        if model.coupled.is_some() {
            if pool.can_pay(cost) && !options.explicit {
                return PaymentTaps::Determined(Vec::new());
            }
            let obligations = obligations();
            let mut classes = SourceClassCache::new(model, &obligations, &[]);
            let actions = model
                .sources
                .iter()
                .enumerate()
                .filter_map(|(index, source)| {
                    let output = source.fixed.as_ref()?;
                    let permanent = source.permanent;
                    let payable = classes.transition_payable(self, index, (), || {
                        model
                            .problem(pool, &obligations)
                            .fixed_tap_is_legal(permanent, output)
                    });
                    payable.then_some(Action::TapForMana { player, permanent })
                })
                .collect();
            return PaymentTaps::Choose(actions);
        }
        let spendable = pool.spendable_units(cost);
        let missing = u16::from(cost.mana_value).saturating_sub(spendable);
        if missing == 0 {
            return PaymentTaps::Determined(Vec::new());
        }
        let helped = !help.is_empty();
        let color_matters = pool.usable_total(cost) > spendable
            || self
                .paying()
                .is_some_and(|(_, payment, _)| self.payment_reads_spent_colors(payment));
        // When no caller needs the concrete tap list and total untapped
        // automatic units cannot exceed the shortfall, every useful tap is
        // mandatory unless a source can vary spend effects.
        if !options.need_taps
            && !options.other_choice
            && !helped
            && !color_matters
            && automatic_units_within(&model.sources, missing)
        {
            return PaymentTaps::Determined(Vec::new());
        }
        let obligations = obligations();

        let extra = self.offers_extra_payment_taps(player);
        // Moving an already affordable fixed output into the pool preserves
        // aggregate affordability. A choice output can forfeit another color.
        let single_mana_obligation = !helped && obligations.len() == 1;
        let fixed_only = single_mana_obligation && options.fixed_payable;
        let mut fixed_total: Option<Mana> = None;
        let has_chosen_costs = obligations
            .iter()
            .any(|obligation| matches!(obligation, Obligation::Choose(_)))
            || model
                .sources
                .iter()
                .any(|s| s.abilities.iter().any(|a| a.chosen.is_some()));
        let dedup_profiles = !helped && !has_chosen_costs;
        let dedup_fixed = !fixed_only
            && dedup_profiles
            && model
                .sources
                .iter()
                .filter(|source| source.untapped && source.fixed.is_some())
                .nth(1)
                .is_some();
        let mut fixed_cache = dedup_fixed.then(|| {
            SourceClassCache::<bool, ()>::new(
                model,
                &obligations,
                std::slice::from_ref(&cost.purpose),
            )
        });
        struct ProfileTap<'a> {
            source: &'a ManaSource,
            fixed_useful: bool,
            offered_abilities: Vec<usize>,
            units: u16,
            first: Option<&'a Mana>,
            output_choice: bool,
        }
        let mut seen_profiles: Vec<ProfileTap<'a>> = Vec::new();
        let mut needed_colors = [false; 6];
        for (needed, &count) in needed_colors.iter_mut().zip(&cost.cost[..6]) {
            *needed = count > 0;
        }
        for (needed, &count) in needed_colors.iter_mut().zip(&cost.phyrexian) {
            *needed |= count > 0;
        }
        for &[left, right] in &cost.hybrid {
            needed_colors[left as usize] = true;
            needed_colors[right as usize] = true;
        }
        let is_plain_generic_only = |output: &Mana| -> bool {
            output.classes().is_empty()
                && output.total() == 1
                && output
                    .mana
                    .iter()
                    .position(|&n| n == 1)
                    .is_some_and(|color| !needed_colors[color])
        };
        let mut offered_units = 0_u16;
        let mut useful_taps = Vec::new();
        let mut single_units = true;
        let mut output_choice = false;
        let mut abilities = Vec::new();
        let mut fixed = Vec::new();
        // Candidates change the pool and reserved tap, but share sources and policy.
        let supply = OnceLock::new();
        for (source_index, source) in model.sources.iter().enumerate() {
            if !source.untapped {
                continue;
            }
            let cached = dedup_profiles
                .then(|| {
                    seen_profiles
                        .iter()
                        .position(|entry| entry.source.same_payment_profile(source))
                })
                .flatten();
            let fresh = cached.is_none().then(|| {
                let mut generic_failed = false;
                let mut check_useful = |output: &Mana, is_fixed: bool| -> bool {
                    let mut tapped = pool.clone();
                    tapped.add(output);
                    if tapped.spendable_units(cost) <= spendable {
                        return false;
                    }
                    if fixed_only {
                        let Some(fixed_output) = source.fixed.as_ref().filter(|_| !is_fixed) else {
                            return true;
                        };
                        let mut without = fixed_total
                            .get_or_insert_with(|| model.fixed_total(pool))
                            .clone();
                        without.spend(fixed_output);
                        without.add(output);
                        if without.can_pay(cost) {
                            return true;
                        }
                    }
                    let plain_generic =
                        !is_fixed && single_mana_obligation && is_plain_generic_only(output);
                    if plain_generic && generic_failed {
                        return false;
                    }
                    let payable = || {
                        model
                            .problem(&tapped, &obligations)
                            .reserving_tap(source.permanent)
                            .feasible_with_supply(&supply)
                    };
                    let ok = if let Some(cache) = fixed_cache.as_mut().filter(|_| is_fixed) {
                        if let Some(cached) = cache.get(source_index, ()) {
                            debug_assert_eq!(
                                cached,
                                payable(),
                                "deduplicated useful payment tap differed from exact check"
                            );
                            cached
                        } else {
                            let result = payable();
                            cache.insert(source_index, (), result);
                            result
                        }
                    } else {
                        payable()
                    };
                    if plain_generic && !ok {
                        generic_failed = true;
                    }
                    ok
                };
                let mut units = 0;
                let mut first = None;
                let mut fixed_useful = false;
                let mut offered_abilities = Vec::new();
                let mut source_output_choice = false;
                if let Some(output) = source
                    .fixed
                    .as_ref()
                    .filter(|output| check_useful(output, true))
                {
                    fixed_useful = true;
                    units = output.total();
                    first = Some(output);
                }
                for ability in source.abilities.iter().filter(|ability| ability.automatic) {
                    let ManaActivationKind::Activated(index) = ability.kind else {
                        unreachable!("automatic choice taps are activated abilities");
                    };
                    let mut offered = false;
                    for output in ability.outputs.iter() {
                        if offered
                            && output.total() <= units
                            && (output_choice
                                || source_output_choice
                                || first.is_some_and(|prev| {
                                    prev == output
                                        || (!color_matters && same_spend_effects(prev, output))
                                }))
                        {
                            continue;
                        }
                        if !check_useful(output, false) {
                            continue;
                        }
                        offered = true;
                        units = units.max(output.total());
                        let previous = *first.get_or_insert(output);
                        if previous != output {
                            source_output_choice |=
                                color_matters || !same_spend_effects(previous, output);
                        }
                    }
                    if offered && !options.explicit {
                        offered_abilities.push(index);
                    }
                }
                ProfileTap {
                    source,
                    fixed_useful,
                    offered_abilities,
                    units,
                    first,
                    output_choice: source_output_choice,
                }
            });
            let entry = cached.map_or_else(|| fresh.as_ref().unwrap(), |i| &seen_profiles[i]);
            if entry.fixed_useful {
                fixed.push(Action::TapForMana {
                    player,
                    permanent: source.permanent,
                });
            }
            if !options.explicit {
                for &ability_index in &entry.offered_abilities {
                    abilities.push(Action::ActivateAbility {
                        player,
                        permanent: source.permanent,
                        ability_index,
                    });
                }
            }
            output_choice |= entry.output_choice;
            if let Some(output) = entry.first {
                useful_taps.push(UsefulTap { source, output });
                single_units &= entry.units == 1;
                offered_units = offered_units.saturating_add(entry.units);
            }
            if dedup_profiles {
                if let Some(entry) = fresh {
                    seen_profiles.push(entry);
                }
            }
        }
        if !options.other_choice && !output_choice {
            if offered_units <= missing {
                return PaymentTaps::Determined(useful_taps);
            }
            let matching_plain_pool =
                pool.classes().is_empty() && pool.usable_total(cost) == spendable;
            if single_units
                && (spendable == 0 || matching_plain_pool)
                && !self.automatic_mana_payment(player)
                && obligations.len() == 1
                && !extra
            {
                if let Some(taps) = self.determined_source_counts(
                    model,
                    pool,
                    cost,
                    usize::from(missing),
                    useful_taps,
                    options.need_taps,
                ) {
                    return PaymentTaps::Determined(taps);
                }
            }
        }
        abilities.extend(fixed);
        PaymentTaps::Choose(abilities)
    }

    /// An independent witness still needs a colored activation after its
    /// fixed taps. No intermediate pool can pay the bill, and the only
    /// writes that the next tap may see are the tap, mana and turn history.
    fn plain_payment_prefix(&self, saved: &PaymentCompletion) -> bool {
        use super::event::EventKind;

        let player = saved.player;
        let Some((payer, payment, CostComponent::Mana { cost, .. })) = self.paying() else {
            return false;
        };
        let board = self.layer_board();
        payer == player
            && *cost == saved.cost
            && self.state.suspended_decision.is_none()
            && self.payment_help(player, payment).is_empty()
            && self.state.effects.is_empty()
            && self.state.delayed_triggers.is_empty()
            // A cast or entry trigger cannot observe a fixed tap.
            && ![EventKind::PermanentTapped, EventKind::AbilityActivated, EventKind::Simultaneous]
                .into_iter().any(|kind| self.possible_trigger_kinds().contains(kind))
            && board.mana_trigger_sources.iter().all(|ids| ids.is_empty())
            && board
                .fixed_activation_reads(player)
                .is_some_and(|reads| !reads.any())
            && !board.arithmetic.flags.has(PaymentMask::MANA_MULTIPLIERS)
            && board.arithmetic.reads.history == HistoryMask::default()
            && !board.arithmetic.stateful_tap()
    }

    pub(super) fn execute_automatic_payment(
        &mut self,
        mut action: Action,
        completion: &mut Option<Box<PaymentCompletion>>,
    ) -> Result<(), AgentError> {
        let mut prefix = completion.take_if(|saved| self.plain_payment_prefix(saved));
        while let (Some(saved), &Action::TapForMana { player, permanent }) = (&mut prefix, &action)
        {
            let mut next = None;
            self.execute_action_with(&action, |game, _| {
                let before = game.state.revisions();
                game.activate_fixed_tap(player, permanent)?;
                let after = game.state.revisions();
                if after
                    == (super::game::Revisions {
                        tapped_and_combat: before.tapped_and_combat.wrapping_add(1),
                        history: after.history,
                        mana_pools: after.mana_pools,
                        ..before
                    })
                    && game.state.suspended_decision.is_none()
                    && !game.is_game_over()
                    && matches!(game.paying(), Some((payer, _, CostComponent::Mana {cost, ..}))
                        if payer == player && *cost == saved.cost)
                    && game.pooled_mana(player) == saved.pool
                {
                    next = saved.remaining.next().and_then(|step| step.action(player));
                }
                if next.is_none() {
                    game.resume_after_mana_production(player)?;
                }
                Ok(())
            })?;
            self.skip_trivial_count += 1;
            let Some(step) = next else { return Ok(()) };
            #[cfg(debug_assertions)]
            {
                let space = self
                    .pending_choice_action_space()
                    .ok_or_else(|| AgentError("missing choice after automatic mana tap".into()))?;
                let (space, _) = self.fold_action_space(space);
                debug_assert_eq!(
                    Some(&step),
                    self.automatic_payment_action(&space, &mut None)?.as_ref()
                );
            }
            action = step;
            if let Action::TapForMana { permanent, .. } = action {
                let fixed = self
                    .fixed_tap(permanent)
                    .ok_or_else(|| AgentError("missing fixed tap in payment witness".into()))?;
                saved.pool.add(&fixed.mana);
            }
        }
        self.execute_action(&action)?;
        self.skip_trivial_count += 1;
        Ok(())
    }

    /// Tap an offered fixed source, then return to its caller with the mana
    /// still in the pool.
    pub(crate) fn tap_for_mana_action(
        &mut self,
        player: PlayerId,
        permanent: PermanentId,
    ) -> Result<(), AgentError> {
        self.activate_fixed_tap(player, permanent)?;
        self.resume_after_mana_production(player)
    }

    fn activate_fixed_tap(
        &mut self,
        player: PlayerId,
        permanent: PermanentId,
    ) -> Result<(), AgentError> {
        if self.activations_prohibited(permanent)
            || self.activation_lock(player, None) == super::effects::ActivationLock::All
            || (self.with_layer_board(|board| self.has_activation_bars(board, player))
                && self.activation_barred_for(&self.layer_board(), player, permanent))
        {
            return Err(AgentError("illegal mana activation".into()));
        }
        self.produce_fixed_tap(player, permanent)
    }

    /// An enclosing payment owns its completion. Only standalone mana
    /// production finishes a priority action here.
    pub(super) fn resume_after_mana_production(
        &mut self,
        player: PlayerId,
    ) -> Result<(), AgentError> {
        if self.state.suspended_decision.is_some() {
            return self.advance_mana_upfront();
        }
        match self.paying() {
            Some((payer, payment, CostComponent::Mana { cost, .. })) if payer == player => {
                // Preserve exact payment for ordinary mana production. A
                // chosen sacrifice can change which triggers and targets are
                // available when the enclosing announcement finishes.
                if self.payment_help(player, payment).is_empty()
                    && !self.offers_life_for_mana(player, cost)
                    && !self.offers_extra_payment_taps(player)
                    && !self.awaiting_return_needs_tap(player, payment)
                {
                    let pool = self.pooled_mana(player);
                    if pool.usable_total(cost) == u16::from(cost.mana_value)
                        && pool.can_pay(cost)
                        && !self.can_produce_mana_with_chosen_sacrifice(player, &pool)
                    {
                        return self.finish_mana_payment(player);
                    }
                }
                self.advance_payment(player, payment.clone())
            }
            None => {
                self.state.priority_mut().on_non_pass_action();
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn can_produce_mana_with_chosen_sacrifice(&self, player: PlayerId, pool: &Mana) -> bool {
        if !self
            .shared_payment_sources(player)
            .activation_facts
            .sacrifices
        {
            return false;
        }
        let model = PaymentModel::current(self, player, None);
        let mut obligations = None;
        model
            .sources
            .iter()
            .enumerate()
            .any(|(source, mana_source)| {
                mana_source
                    .abilities
                    .iter()
                    .enumerate()
                    .any(|(index, ability)| {
                        ability
                            .chosen
                            .as_ref()
                            .is_some_and(|choice| choice.how == How::Sacrificed)
                            && model
                                .problem(
                                    pool,
                                    obligations.get_or_insert_with(|| {
                                        self.payment_obligations_for(player, &model)
                                    }),
                                )
                                .activation_is_legal(source, index)
                    })
            })
    }

    /// Produce mana and retain any triggered choice before advancing its caller.
    fn produce_fixed_tap(
        &mut self,
        player: PlayerId,
        permanent: PermanentId,
    ) -> Result<(), AgentError> {
        self.begin_announcement(Announcement::Mana);
        let before = (self.pending_choice.is_none()
            && self.state.suspended_decision.is_none()
            && self.mana_capture(player).is_some())
        .then(|| self.state.players[player.0].mana_pool.total());
        // The caller's decision is still active for an exact tap. Move it into
        // the bonus only when the payer must make a choice.
        let choice = self.produce_tap(player, AutomaticTap::fixed(permanent));
        self.complete_announcement(Announcement::Mana);
        if let Some(before) = before {
            let produced = self.state.players[player.0].mana_pool.total() - before;
            self.mana_capture(player).unwrap().float(produced);
        }
        if let Some(mut choice) = choice? {
            let (frame, caller) = self.take_mana_caller(player);
            let Decision::ManaChoice { resume, .. } = choice.as_mut() else {
                unreachable!("mana production suspends only for a bonus choice");
            };
            *resume = caller;
            self.suspend_resolution(frame, *choice);
        }
        Ok(())
    }

    pub(crate) fn can_pay_with_mana_abilities(
        &self,
        player: PlayerId,
        cost: &ManaCost,
        sacrifice: Option<PermanentId>,
    ) -> bool {
        self.mana_affordability(player, sacrifice)(cost)
    }

    pub(super) fn mana_affordability(
        &self,
        player: PlayerId,
        sacrifice: Option<PermanentId>,
    ) -> impl Fn(&ManaCost) -> bool + '_ {
        let life = self.payment_life_owed(player);
        let pool = self.pooled_mana(player);
        let model = PaymentModel::current(self, player, sacrifice);
        move |cost| {
            let obligations = Obligation::mana_and_life(cost, life);
            model.problem(&pool, &obligations).is_feasible()
        }
    }

    /// Whether `count` distinct `candidates` can be sacrificed with the rest
    /// still payable, each chosen permanent free to tap for mana first. With
    /// delve, every sacrificed card that will join the graveyard pays {1}
    /// more (CR 601.2h, 702.66a): `payable` gets how many the choice puts
    /// there.
    fn sacrifices_payable(
        &self,
        model: &PaymentModel<'_>,
        candidates: impl Iterator<Item = SacrificeCandidate>,
        count: usize,
        feeds: Option<&impl Fn(PermanentId) -> bool>,
        payable: impl Fn(&PaymentModel<'_>, usize) -> bool,
    ) -> bool {
        let Some(feeds) = feeds else {
            return model
                .sacrifice_choice_exists(candidates, count, &[], |model, _| payable(model, 0));
        };
        let (feeding, other): (Vec<_>, Vec<_>) =
            candidates.partition(|candidate| feeds(candidate.id));
        (0..=count.min(feeding.len())).rev().any(|fed| {
            model.sacrifice_choice_exists(feeding.iter().copied(), fed, &[], |model, taken| {
                model.sacrifice_choice_exists(
                    other.iter().copied(),
                    count - fed,
                    taken,
                    |model, _| payable(model, fed),
                )
            })
        })
    }

    /// Whether the announced costs can be paid, optionally starting with a
    /// particular chosen-object tap.
    pub(crate) fn activation_payment_possible(
        &self,
        player: PlayerId,
        payment: &Payment<impl Borrow<EffectiveActivation> + Clone>,
        selected_tap: Option<PermanentId>,
    ) -> bool {
        let Some(free) = self.free_tap_payment(payment) else {
            return self.modeled_payment_possible(player, payment, selected_tap);
        };
        let answer = selected_tap.is_none_or(|id| {
            free.cost.count > 0
                && !free.held.contains(&id)
                && self.tap_component_accepts(
                    player,
                    &payment.operation,
                    free.cost,
                    free.toward,
                    id,
                )
        }) && free.suffices(self, player, payment);
        debug_assert_eq!(
            answer,
            self.modeled_payment_possible(player, payment, selected_tap),
            "a {{0}} pending tap payment differs from the matcher"
        );
        answer
    }

    /// A pending payment that owes only counted taps competes for sources
    /// only through the taps it holds, so it is payable when enough other
    /// candidates remain untapped.
    fn free_tap_payment<'a, A>(&self, payment: &'a Payment<A>) -> Option<FreeTapPayment<'a>> {
        let (_, pending, _) = self.paying()?;
        if self.state.suspended_decision.is_some() {
            return None;
        }
        let mut taps = payment.owed.iter().filter_map(|component| match component {
            CostComponent::Tap(cost, toward) => Some((cost, *toward)),
            _ => None,
        });
        let (cost, toward) = taps.next().filter(|_| taps.next().is_none())?;
        let (mana, _) = payment.mana();
        let leaves = |component: &CostComponent| {
            matches!(
                component,
                CostComponent::Sacrifice(..)
                    | CostComponent::ReturnToHand(..)
                    | CostComponent::Grantor(_, How::Exiled | How::Sacrificed)
            ) || matches!(component, CostComponent::Source(how) if how.leaves_battlefield())
        };
        if mana.mana_value != 0
            || mana.x != 0
            || payment.life_cost().amount != 0
            || payment.owed.iter().any(leaves)
            || pending.owed.iter().any(leaves)
            || pending
                .receipt
                .contributions()
                .iter()
                .any(|paid| paid.how.leaves_battlefield())
        {
            return None;
        }
        // The taps `reserve_announced_payment` holds for the pending payment.
        let source = match pending.operation {
            Operation::Activation {
                source: ActivationSource::Permanent(permanent),
                ..
            } if pending.owes(&CostComponent::Source(How::Tapped)) => Some(permanent),
            _ => None,
        };
        let grantors = pending.owed.iter().filter_map(|component| match component {
            CostComponent::Grantor(object, How::Tapped) => Some(*object),
            _ => None,
        });
        let chosen = pending
            .receipt
            .contributions()
            .iter()
            .filter(|paid| paid.how == How::Tapped && paid.toward.is_counted_tap())
            .map(|paid| paid.object);
        let held = source
            .into_iter()
            .chain(
                grantors
                    .chain(chosen)
                    .filter_map(|object| self.state.permanent_of(object)),
            )
            .collect();
        Some(FreeTapPayment { cost, toward, held })
    }

    pub(super) fn modeled_payment_possible(
        &self,
        player: PlayerId,
        payment: &Payment<impl Borrow<EffectiveActivation> + Clone>,
        selected_tap: Option<PermanentId>,
    ) -> bool {
        let help = payment.help_source().for_remaining_cost(payment.mana().0);
        let Some((model, reservations, _)) =
            PaymentModel::for_announced(self, player, &payment.operation, help)
        else {
            return false;
        };
        self.model_covers_payment(player, payment, model, reservations, selected_tap)
    }

    fn model_covers_payment(
        &self,
        player: PlayerId,
        payment: &Payment<impl Borrow<EffectiveActivation> + Clone>,
        mut model: PaymentModel<'_>,
        reservations: [Option<SourceReservation>; 2],
        selected_tap: Option<PermanentId>,
    ) -> bool {
        // CR 601.2g-h. A permanent exiled as payment cannot also be
        // sacrificed for the mana, so some choice must leave it payable.
        if let Some(what) = payment.owed.iter().find_map(|component| match component {
            CostComponent::Exile { what, .. } => Some(what),
            _ => None,
        }) {
            return self.announced_cost_payable(
                player,
                payment,
                &model,
                reservations,
                selected_tap,
                0,
            ) && !self
                .exile_payment_choices(player, payment, what, None)
                .is_empty();
        }
        if let Some(CostComponent::ExileTotalManaValue { owed, .. }) = payment.owed.first() {
            for reservation in reservations.into_iter().flatten() {
                model.reserve(reservation);
            }
            let payable = |model: &PaymentModel<'_>| {
                self.announced_cost_payable(player, payment, model, [None; 2], selected_tap, 0)
            };
            return payable(&model)
                && ExileTotals::new(
                    &self.exile_total_candidates(player, payment),
                    *owed..=*owed,
                    None,
                    model.competing_sacrifices(),
                )
                .payable(&model, *owed, &payable);
        }
        let Some((how, cost, toward)) = payment.owed.iter().find_map(|component| match component {
            CostComponent::Sacrifice(cost, toward) => Some((How::Sacrificed, cost, *toward)),
            CostComponent::ReturnToHand(cost, toward) if !cost.predicate.requires_tapped() => {
                Some((How::Returned, cost, *toward))
            }
            _ => None,
        }) else {
            return self.announced_cost_payable(
                player,
                payment,
                &model,
                reservations,
                selected_tap,
                0,
            );
        };
        for reservation in reservations.into_iter().flatten() {
            model.reserve(reservation);
        }
        let candidates =
            self.sacrifice_payment_candidates(player, payment, how, cost, toward, None);
        self.sacrifices_payable(
            &model,
            candidates.into_iter(),
            cost.count,
            self.payment_help(player, payment)
                .delve
                .map(|_| self.sacrifice_feeds_graveyard(player))
                .as_ref(),
            |model, arrivals| {
                self.announced_cost_payable(
                    player,
                    payment,
                    model,
                    [None; 2],
                    selected_tap,
                    arrivals,
                )
            },
        )
    }

    /// Price every candidate from one projection of the pending payment.
    /// The matcher shares each eligible class's answer across its members.
    pub(super) fn tap_payment_choices(
        &self,
        player: PlayerId,
        payment: &Payment,
        cost: &TapCost,
        toward: Toward,
    ) -> Vec<PermanentId> {
        let candidates = self.tap_component_candidates(player, &payment.operation, cost, toward);
        if payment.owed.iter().any(|cost| {
            matches!(
                cost,
                CostComponent::Sacrifice(..) | CostComponent::ReturnToHand(..)
            )
        }) {
            return candidates
                .into_iter()
                .filter(|&id| self.activation_payment_possible(player, payment, Some(id)))
                .collect();
        }
        if let Some(free) = self.free_tap_payment(payment) {
            let choices = if free.suffices(self, player, payment) {
                candidates
                    .into_iter()
                    .filter(|id| !free.held.contains(id))
                    .collect()
            } else {
                Vec::new()
            };
            debug_assert_eq!(
                choices,
                self.tap_component_candidates(player, &payment.operation, cost, toward)
                    .into_iter()
                    .filter(|&id| self.modeled_payment_possible(player, payment, Some(id)))
                    .collect::<Vec<_>>(),
                "{{0}} pending tap choices differ from the matcher"
            );
            return choices;
        }
        let help = payment.help_source().for_remaining_cost(payment.mana().0);
        let Some((model, reservations, _)) =
            PaymentModel::for_announced(self, player, &payment.operation, help)
        else {
            return Vec::new();
        };
        let pool = self.pooled_mana(player);
        let obligations = self.announced_obligations(player, payment, model.coupled.is_some(), 0);
        model
            .problem(&pool, &obligations)
            .reserving(reservations, None)
            .counted_choices(&candidates, cost.count)
    }

    /// Price the announced mana and counted taps on the same board.
    fn announced_cost_payable<A>(
        &self,
        player: PlayerId,
        payment: &Payment<A>,
        model: &PaymentModel<'_>,
        reservations: [Option<SourceReservation>; 2],
        selected_tap: Option<PermanentId>,
        arrivals: usize,
    ) -> bool {
        let pool = self.pooled_mana(player);
        let obligations =
            self.announced_obligations(player, payment, model.coupled.is_some(), arrivals);
        let tap = payment.owed.iter().find_map(|component| match component {
            CostComponent::Tap(cost, toward) => Some((cost, *toward)),
            _ => None,
        });
        if let Some((cost, toward)) = tap
            .filter(|_| obligations.iter().all(Obligation::owes_nothing) && model.coupled.is_none())
        {
            // With no mana or life owed, the matcher's answer is whether
            // enough unreserved candidates remain untapped.
            let [first, second] =
                reservations.map(|r| r.filter(|r| r.taps()).map(SourceReservation::permanent));
            let answer = model
                .supply(SourcePolicy::All, &OnceLock::new())
                .counted_taps_suffice(
                    self.tap_component_candidate_iter(player, &payment.operation, cost, toward),
                    cost.count,
                    selected_tap,
                    [first, second, None],
                );
            debug_assert_eq!(
                answer,
                {
                    let candidates =
                        self.tap_component_candidates(player, &payment.operation, cost, toward);
                    model
                        .problem(&pool, &obligations)
                        .reserving(
                            reservations,
                            Some(CountedTaps {
                                candidates: &candidates,
                                count: cost.count,
                                selected: selected_tap,
                            }),
                        )
                        .is_feasible()
                },
                "counted taps without obligations differ from the matcher"
            );
            return answer;
        }
        let candidates = tap.map(|(cost, toward)| {
            self.tap_component_candidates(player, &payment.operation, cost, toward)
        });
        let counted = tap
            .zip(candidates.as_deref())
            .map(|((cost, _), candidates)| CountedTaps {
                candidates,
                count: cost.count,
                selected: selected_tap,
            });
        model
            .problem(&pool, &obligations)
            .reserving(reservations, counted)
            .is_feasible()
    }

    /// Hold the source and grantor costs before considering which other
    /// permanents can leave as payment (CR 601.2g-h).
    fn departure_model<'a>(
        &'a self,
        player: PlayerId,
        operation: &Operation<impl Borrow<EffectiveActivation>>,
        help: HelpSource<'a>,
    ) -> Option<(PaymentModel<'a>, impl Fn(PermanentId) -> bool)> {
        let (mut model, reservations, _) =
            PaymentModel::for_announced(self, player, operation, help)?;
        for reservation in reservations.into_iter().flatten() {
            model.reserve(reservation);
        }
        let competes = model.competing_sacrifices();
        Some((model, competes))
    }

    /// CR 601.2g-h. The departure model already holds the Craft source.
    /// Reserving a material never consumes a fixed tap.
    fn exile_mana<A>(
        &self,
        player: PlayerId,
        payment: &Payment<A>,
        model: &PaymentModel<'_>,
        first: PermanentId,
        single_pick: bool,
    ) -> ExileMana {
        match payment.owed.as_slice() {
            [CostComponent::Exile { .. }, CostComponent::Mana { .. }] => {}
            [CostComponent::Exile { .. }, CostComponent::Mana { .. }, CostComponent::Source(How::Exiled)]
                if model.coupled.is_none() => {}
            _ => return ExileMana::Individual,
        }
        let obligations = self.announced_obligations(player, payment, model.coupled.is_some(), 0);
        let Some(cost) = Obligation::mana_only(&obligations) else {
            return ExileMana::Individual;
        };
        let pool = self.pooled_mana(player);
        let exact = model.exact_tap_model();
        let taps = exact.as_ref().unwrap_or(model);
        if taps.coupled.is_none() && taps.fixed_total(&pool).can_pay(cost) {
            return ExileMana::Fixed;
        }
        if single_pick {
            return ExileMana::Individual;
        }
        ExileMana::for_sacrifices(model, &pool, &obligations, first)
    }

    /// The permanents a cost may exile that leave the mana payable. A
    /// permanent chosen for exile may tap for mana first but cannot also be
    /// sacrificed for it (CR 601.2g-h).
    pub(super) fn exile_payment_choices<A: Borrow<EffectiveActivation> + Clone>(
        &self,
        player: PlayerId,
        payment: &Payment<A>,
        what: &ObjectSelector,
        selected: Option<ObjectId>,
    ) -> Vec<ObjectId> {
        let source = self.payment_source_object(&payment.operation);
        let mut candidates = self.select(what, &self.cost_frame(player, source));
        if let Some(object) = selected {
            candidates.retain(|&candidate| candidate == object);
        }
        // Graveyard exiles never compete for a permanent.
        let model = LazyCell::new(|| {
            self.departure_model(player, &payment.operation, payment.help_source())
        });
        let mut mana = None;
        candidates.retain(|&object| {
            let Some(permanent) = self.state.permanent_of(object) else {
                return true;
            };
            let Some((model, competes)) = model.as_ref() else {
                return true;
            };
            if !competes(permanent) {
                return true;
            }
            let reserved = || {
                self.announced_cost_payable(
                    player,
                    payment,
                    &model.reserving_sacrifice(permanent),
                    [None; 2],
                    None,
                    0,
                )
            };
            if let Some(ExileMana::Shared { sources, path }) = &mut mana {
                #[cfg(feature = "benchmark")]
                crate::benchmark_payments::begin_plan(model.sources.len());
                if let Some(steps) = path {
                    ExileMana::bind(sources, steps, permanent);
                }
                #[cfg(feature = "benchmark")]
                crate::benchmark_payments::end_plan(path);
            }
            match mana.get_or_insert_with(|| {
                self.exile_mana(player, payment, model, permanent, selected.is_some())
            }) {
                ExileMana::Fixed => {
                    debug_assert!(model.sources.len() > 8 || reserved());
                    true
                }
                ExileMana::Individual => reserved(),
                ExileMana::Shared { path, .. } => {
                    debug_assert_eq!(
                        *path,
                        model.reserving_sacrifice(permanent).search(
                            self.pooled_mana(player),
                            self.announced_obligations(player, payment, false, 0),
                            SourcePolicy::All,
                        ),
                        "exile reservation changed the ordered payment witness"
                    );
                    path.is_some()
                }
            }
        });
        candidates
    }

    /// A pick is legal only if the remaining permanents can complete the
    /// exact total while leaving the mana payable (CR 601.2g-h).
    pub(super) fn exile_total_choices(
        &self,
        player: PlayerId,
        payment: &Payment,
        selected: Option<ObjectId>,
    ) -> Vec<ObjectId> {
        let Some(CostComponent::ExileTotalManaValue { owed, .. }) = payment.owed.first() else {
            return Vec::new();
        };
        let Some((model, competes)) =
            self.departure_model(player, &payment.operation, payment.help_source())
        else {
            return Vec::new();
        };
        let candidates = self.exile_total_candidates(player, payment);
        let payable = |model: &PaymentModel<'_>| {
            self.announced_cost_payable(player, payment, model, [None; 2], None, 0)
        };
        let base_payable = LazyCell::new(|| payable(&model));
        candidates
            .iter()
            .filter_map(|&(id, value)| {
                let object = self.permanent_object(id)?;
                if selected.is_some_and(|pick| pick != object) {
                    return None;
                }
                let reserved = competes(id).then(|| model.reserving_sacrifice(id));
                let start = match &reserved {
                    Some(next) if payable(next) => next,
                    None if *base_payable => &model,
                    _ => return None,
                };
                let remaining = *owed - value;
                ExileTotals::new(&candidates, remaining..=remaining, Some(id), &competes)
                    .payable(start, remaining, &payable)
                    .then_some(object)
            })
            .collect()
    }

    /// The sacrifices that leave a payable cost. Priority and the payment
    /// decision use the same reservations and mana permissions.
    pub(super) fn sacrifice_payment_choices<'a>(
        &'a self,
        player: PlayerId,
        payment: &'a Payment,
        how: How,
        cost: &'a SacrificeCost,
        toward: Toward,
        selected: Option<PermanentId>,
    ) -> impl Iterator<Item = PermanentId> + 'a {
        let model = self.departure_model(player, &payment.operation, payment.help_source());
        // A counted cost still needs all the other eligible permanents to
        // check whether the selection can be completed.
        let candidates = self.sacrifice_payment_candidates(
            player,
            payment,
            how,
            cost,
            toward,
            selected.filter(|_| cost.count == 1),
        );
        // CR 602.2b, 601.2g–h. With only the sacrifice left to pay,
        // each eligible permanent leaves exactly the same number of
        // distinct companions. Earlier picks are already filtered out.
        let help = self.payment_help(player, payment);
        let count_only = how == How::Sacrificed
            && matches!(
                payment.owed.as_slice(),
                [CostComponent::Sacrifice(..)]
                    | [CostComponent::Sacrifice(..), CostComponent::Mana { .. }]
            )
            && help.is_empty()
            && model
                .as_ref()
                .is_some_and(|(model, _)| model.coupled.is_none())
            && self
                .announced_obligations(player, payment, false, 0)
                .iter()
                .all(Obligation::owes_nothing);
        let feeds = self.sacrifice_feeds_graveyard(player);
        // CR 601.2h, 701.61a. A choice can consume at most one Food
        // and add at most one card to the graveyard.
        let missing = self.forage_shortfall(player, payment, toward);
        let foods = if missing == 0 {
            [None; 2]
        } else {
            self.unspent_forage_foods(player, payment)
        };
        let mut shared = [None; 2];
        let mut by_name = Vec::new();
        (0..candidates.len()).filter_map(move |index| {
            let SacrificeCandidate {
                id: permanent,
                name,
            } = candidates[index];
            if selected.is_some_and(|id| id != permanent) {
                return None;
            }
            let (model, competes) = model.as_ref()?;
            let delve_feeds = help.delve.map(|_| &feeds);
            let fed = usize::from(delve_feeds.is_some_and(|feeds| feeds(permanent)));
            let can_choose = |model: &PaymentModel<'_>| {
                let payable = |model: &PaymentModel<'_>, arrivals| {
                    self.announced_cost_payable(
                        player,
                        payment,
                        model,
                        [None; 2],
                        None,
                        fed + arrivals,
                    )
                };
                if cost.count == 1 {
                    return payable(model, 0);
                }
                let rest = candidates.iter().copied().filter(|other| {
                    other.id != permanent && (name.is_none() || other.name != name)
                });
                self.sacrifices_payable(model, rest, cost.count - 1, delve_feeds, payable)
            };
            // Only noncompeting picks excluding the same name and feeding
            // delve equally leave interchangeable completions.
            let mut solve = || {
                if competes(permanent) {
                    return can_choose(&model.reserving_sacrifice(permanent));
                }
                let results = if let Some(group) = name {
                    if group >= by_name.len() {
                        by_name.resize(group + 1, [None; 2]);
                    }
                    &mut by_name[group]
                } else {
                    &mut shared
                };
                if let Some(result) = results[fed] {
                    debug_assert_eq!(result, can_choose(model));
                    return result;
                }
                let result = can_choose(model);
                results[fed] = Some(result);
                result
            };
            let payable = if count_only {
                let enough = candidates.len() >= cost.count;
                debug_assert_eq!(enough, solve());
                enough
            } else {
                solve()
            };
            let forage_remains = || {
                missing == 0
                    || foods.iter().flatten().any(|&food| food != permanent)
                    || (missing == 1 && how == How::Sacrificed && feeds(permanent))
            };
            (payable && forage_remains()).then_some(permanent)
        })
    }

    fn forage_shortfall(&self, player: PlayerId, payment: &Payment, toward: Toward) -> usize {
        if toward == Toward::Forage {
            return 0;
        }
        let Some(exiled) = payment.owed.iter().find_map(|part| match part {
            CostComponent::Forage { exiled } => Some(*exiled),
            _ => None,
        }) else {
            return 0;
        };
        let Some(spell) = payment.operation.spell() else {
            return 0;
        };
        let needed = usize::from(FORAGE_CARDS - exiled);
        let cards = self.graveyard_payers(player, spell).take(needed).count();
        if cards == needed {
            return 0;
        }
        (needed - cards).saturating_sub(self.graveyard_arrivals(player, payment).len())
    }

    fn unspent_forage_foods(
        &self,
        player: PlayerId,
        payment: &Payment,
    ) -> [Option<PermanentId>; 2] {
        let mut foods = self
            .forage_food_candidates(player, Asker::Rules)
            .filter(|&food| {
                self.permanent_object(food).is_some_and(|object| {
                    !payment
                        .receipt
                        .paid_as(How::Sacrificed)
                        .chain(payment.receipt.paid_as(How::Returned))
                        .any(|spent| spent == object)
                })
            });
        [foods.next(), foods.next()]
    }

    /// When only the exile total varies, price the fixed bill once for
    /// the whole X menu. Keep the competing search lazy so checking for
    /// the first legal announcement at priority can still stop early.
    pub(super) fn exile_activation_totals(
        &self,
        player: PlayerId,
        source: ActivationSource,
        ability_index: usize,
        ability: &EffectiveActivation,
        most: u8,
    ) -> Option<Box<impl Fn(u8) -> bool + '_>> {
        if !matches!(source, ActivationSource::Permanent(_))
            || ability.mana_cost.x != 0
            || !ability.mana_cost.monocolored_hybrid().is_empty()
            || ability.restrictions.exhaust
            || ability.has_mode_costs()
            || ability.equip
        {
            return None;
        }
        // The exile cost may be accompanied by {T}. Any other cost
        // needs the full announcement, as it may itself depend on X.
        if ability.costs.len() != 1 + usize::from(ability.taps_source()) {
            return None;
        }

        let announced = ability.with_announced_x(i32::from(most))?;
        let operation = Operation::activation(source, ability_index, announced, i32::from(most));
        let payment = self.activation_cost_payment(player, operation)?;
        let help = HelpSource::Fixed(self.payment_help(player, &payment));
        let (model, competes) = self.departure_model(player, &payment.operation, help)?;
        let candidates = self.exile_total_candidates(player, &payment);
        let payable = move |model: &PaymentModel<'_>| {
            self.announced_cost_payable(player, &payment, model, [None; 2], None, 0)
        };
        let totals =
            payable(&model).then(|| ExileTotals::new(&candidates, 0..=most, None, competes));
        Some(Box::new(move |x| {
            totals
                .as_ref()
                .is_some_and(|t| t.payable(&model, x, &payable))
        }))
    }

    /// Price the given announcement of a stack ability.
    pub(crate) fn activation_payable(
        &self,
        player: PlayerId,
        source: ActivationSource,
        ability_index: usize,
        ability: &EffectiveActivation,
        x: u8,
    ) -> bool {
        // A waived equip cost is {0}.
        if self.activation_has_free_alternative(player, self.activation_object(source), ability) {
            return true;
        }
        // Price the payment after announcement has closed exhaust reuse.
        if ability.restrictions.exhaust && self.exhaust_reuse_available(player) {
            let mut branch = self.fork_unobserved();
            branch.record_exhaust_start(player, ability);
            return branch.activation_operation_payable(player, source, ability_index, ability, x);
        }
        self.activation_operation_payable(player, source, ability_index, ability, x)
    }

    pub(super) fn activation_hybrid_payable(
        &self,
        player: PlayerId,
        source: ActivationSource,
        ability_index: usize,
        ability: &EffectiveActivation,
        x: u8,
        prefix: super::game::HybridAnnouncement,
    ) -> bool {
        if self.activation_has_free_alternative(player, self.activation_object(source), ability) {
            return true;
        }
        let board = matches!(source, ActivationSource::Permanent(_)).then(|| self.layer_board());
        super::play::find_payable_hybrid(
            &ability.mana_cost,
            false,
            prefix,
            &mut std::collections::HashSet::new(),
            &|announced_cost| {
                let mut announced = ability.clone();
                announced.mana_cost = match (source, &board) {
                    (ActivationSource::Permanent(permanent), Some(board))
                        if !ability.has_mode_costs() =>
                    {
                        self.price_activation_cost(board, permanent, ability, announced_cost)
                    }
                    _ => announced_cost,
                };
                if prefix.count() > 0
                    && ability.has_mode_costs()
                    && !self.activation_targets_available(
                        player,
                        source,
                        ability_index,
                        &announced,
                        i32::from(x),
                        &mut None,
                    )
                {
                    return None;
                }
                self.activation_operation_payable(player, source, ability_index, &announced, x)
                    .then(|| announced.mana_cost.clone())
            },
        )
        .is_some()
    }

    fn activation_operation_payable(
        &self,
        player: PlayerId,
        source: ActivationSource,
        ability_index: usize,
        ability: &EffectiveActivation,
        x: u8,
    ) -> bool {
        if !ability.mana_cost.monocolored_hybrid().is_empty() {
            return self.activation_hybrid_payable(
                player,
                source,
                ability_index,
                ability,
                x,
                super::game::HybridAnnouncement::default(),
            );
        }
        let deferred_cost = self.deferred_activation_cost(player, source, ability);
        let cost = deferred_cost.as_ref().unwrap_or(&ability.mana_cost);
        if ability.waterbend
            && ability.costs.is_empty()
            && cost.x == 0
            && self.pending_choice.is_none()
            && self.state.suspended_decision.is_none()
            && !self.activation_priced_by_targets(player, ability)
        {
            // The finalized mana cost is the entire bill. Its source can
            // waterbend too, and each tap can contribute only once.
            let permissions = CostPermissionContext::from_help(Help {
                waterbend: cost.generic_requirement(),
                ..Default::default()
            });
            return self.payable_with_help(player, &self.pooled_mana(player), cost, permissions);
        }
        // The announced model holds life, {T}, loyalty and the source's
        // counters; crew and saddle feasibility is checked with their offers.
        let held_by_model = |cost: &PaymentCost| {
            matches!(
                cost,
                PaymentCost::Life(_)
                    | PaymentCost::Loyalty(_)
                    | PaymentCost::Object {
                        what: ObjectSelector::This,
                        how: How::Tapped,
                    }
                    | PaymentCost::AddCounters { .. }
                    | PaymentCost::TapPower { .. }
                    | PaymentCost::RemoveCounters {
                        from: ObjectSelector::This,
                        ..
                    }
            )
        };
        // With no mana or life owed there is no competition for payment
        // sources.
        let at_priority = self.pending_choice.is_none() && self.state.suspended_decision.is_none();
        let owes_no_sources = at_priority && cost.mana_value == 0 && ability.life_cost() == 0;
        if !ability.announces_x()
            && !ability.waterbend
            && !ability.tap_creatures_for_mana
            && ability.costs.iter().all(held_by_model)
        {
            // The offer already checked its tap, counters and crew.
            if owes_no_sources {
                return true;
            }
            let payable = || {
                let operation = Operation::activation(source, ability_index, ability, i32::from(x));
                self.can_pay_announced_activation(player, cost, &operation)
            };
            // CR 602.2b, 601.2g–h. The priced mana is the entire bill.
            // Spending from the pool needs no source or grantor reservation.
            if at_priority
                && ability.costs.is_empty()
                && self.state.players[player.0].mana_pool.mana().can_pay(cost)
            {
                debug_assert!(payable());
                return true;
            }
            return payable();
        }
        let mut ability = Cow::Borrowed(ability);
        if let Some(cost) = deferred_cost {
            ability.to_mut().mana_cost = cost;
        }
        let operation =
            Operation::activation(source, ability_index, ability.as_ref(), i32::from(x));
        let counted_tap = || {
            let mut taps = ability.costs.iter().filter_map(|cost| match cost {
                PaymentCost::Tap(cost, toward) => Some((cost, *toward)),
                _ => None,
            });
            let tap = taps.next().filter(|_| taps.next().is_none())?;
            let competing = |cost: &PaymentCost| {
                !held_by_model(cost) || matches!(cost, PaymentCost::TapPower { .. })
            };
            (owes_no_sources
                && !ability.announces_x()
                && !ability.waterbend
                && !ability.tap_creatures_for_mana
                && x == 0
                && !self.activation_priced_by_targets(player, &ability)
                && ability
                    .costs
                    .iter()
                    .all(|cost| matches!(cost, PaymentCost::Tap(..)) || !competing(cost)))
            .then_some(tap)
        };
        if let Some((tap, toward)) = counted_tap() {
            // Only the taps are owed: enough candidates other than a tapped
            // source must remain untapped.
            let source = match source {
                ActivationSource::Permanent(permanent) if ability.taps_source() => Some(permanent),
                _ => None,
            };
            let answer = self
                .tap_component_candidate_iter(player, &operation, tap, toward)
                .filter(|&id| Some(id) != source)
                .take(tap.count)
                .count()
                == tap.count;
            debug_assert_eq!(
                answer,
                self.counted_activation_payable(player, operation),
                "a {{0}} tap-only activation differs from the matcher"
            );
            return answer;
        }
        self.counted_activation_payable(player, operation)
    }

    fn counted_activation_payable(
        &self,
        player: PlayerId,
        operation: Operation<impl Borrow<EffectiveActivation> + Clone>,
    ) -> bool {
        self.activation_cost_payment(player, operation)
            .is_some_and(|payment| self.activation_payment_possible(player, &payment, None))
    }

    fn activation_cost_payment<A: Borrow<EffectiveActivation>>(
        &self,
        player: PlayerId,
        operation: Operation<A>,
    ) -> Option<Payment<A>> {
        Some(Payment {
            stage: Default::default(),
            owed: self.cost_components(player, &operation).ok()?,
            operation,
            receipt: Default::default(),
            evidence_batches: Vec::new(),
        })
    }

    /// Whether `operation`, considered at priority, can pay `cost` beside
    /// its source's own costs.
    pub(crate) fn can_pay_announced_activation(
        &self,
        player: PlayerId,
        cost: &ManaCost,
        operation: &Operation<impl Borrow<EffectiveActivation>>,
    ) -> bool {
        let pool = self.state.players[player.0].mana_pool.mana();
        if let Operation::Activation { ability, .. } = operation {
            let ability = ability.borrow();
            if ability.costs.is_empty()
                && !ability.waterbend
                && !ability.tap_creatures_for_mana
                && self.current_hand_mana(player).is_none()
            {
                if let Some(answer) = PaymentProblem::fixed_mana_payable(self, player, pool, cost) {
                    return answer;
                }
            }
        }
        let Some((model, reservations, life)) = PaymentModel::for_announced(
            self,
            player,
            operation,
            HelpSource::Fixed(Help::default()),
        ) else {
            return false;
        };
        let obligations = Obligation::mana_and_life(cost, life);
        model
            .problem(pool, &obligations)
            .reserving(reservations, None)
            .is_feasible()
    }

    /// Whether choosing `mana` at the pending `ManaChoice` leaves a complete
    /// witness, counting the triggered mana abilities that still resolve
    /// after it from the same production.
    pub(crate) fn mana_choice_completes_payment(&self, player: PlayerId, mode: usize) -> bool {
        let model = PaymentModel::current(self, player, None);
        let Some(Decision::ManaChoice { choices, .. }) =
            self.state.suspended_decision.as_ref().map(|s| &s.decision)
        else {
            return false;
        };
        self.mana_choice_payable(player, &model, choices, mode)
    }

    /// An already-open replacement order needs a native transition even if
    /// the activation that opened it has spent its source.
    pub(super) fn replacement_order_payable(
        &self,
        player: PlayerId,
    ) -> impl Fn(&usize) -> bool + '_ {
        let payment = self.has_payment_obligations(player).then(|| {
            #[cfg(test)]
            {
                self.payment_cache.borrow_mut().coupled.replacement_models += 1;
            }
            let model = PaymentModel::current(self, player, None);
            let obligations = self.payment_obligations_for(player, &model);
            (model, self.pooled_mana(player), obligations)
        });
        move |&mode| {
            let Some((model, pool, obligations)) = &payment else {
                return true;
            };
            obligations.is_empty()
                || model
                    .problem(pool, obligations)
                    .witness_after(PaymentCandidate::Mode(mode))
                    .is_some()
        }
    }

    fn mana_choice_payable(
        &self,
        player: PlayerId,
        model: &PaymentModel,
        choices: &[Mana],
        mode: usize,
    ) -> bool {
        if let Some(probe) = choices
            .get(mode)
            .and_then(|mana| self.after_color_suffix(mana))
        {
            let model = PaymentModel::current(&probe, player, None);
            return probe.mana_choice_payable(player, &model, choices, mode);
        }
        PaymentProblem::for_mana_choice(self, player, model, choices, mode, SearchMode::Feasibility)
            .is_some()
    }

    fn plain_mana_choice(&self, model: &PaymentModel) -> bool {
        // Only plain outputs share obligations and supply across every mode.
        model.coupled.is_none()
            && matches!(
                self.state.suspended_decision.as_ref().map(|s| &s.decision),
                Some(Decision::ManaChoice { production, .. }) if production.is_plain_output()
            )
    }

    /// Feasible `Decision::ManaChoice` modes; when every offered mode leads to
    /// an indistinguishable payment state under manual payment, collapse to the
    /// single deterministic first mode (`len == 1`) so games with and without
    /// `skip_trivial` stay in lockstep.
    pub(crate) fn mana_choice_actions(&self, player: PlayerId, choices: &[Mana]) -> Vec<Action> {
        let model = PaymentModel::current(self, player, None);
        let mut modes: Vec<usize> = if self.plain_mana_choice(&model) {
            let obligations = self.payment_obligations(player);
            if obligations.is_empty() {
                (0..choices.len()).collect()
            } else {
                let pool = self.pooled_mana(player);
                let supply = OnceLock::new();
                (0..choices.len())
                    .filter(|&mode| {
                        let mut after = pool.clone();
                        after.add(&choices[mode]);
                        model
                            .problem(&after, &obligations)
                            .feasible_with_supply(&supply)
                    })
                    .collect()
            }
        } else if let Some(payment) = &model.coupled {
            payment.choice_modes(&model, choices)
        } else {
            (0..choices.len())
                .filter(|&mode| self.mana_choice_payable(player, &model, choices, mode))
                .collect()
        };
        if modes.len() > 1
            && model.coupled.is_none()
            && !self.automatic_mana_payment(player)
            && self.equivalent_mana_choices(player, &model, &modes)
        {
            modes.truncate(1);
        }
        modes
            .into_iter()
            .map(|mode| Action::ChooseMode { player, mode })
            .collect()
    }

    /// Compare the real commitment of every offered output before collapsing
    /// `Decision::ManaChoice` for a manual seat. Surplus mana and receipts read
    /// by converge keep the color choice open. A priority float has no
    /// announced cost.
    fn equivalent_mana_choices(
        &self,
        player: PlayerId,
        model: &PaymentModel,
        modes: &[usize],
    ) -> bool {
        let Some(Decision::ManaChoice {
            choices,
            resume,
            production:
                ManaProduction::Output {
                    source: Some(source),
                    tapped: Some(tapped),
                    ..
                },
            ..
        }) = self.state.suspended_decision.as_ref().map(|s| &s.decision)
        else {
            return false;
        };
        let Some((&first_mode, rest_modes)) = modes.split_first() else {
            return false;
        };
        let first_output = &choices[first_mode];
        if rest_modes
            .iter()
            .any(|&mode| !same_spend_effects(first_output, &choices[mode]))
        {
            return false;
        }
        if self.offers_extra_payment_taps(player)
            || self.with_layer_board(|board| board.arithmetic.reads.facts.has(FactMask::MANA))
        {
            return false;
        }
        let cost = match resume.as_deref() {
            None => {
                let Some((payer, payment, CostComponent::Mana { cost, .. })) = self.paying() else {
                    return false;
                };
                if payer != player
                    || !self.payment_help(player, payment).is_empty()
                    || self.payment_reads_spent_colors(payment)
                {
                    return false;
                }
                cost
            }
            Some(Decision::Payment(progress)) => {
                let Some(CostComponent::Mana { cost, .. }) = progress.owed.first() else {
                    return false;
                };
                if progress.player != player
                    || progress.waterbends()
                    || self
                        .paying()
                        .is_some_and(|(_, payment, _)| self.payment_reads_spent_colors(payment))
                {
                    return false;
                }
                cost
            }
            _ => return false,
        };
        if !tapped.matched.is_empty()
            && self
                .matching_mana_triggers(&self.layer_board(), player, tapped)
                .next()
                .is_some()
        {
            return false;
        }
        let Some(permanent) = self.state.permanent_of(*source) else {
            return false;
        };
        let view = self.characteristics(permanent);
        // A ManaChoice retains the output, not the ability index. If the
        // source could have paid an additional cost for these modes, ask.
        let mut candidates = view.activated_abilities.iter().filter(|ability| {
            ability.mana_choices().is_some_and(|mut printed| {
                scale_mana_choices(&mut printed, tapped.multiplier);
                printed == *choices
            })
        });
        if !candidates
            .next()
            .is_some_and(|ability| ability.is_simple_mana_tap())
            || candidates.any(|ability| !ability.is_simple_mana_tap())
        {
            return false;
        }
        let pool = self.pooled_mana(player);
        let mut next_pools = Vec::with_capacity(modes.len());
        for &mode in modes {
            let mut next_pool = pool.clone();
            next_pool.add(&choices[mode]);
            let spendable = next_pool.spendable_units(cost);
            if spendable != next_pool.total() || next_pool.usable_total(cost) != spendable {
                return false;
            }
            next_pools.push(next_pool);
        }
        // Every mode either pays with no surplus, leaves the same residual
        // pips on a unit-only board, or determines the same remaining taps.
        if next_pools.iter().all(|next_pool| next_pool.can_pay(cost)) {
            return true;
        }
        let single_unit_remaining = model.sources.iter().all(|s| {
            (!s.untapped || s.fixed.as_ref().is_none_or(|m| m.total() <= 1))
                && s.abilities
                    .iter()
                    .all(|a| a.cost.mana_value == 0 && a.outputs.iter().all(|m| m.total() <= 1))
        });
        if single_unit_remaining
            && remaining_pips(&next_pools[0], cost).is_some_and(|first| {
                next_pools[1..]
                    .iter()
                    .all(|next_pool| remaining_pips(next_pool, cost) == Some(first))
            })
        {
            return true;
        }
        self.same_determined_taps(model, player, next_pools.iter().map(|pool| (pool, cost)))
    }

    fn same_determined_taps<'a>(
        &self,
        model: &PaymentModel,
        player: PlayerId,
        states: impl IntoIterator<Item = (&'a Mana, &'a ManaCost)>,
    ) -> bool {
        if model
            .sources
            .iter()
            .any(|s| s.abilities.iter().any(|a| !a.automatic))
        {
            return false;
        }
        let mut first: Option<Vec<UsefulTap>> = None;
        for (state_pool, state_cost) in states {
            let (fixed_payable, can_pay) =
                self.automatic_payability(model, state_pool, player, state_cost);
            if !can_pay {
                return false;
            }
            let PaymentTaps::Determined(taps) = self.useful_payment_taps(
                model,
                state_pool,
                player,
                state_cost,
                Help::default(),
                TapOptions {
                    fixed_payable,
                    need_taps: true,
                    ..Default::default()
                },
            ) else {
                return false;
            };
            if let Some(previous) = &first {
                if previous.len() != taps.len()
                    || !previous.iter().zip(taps).all(|(a, b)| {
                        a.source.permanent == b.source.permanent
                            && same_spend_effects(a.output, b.output)
                    })
                {
                    return false;
                }
            } else {
                first = Some(taps);
            }
        }
        true
    }

    fn after_mana_choice(&self, player: PlayerId, mana: &Mana) -> Option<(Mana, Vec<Obligation>)> {
        let mut pool = self.pooled_mana(player);
        pool.add(mana);
        let mut obligations = self.payment_obligations(player);
        if let Some(SuspendedResolution {
            decision: Decision::ManaChoice { production, .. },
            ..
        }) = &self.state.suspended_decision
        {
            let after = match production {
                ManaProduction::Output {
                    tapped: Some(tapped),
                    ..
                } if !tapped.matched.is_empty() => bonus_alternatives(
                    mana,
                    self.matching_mana_triggers(&self.layer_board(), player, tapped)
                        .map(|trigger| trigger.output),
                ),
                ManaProduction::Output { .. } => return Some((pool, obligations)),
                ManaProduction::Split { .. } => return None,
                ManaProduction::Bonus {
                    produced, pending, ..
                } => bonus_alternatives(produced, pending.iter().map(|bonus| &bonus.output)),
            };
            if after != [Mana::default()] {
                obligations.insert(
                    0,
                    Obligation::Output {
                        choices: after.into(),
                        life_cost: 0.into(),
                        life_delta: 0,
                    },
                );
            }
        }
        Some((pool, obligations))
    }

    pub(crate) fn activate_mana_ability(
        &mut self,
        player: PlayerId,
        permanent: PermanentId,
        ability_index: usize,
    ) -> Result<(), AgentError> {
        if !self.can_activate_mana_ability(player, permanent, ability_index) {
            return Err(AgentError("illegal mana activation".into()));
        }
        self.start_mana_ability(player, permanent, ability_index)
    }

    /// Both priority and payment activations resolve inline (CR 605.3b).
    pub(super) fn start_mana_ability(
        &mut self,
        player: PlayerId,
        permanent: PermanentId,
        ability_index: usize,
    ) -> Result<(), AgentError> {
        self.begin_mana_activation(player, permanent, ability_index);
        self.advance_mana_upfront().inspect_err(|_| {
            self.abort_announcement(Announcement::Mana);
        })?;
        self.state.clear_loop_watch();
        Ok(())
    }

    fn begin_mana_activation(
        &mut self,
        player: PlayerId,
        permanent: PermanentId,
        ability_index: usize,
    ) {
        self.begin_announcement(Announcement::Mana);
        let characteristics = self.characteristics(permanent);
        let ability = &characteristics.activated_abilities[ability_index];
        let raw = self.layer_view(permanent);
        let activation = Box::new(ManaUpfrontActivation::new(
            ability.mana_cost.clone(),
            &raw.activated_abilities[ability_index],
        ));
        if self.ability_coverage.is_some() {
            let key = self.permanent_object(permanent).and_then(|source| {
                self.coverage_activation(
                    source,
                    ability_index,
                    &raw.activated_abilities[ability_index],
                )
            });
            if let Some(key) = key {
                self.coverage_sink()
                    .mana_activations
                    .insert((permanent, ability_index), key);
            }
        }
        self.record_exhaust_start(player, ability);
        self.record_activation(permanent, ability, &[]);
        let (frame, resume) = self.take_mana_caller(player);
        self.suspend_resolution(
            frame,
            Decision::ManaUpfront {
                player,
                permanent,
                ability_index,
                tap_remaining: activation.tap_cost.as_ref().map_or(0, |cost| cost.count),
                departure_remaining: activation
                    .sacrifice
                    .as_ref()
                    .map_or(usize::from(activation.exile.is_some()), |cost| cost.count),
                activation,
                resume,
            },
        );
    }

    fn take_mana_caller(
        &mut self,
        player: PlayerId,
    ) -> (super::decision::Execution, Option<Box<Decision>>) {
        match self.state.suspended_decision_mut().take() {
            Some(caller) => (caller.execution, Some(Box::new(caller.decision))),
            None => (Frame::new(player, Vec::new()).into(), None),
        }
    }

    fn choosing_land_for_mana(&self) -> bool {
        matches!(
            self.state.suspended_decision.as_ref().map(|s| &s.decision),
            Some(Decision::ManaUpfront { activation, departure_remaining: 1, .. })
                if matches!(activation.output, Effect::AddManaOfType { of: ManaTypeSource::PaidCouldProduce })
                    && activation.mana_cost.mana_value == 0 && activation.suffix.is_empty()
        )
    }

    /// Payment sources are in battlefield order. Check only the selected
    /// permanent when committing a choice.
    pub(super) fn mana_chosen_cost_actions(
        &self,
        player: PlayerId,
        selected: Option<PermanentId>,
    ) -> Vec<Action> {
        let model = PaymentModel::current(self, player, None);
        let obligations = self.payment_obligations_for(player, &model);
        let Some(Obligation::Choose(choice)) = obligations.first() else {
            return Vec::new();
        };
        let pool = self.pooled_mana(player);
        let resources = model.resources();
        let funded = selected.is_none()
            && model
                .coupled
                .as_ref()
                .is_some_and(|payment| payment.choice_funds_payment(&pool, &obligations));
        // Share only feasibility within this menu. A submitted object always
        // gets its own pinned search, even if another choice was equivalent.
        let mut classes = match (model.coupled.as_deref(), choice.how) {
            _ if selected.is_some() || choice.candidates.len() <= 1 => None,
            (None, _) | (_, How::Exiled) => Some(SourceClassCache::new(&model, &obligations, &[])),
            (Some(payment), How::Sacrificed) if self.choosing_land_for_mana() => {
                let mut classes = SourceClassCache::new(&model, &obligations, &[]);
                classes.share_land_transitions(self, payment);
                Some(classes)
            }
            _ => None,
        };
        model
            .sources
            .iter()
            .enumerate()
            .filter(|(_, source)| selected.is_none_or(|id| id == source.permanent))
            .filter(|&(index, source)| choice.can_pay_with(source, &resources, index))
            .filter(|&(index, source)| {
                let permanent = source.permanent;
                let probe = || {
                    model
                        .problem(&pool, &obligations)
                        .step_is_legal(PaymentCandidate::Chosen(permanent))
                };
                if funded {
                    debug_assert!(probe());
                    return true;
                }
                let Some(classes) = &mut classes else {
                    return probe();
                };
                if model.coupled.is_some() {
                    let value = if choice.how == How::Exiled {
                        self.object_mana_value(source.object)
                    } else {
                        0
                    };
                    return classes.transition_payable(self, index, value, probe);
                }
                // The uncoupled solver sees only the source's payment profile.
                if let Some(payable) = classes.get(index, 0) {
                    debug_assert_eq!(payable, probe(), "chosen cost source {index}");
                    return payable;
                }
                let payable = probe();
                classes.insert(index, 0, payable);
                payable
            })
            .map(|(_, source)| Action::SelectCard {
                player,
                object: source.object,
            })
            .collect()
    }

    pub(crate) fn pay_mana_chosen_cost(
        &mut self,
        player: PlayerId,
        object: ObjectId,
    ) -> Result<(), AgentError> {
        let permanent = self
            .state
            .permanent_of(object)
            .filter(|&id| !self.mana_chosen_cost_actions(player, Some(id)).is_empty())
            .ok_or_else(|| AgentError("illegal mana cost selection".into()))?;
        self.apply_mana_cost_choice(permanent);
        self.advance_mana_upfront()
    }

    /// Reserve the selected permanent until the activation commits its costs.
    fn apply_mana_cost_choice(&mut self, permanent: PermanentId) {
        let object = self.live_permanent(permanent).object;
        let Some(SuspendedResolution {
            decision:
                Decision::ManaUpfront {
                    tap_remaining,
                    departure_remaining,
                    activation,
                    ..
                },
            ..
        }) = self.state.suspended_decision_mut()
        else {
            return;
        };
        let how = if *tap_remaining > 0 {
            *tap_remaining -= 1;
            How::Tapped
        } else {
            *departure_remaining -= 1;
            activation.departure_how()
        };
        activation.chosen.contribute(object, how, Toward::Printed);
    }

    /// Payment offers and coupled search read the same unpaid costs, in payment order.
    fn upfront_object_costs<'a>(
        &'a self,
        player: PlayerId,
        permanent: PermanentId,
        activation: &'a ManaUpfrontActivation,
        tap_remaining: usize,
        departure_remaining: usize,
    ) -> impl Iterator<Item = ChosenObjects> + 'a {
        let taps = activation
            .tap_cost
            .iter()
            .filter(move |_| tap_remaining > 0)
            .map(move |cost| {
                let asker = Asker::if_present(self.permanent_object(permanent));
                ChosenObjects {
                    how: How::Tapped,
                    remaining: tap_remaining,
                    candidates: self
                        .tap_cost_candidates(player, cost, asker, Some(permanent))
                        .collect::<Vec<_>>()
                        .into(),
                }
            });
        let sacrifices = activation
            .sacrifice
            .iter()
            .filter(move |_| departure_remaining > 0)
            .map(move |cost| {
                let candidates = self.with_layer_board(|board| {
                    self.mana_sacrifice_candidates(board, player, permanent, cost)
                        .filter(|&id| {
                            let object = self.live_permanent(id).object;
                            !activation.sacrificed().any(|chosen| chosen == object)
                        })
                        .collect::<Vec<_>>()
                });
                ChosenObjects {
                    how: How::Sacrificed,
                    remaining: departure_remaining,
                    candidates: candidates.into(),
                }
            });
        let exile = activation
            .exile
            .iter()
            .filter(move |_| departure_remaining > 0)
            .map(move |clause| {
                self.with_layer_board(|board| {
                    self.mana_exile_choice(board, player, permanent, clause)
                })
            });
        taps.chain(sacrifices).chain(exile)
    }

    fn mana_x_cost(&self, mode: usize) -> Option<ManaCost> {
        let Decision::ManaUpfront {
            permanent,
            ability_index,
            activation,
            ..
        } = &self.state.suspended_decision.as_ref()?.decision
        else {
            return None;
        };
        let x = u8::try_from(mode).ok()?;
        let cost = &activation.mana_cost;
        cost.mana_value.checked_add(cost.x.checked_mul(x)?)?;
        let board = self.layer_board();
        let ability = board
            .view(*permanent)
            .activated_abilities
            .get(*ability_index)?;
        (activation.needs_x() && x >= ability.x_min)
            .then(|| self.price_activation_cost(&board, *permanent, ability, cost.with_x(x)))
    }

    fn unmodified_x_filter(
        board: &LayerBoard,
        player: PlayerId,
        definition: &ActivatedAbilityDefinition,
    ) -> bool {
        board.play_rules[player.0]
            .activation_cost_modifiers
            .is_empty()
            && definition.cost_modifications.is_empty()
            && !definition.restrictions.power_up
            && matches!(
                definition.mana_parts(),
                Some((
                    Effect::AddManaCombination {
                        amount: EffectValue::X,
                        ..
                    },
                    _
                ))
            )
    }

    fn mana_x_range(
        &self,
        player: PlayerId,
        model: &PaymentModel,
    ) -> std::ops::RangeInclusive<usize> {
        // An unmodified X-for-X filter can change colors, but every unit
        // it produces consumes one from this same supply. Count only net
        // growth. Keep the full domain for discounts or amplified outputs.
        let board = self.layer_board();
        let buy_mana = self.life_to_mana_permission(player).is_some();
        let (gross, _) = model.source_bounds(
            &model.resources(),
            None,
            |_, mana| (u64::from(mana.total()), 0),
            |source, _, ability| {
                let mut output = max_output(&ability.outputs);
                if ability.facts.announces_x {
                    let ManaActivationKind::Activated(index) = ability.kind else {
                        return (u64::from(u8::MAX), 0);
                    };
                    let definition = &board
                        .view(model.sources[source].permanent)
                        .activated_abilities[index];
                    let filter =
                        output == 1 && Self::unmodified_x_filter(&board, player, definition);
                    output = if filter { 0 } else { 255 };
                }
                if buy_mana {
                    output += if ability.facts.unverified_suffix {
                        255
                    } else {
                        ability.life_delta.max(0) as u64
                    };
                }
                (output, 0)
            },
            |_| false,
            |total, _| total >= 255,
        );
        let life = if buy_mana {
            model.life.most_payable()
        } else {
            0
        };
        let hand: u64 = model
            .coupled
            .iter()
            .filter_map(|c| c.hand.as_ref())
            .flat_map(|hand| &hand.sources)
            .filter_map(|&(id, index)| self.hand_mana_output(player, id, index))
            .map(|output| u64::from(output.total()))
            .sum();
        let supply = gross + hand + u64::from(self.pooled_mana(player).total()) + u64::from(life);
        let max = (0..=255)
            .take_while(|&mode| {
                self.mana_x_cost(mode)
                    .is_none_or(|cost| u64::from(cost.mana_value) <= supply)
            })
            .last()
            .unwrap_or(0);
        0..=max
    }

    pub(super) fn can_announce_mana_x(&self, player: PlayerId, mode: usize) -> bool {
        let model = PaymentModel::current(self, player, None);
        model.coupled.is_some()
            && self.mana_x_range(player, &model).contains(&mode)
            && model
                .problem(
                    &self.pooled_mana(player),
                    &self.payment_obligations_for(player, &model),
                )
                .step_is_legal(PaymentCandidate::Mode(mode))
    }

    /// CR 602.2b, 601.2b, 601.2f–h: the split happens after the fee and
    /// cannot help pay it. The model has already reserved the producer.
    fn fixed_mana_x_range(
        &self,
        player: PlayerId,
        model: &PaymentModel<'_>,
    ) -> Option<std::ops::RangeInclusive<usize>> {
        let caller = self.state.suspended_decision.as_ref()?;
        let Decision::ManaUpfront {
            permanent,
            ability_index,
            activation,
            tap_remaining: 0,
            departure_remaining: 0,
            ..
        } = &caller.decision
        else {
            return None;
        };
        if model.coupled.as_ref().is_some_and(|c| c.hand.is_some())
            || caller.decisions().nth(1).is_some()
            || self.is_game_over()
            || !activation.tap_source
            || activation.tap_cost.is_some()
            || activation.exert_source
            || activation.discard_hand
            || activation.remove_counters.is_some()
            || activation.add_counters.is_some()
            || activation.life != LifeCost::default()
            || activation.sacrifice.is_some()
            || activation.exile.is_some()
            || activation.graveyard_exile != 0
            || activation.chooses_graveyard()
            || !activation.suffix.is_empty()
            || self.life_to_mana_permission(player).is_some()
        {
            return None;
        }
        let board = self.layer_board();
        let ability = board
            .view(*permanent)
            .activated_abilities
            .get(*ability_index)?;
        // After announcement only the original, entirely unpaid {X}
        // can still be refunded unit for unit.
        let symbols = match activation.announced_x {
            Some(x)
                if ability.mana_cost.x == 1
                    && ability.mana_cost.mana_value == 0
                    && activation.mana_cost.x == 0
                    && activation.mana_cost.generic() == x
                    && activation.mana_cost.mana_value == x =>
            {
                1
            }
            None if activation.mana_cost.mana_value == 0 => activation.mana_cost.x,
            _ => return None,
        };
        if board.arithmetic.stateful_tap()
            || board.arithmetic.sensitive_tap()
            || board.arithmetic.flags.has(PaymentMask::MANA_MULTIPLIERS)
            || !self.state.delayed_triggers.is_empty()
            || board
                .mana_trigger_sources
                .iter()
                .any(|sources| !sources.is_empty())
            || !Self::unmodified_x_filter(&board, player, ability)
        {
            return None;
        }
        let supply = model.fixed_total(&self.pooled_mana(player));
        if mana_has_classes(&supply) {
            return None;
        }
        // For an enclosing bill, prove one allocation before filtering.
        // Produce all units before the filter leaves, so no ability needs
        // to survive its departure. Any X units (including surplus) can
        // pay {X} and be reproduced in the same colors by the split.
        let mut enclosing = if self.pending_choice.is_some() {
            let (payer, payment, CostComponent::Mana { .. }) = self.paying()? else {
                return None;
            };
            let Effect::AddManaCombination {
                amount: EffectValue::X,
                colors,
                restriction: None,
            } = &activation.output
            else {
                return None;
            };
            let coupled = model.coupled.as_ref()?;
            if payer != player
                || symbols != 1
                || coupled.has_auxiliary_costs_or_sources()
                || board
                    .arithmetic
                    .flags
                    .has(PaymentMask::COUNTER_OR_ZONE_REPLACEMENTS)
            {
                return None;
            }
            let reproducible = |mana: &Mana| {
                Color::MANA_TYPES
                    .into_iter()
                    .all(|c| mana.mana[c as usize] == 0 || colors.contains(&c))
            };
            if !reproducible(&supply) {
                return None;
            }
            Some((payment, reproducible, SupplyIndex::all(&[])))
        } else {
            None
        };
        let mut units = usize::from(supply.total());
        let mut resources = None;
        for (index, source) in model.sources.iter().enumerate() {
            if source.abilities.is_empty() {
                continue;
            }
            // CR 122.6. Only one consumer of this permanent's counters,
            // with no other costs or effects that can change later uses.
            let [producer] = source.abilities.as_slice() else {
                return None;
            };
            let ManaActivationKind::Activated(slot) = producer.kind else {
                return None;
            };
            let definition = board.view(source.permanent).activated_abilities.get(slot)?;
            if producer.counter_cost.is_none()
                || definition.costs.len() != 1
                || definition.mana_cost.mana_value != 0
                || definition.mana_cost.x != 0
                || !definition.cost_modifications.is_empty()
                || !definition.restrictions.is_none()
                || definition.has_dynamic_mana_output()
                || !matches!(definition.mana_parts(), Some((_, [])))
                || board.arithmetic.reads.facts.has(FactMask::COUNTERS)
                || board
                    .arithmetic
                    .flags
                    .has(PaymentMask::COUNTER_OR_ZONE_REPLACEMENTS)
                || producer.outputs.is_empty()
                || producer
                    .outputs
                    .iter()
                    .any(|m| m.total() != 1 || mana_has_classes(m))
            {
                return None;
            }
            let uses = model.uses(resources.get_or_insert_with(|| model.resources()), index, 0);
            if activation.announced_x.is_some() && uses == 0 {
                return None;
            }
            if let Some((_, reproducible, index)) = &mut enclosing {
                if !producer.outputs.iter().all(reproducible) {
                    return None;
                }
                index.add_split(&producer.outputs, u8::try_from(uses).ok()?);
            }
            units += uses;
        }
        if let Some((payment, _, index)) = enclosing {
            // Floating all the units must not saturate a pool color.
            u8::try_from(units).ok()?;
            let owed = self.announced_obligations(player, payment, true, 0);
            Obligation::mana_only(&owed)?;
            let demand = Demand::new(model.life, &owed, SourcePolicy::ManaOnly, 0)?;
            if !index.payable(&supply, &demand, [None; 3], None)? {
                return None;
            }
        }
        // As in mana_x_cost, the entire fee must fit in a u8.
        let budget = units.min(usize::from(u8::MAX)) as u8;
        let max = budget.checked_div(symbols)?;
        Some(usize::from(ability.x_min)..=usize::from(max))
    }

    pub(super) fn mana_x_actions(&self, player: PlayerId) -> Vec<Action> {
        let model = PaymentModel::current(self, player, None);
        if model.coupled.is_none() {
            return Vec::new();
        }
        let action = |mode| Action::ChooseMode { player, mode };
        if let Some(modes) = self.fixed_mana_x_range(player, &model) {
            return modes.map(action).collect();
        }
        let obligations = self.payment_obligations_for(player, &model);
        self.mana_x_range(player, &model)
            .filter(|&mode| {
                model
                    .problem(&self.pooled_mana(player), &obligations)
                    .step_is_legal(PaymentCandidate::Mode(mode))
            })
            .map(action)
            .collect()
    }

    pub(super) fn apply_mana_upfront_x(&mut self, mode: usize) -> Result<(), AgentError> {
        let cost = self
            .mana_x_cost(mode)
            .ok_or_else(|| AgentError("invalid mana X".into()))?;
        let Some(SuspendedResolution {
            decision: Decision::ManaUpfront { activation, .. },
            ..
        }) = self.state.suspended_decision_mut()
        else {
            return Err(AgentError("expected mana X".into()));
        };
        activation.announced_x = Some(mode as u8);
        activation.mana_cost = cost;
        Ok(())
    }

    pub(super) fn mana_upfront_actions(&self, player: PlayerId) -> Vec<Action> {
        let model = PaymentModel::current(self, player, None);
        let mut actions = self.payment_mana_actions(&model, player, true);
        let life = self.upfront_life_payments(player, &model);
        actions.extend(life.iter().map(|payment| payment.action(player)));
        let coupled = model.coupled.is_some();
        if (coupled || !life.is_empty() || self.offers_extra_payment_taps(player))
            && self.can_pay_mana_upfront(player)
        {
            actions.push(Action::PayCost { player });
        }
        if coupled {
            self.append_fixed_mana_actions(player, &model, &mut actions);
        } else {
            self.append_mana_floats(player, &mut actions);
        }
        actions
    }

    fn upfront_life_payments(&self, player: PlayerId, model: &PaymentModel) -> Vec<LifePayment> {
        let Some(Decision::ManaUpfront {
            activation,
            tap_remaining: 0,
            departure_remaining: 0,
            ..
        }) = self.state.suspended_decision.as_ref().map(|s| &s.decision)
        else {
            return Vec::new();
        };
        if !LifePayment::available(&activation.mana_cost, model.life_colors) {
            return Vec::new();
        }
        let pool = self.pooled_mana(player);
        let owed = self.payment_obligations_for(player, model);
        model
            .life
            .substitutions(
                &activation.mana_cost,
                model.life_colors,
                activation.life.amount,
            )
            .filter(|&choice| {
                if model.coupled.is_some() {
                    return model
                        .problem(&pool, &owed)
                        .step_is_legal(PaymentCandidate::PayLife(choice));
                }
                let after = PaymentModel::substitute_life(&owed, choice);
                model.problem(&pool, &after).is_feasible()
            })
            .collect()
    }

    pub(super) fn pay_mana_upfront_life(
        &mut self,
        player: PlayerId,
        mode: usize,
    ) -> Result<(), AgentError> {
        let payment = self
            .upfront_life_payments(player, &PaymentModel::current(self, player, None))
            .into_iter()
            .find(|payment| payment.mode() == mode)
            .ok_or_else(|| AgentError("illegal mana activation life payment".into()))?;
        let Decision::ManaUpfront { activation, .. } = &mut self
            .state
            .suspended_decision_mut()
            .as_mut()
            .unwrap()
            .decision
        else {
            unreachable!()
        };
        activation.substitute_life(payment);
        self.advance_mana_upfront()
    }

    /// Commit the automatic fixed-source prefix, then enter native spending.
    /// Neither spending nor chosen output is selected by a search witness.
    pub(crate) fn advance_mana_upfront(&mut self) -> Result<(), AgentError> {
        let Some(suspended) = &self.state.suspended_decision else {
            return Ok(());
        };
        let Decision::ManaUpfront {
            player,
            ref activation,
            tap_remaining,
            departure_remaining,
            ..
        } = suspended.decision
        else {
            return Ok(());
        };
        if activation.needs_x()
            || tap_remaining > 0
            || departure_remaining > 0
            || activation.mana_cost.mana_value == 0 && activation.chooses_graveyard()
        {
            return Ok(());
        }
        // With taps on, a mana-costed activation waits for the payer's taps
        // or PayCost instead of committing the automatic prefix.
        if activation.mana_cost.mana_value > 0 {
            if self.has_mana_floats(player)
                || self.current_hand_mana(player).is_some()
                || self.life_to_mana_permission(player).is_some()
                    && !self.can_pay_mana_upfront(player)
                || self.offers_life_for_mana(player, &activation.mana_cost)
                    && !self
                        .upfront_life_payments(player, &PaymentModel::current(self, player, None))
                        .is_empty()
            {
                return Ok(());
            }
        }
        self.pay_mana_upfront(player)
    }

    fn automatic_upfront_path(&self, player: PlayerId) -> Option<Vec<PaymentStep>> {
        let model = PaymentModel::current(self, player, None);
        let pool = self.pooled_mana(player);
        let obligations = self.payment_obligations_for(player, &model);
        let path = model
            .problem(&pool, &obligations)
            .with_policy(SourcePolicy::AutomaticPrefix)
            .witness()?;
        path.iter()
            .take_while(|step| !matches!(step, PaymentStep::Spend))
            .all(|step| matches!(step, PaymentStep::Fixed(_)))
            .then_some(path)
    }

    pub(crate) fn can_pay_mana_upfront(&self, player: PlayerId) -> bool {
        self.automatic_upfront_path(player).is_some()
    }

    /// Check that the reserved appearances still satisfy the tap cost after funding.
    fn upfront_tap_payers(
        &self,
        player: PlayerId,
        source: PermanentId,
        activation: &ManaUpfrontActivation,
    ) -> Option<Vec<PermanentId>> {
        let Some(cost) = &activation.tap_cost else {
            return Some(Vec::new());
        };
        let asker = Asker::if_present(self.permanent_object(source));
        activation
            .chosen
            .paid_as(How::Tapped)
            .map(|object| {
                let id = self.state.permanent_of(object)?;
                let permanent = self.live_permanent(id);
                (permanent.controller == player
                    && !permanent.tapped
                    && !(cost.another && id == source)
                    && self.permanent_matches_predicate(id, &cost.predicate, asker))
                .then_some(id)
            })
            .collect()
    }

    pub(crate) fn pay_mana_upfront(&mut self, player: PlayerId) -> Result<(), AgentError> {
        if matches!(
            self.state.suspended_decision.as_ref().map(|s| &s.decision),
            Some(Decision::ManaUpfront {
                activation,
                tap_remaining: 0,
                departure_remaining: 0,
                ..
            }) if activation.mana_cost.mana_value == 0 && !activation.chooses_graveyard()
        ) {
            let caller = self.state.suspended_decision_mut().take().unwrap();
            let announced = matches!(&caller.decision, Decision::ManaUpfront {activation,..} if activation.announced_x.is_some());
            self.complete_mana_upfront(caller)?;
            // X = 0 produces no color decision even with trivial choices visible.
            if announced
                && matches!(self.state.suspended_decision.as_ref().map(|s| &s.decision),
                Some(Decision::ManaChoice {choices, production: ManaProduction::Output {..}, ..}) if choices.len() == 1)
            {
                let output = self.state.suspended_decision_mut().take().unwrap();
                self.apply_mana_choice(output, 0)?;
                return self.resume_after_mana_production(player);
            }
            return Ok(());
        }
        let Some(path) = self.automatic_upfront_path(player) else {
            return Ok(());
        };
        let Decision::ManaUpfront { activation, .. } =
            &self.state.suspended_decision.as_ref().unwrap().decision
        else {
            unreachable!()
        };
        let cost = activation.mana_cost.clone();
        for step in path {
            match step {
                PaymentStep::Fixed(source) => {
                    self.perform_automatic_tap(player, AutomaticTap::fixed(source))?;
                }
                PaymentStep::Spend => break,
                _ => unreachable!("validated automatic prefix"),
            }
        }
        let caller = self.state.suspended_decision_mut().take().unwrap();
        self.begin_mana_spend(
            player,
            cost,
            SpendCompletion::Upfront(Box::new(caller.decision)),
            caller.execution,
        )
    }

    /// Whether the activated mana ability is an exhaust ability (CR 702.177a).
    fn mana_ability_is_exhaust(
        &self,
        permanent: PermanentId,
        ability_index: Option<usize>,
    ) -> bool {
        ability_index.is_some_and(|index| {
            self.layer_view(permanent)
                .activated_abilities
                .get(index)
                .is_some_and(|ability| ability.restrictions.exhaust)
        })
    }

    // A fee-funding sacrifice may itself supply a graveyard card (CR 601.2g-h).
    fn finish_mana_fee(&mut self, mut caller: SuspendedResolution) -> Result<(), AgentError> {
        if let Decision::ManaUpfront { activation, .. } = &mut caller.decision {
            if activation.chooses_graveyard() {
                activation.mana_cost = ManaCost::default();
                *self.state.suspended_decision_mut() = Some(caller);
                return Ok(());
            }
        }
        self.complete_mana_upfront(caller)
    }

    // The current activation can tap and then sacrifice its own source.
    // Every caller still needs its reserved permanents when it resumes.
    fn available_forage_foods(
        &self,
        player: PlayerId,
        reservations: &[SourceReservation],
        selected: Option<ObjectId>,
    ) -> impl Iterator<Item = (ObjectId, Option<usize>)> + '_ {
        let mut held = SmallVec::<[PermanentId; 4]>::new();
        let mut hold = |r: SourceReservation| {
            if r.holds_in_place() {
                held.push(r.permanent());
            }
        };
        reservations.iter().copied().for_each(&mut hold);
        if let Some(suspended) = &self.state.suspended_decision {
            for decision in suspended.decisions().rev().skip(1) {
                self.reserve_mana_upfront(decision, &mut hold);
            }
            if let Decision::ManaUpfront {
                permanent,
                activation,
                ..
            } = &suspended.decision
            {
                if activation.source_departure.is_some() {
                    held.push(*permanent);
                }
            }
        }
        let foods: Vec<_> = self
            .forage_food_candidates(player, Asker::Rules)
            .filter(|id| !held.contains(id))
            .filter(|&id| selected.is_none_or(|pick| pick == self.live_permanent(id).object))
            .collect();
        // Search probes one representative. The menu reuses its result for every copy.
        let reps = self.interchangeable_permanent_reps(foods.iter().copied().map(Some));
        foods.into_iter().enumerate().map(move |(i, food)| {
            (
                self.live_permanent(food).object,
                reps.as_ref().and_then(|r| r[i]),
            )
        })
    }

    fn available_forage_cards(
        &self,
        player: PlayerId,
        exiled: u8,
        reserved: &[ObjectId],
    ) -> Vec<ObjectId> {
        let mut chosen = SmallVec::<[ObjectId; 3]>::new();
        if let Some(suspended) = &self.state.suspended_decision {
            for decision in suspended.decisions() {
                if let Decision::ManaUpfront { activation, .. } = decision {
                    chosen.extend(activation.graveyard_cards());
                }
            }
        }
        self.graveyard_choices(
            self.graveyard_objects(player)
                .filter(|id| !reserved.contains(id) && !chosen.contains(id)),
            FORAGE_CARDS - exiled,
        )
    }

    pub(super) fn mana_forage_actions(
        &self,
        player: PlayerId,
        exiled: u8,
        selected: Option<ObjectId>,
    ) -> Vec<Action> {
        let model = PaymentModel::current(self, player, None);
        let Some(payment) = model.coupled.as_ref() else {
            return Vec::new();
        };
        let pool = self.pooled_mana(player);
        let owed = self.payment_obligations_for(player, &model);
        let problem = model.problem(&pool, &owed);
        let payable = |id| problem.step_is_legal(PaymentCandidate::ForageObject(id));
        let mut actions = Vec::new();
        if exiled == 0 {
            let mut legal = Vec::new();
            for (object, rep) in
                self.available_forage_foods(player, &payment.reservations, selected)
            {
                let allowed = rep.map_or_else(|| payable(object), |j| legal[j]);
                legal.push(allowed);
                if allowed {
                    actions.push(Action::SelectCard { player, object });
                }
            }
        }
        let cards = self.available_forage_cards(player, exiled, &self.reserved_graveyard_exiles());
        let by_value = payment.evidence_by_value(self);
        let mut classes = FastHashMap::default();
        for object in cards {
            if selected.is_some_and(|pick| pick != object) {
                continue;
            }
            let allowed = if by_value {
                *classes
                    .entry(self.object_mana_value(object))
                    .or_insert_with(|| payable(object))
            } else {
                payable(object)
            };
            if allowed {
                actions.push(Action::SelectCard { player, object });
            }
        }
        actions
    }

    pub(super) fn apply_mana_forage(&mut self, object: ObjectId) -> Result<(), AgentError> {
        let food = self.state.permanent_of(object).is_some();
        let slot = self.state.suspended_decision_mut();
        let Some(SuspendedResolution {
            decision: Decision::ManaUpfront { activation, .. },
            ..
        }) = slot
        else {
            return Err(AgentError("expected mana forage".into()));
        };
        activation.chosen.contribute(
            object,
            if food { How::Sacrificed } else { How::Exiled },
            Toward::Forage,
        );
        if !food && activation.graveyard_cards().count() < usize::from(FORAGE_CARDS) {
            return Ok(());
        }
        let caller = slot
            .take()
            .ok_or_else(|| AgentError("expected mana forage".into()))?;
        self.complete_mana_upfront(caller)
    }

    pub(crate) fn mana_evidence_value(&self, activation: &ManaUpfrontActivation) -> u16 {
        activation.graveyard_cards().fold(0u16, |sum, id| {
            sum.saturating_add(self.object_mana_value(id).into())
        })
    }

    fn available_evidence<'a>(
        &'a self,
        player: PlayerId,
        activation: &'a ManaUpfrontActivation,
    ) -> impl Iterator<Item = ObjectId> + 'a {
        self.graveyard_objects(player)
            .filter(move |id| !activation.graveyard_cards().any(|chosen| chosen == *id))
    }

    // Count-based exiles still use the ordinary card selection frame. When
    // a later ability needs evidence, the particular card spent matters.
    pub(super) fn mana_exile_payable(
        &self,
        player: PlayerId,
    ) -> impl FnMut(&ObjectId) -> bool + '_ {
        let mut check = (self.has_payment_obligations(player)
            && self
                .shared_payment_sources(player)
                .activation_facts
                .collect_evidence)
            .then(|| self.mana_exile_filter(player));
        move |&object| {
            check
                .as_mut()
                .is_none_or(|payable| payable(PaymentCandidate::ManaExile(object)))
        }
    }

    fn mana_exile_filter(&self, player: PlayerId) -> impl FnMut(PaymentCandidate) -> bool + '_ {
        let model = PaymentModel::current(self, player, None);
        let pool = self.pooled_mana(player);
        let owed = self.payment_obligations_for(player, &model);
        let reserved = self.reserved_graveyard_exiles();
        let by_value = model
            .coupled
            .as_ref()
            .is_some_and(|payment| payment.evidence_by_value(self));
        let mut classes = FastHashMap::default();
        move |step| {
            let problem = model.problem(&pool, &owed);
            if let PaymentCandidate::ManaExile(id) | PaymentCandidate::EvidenceCard(id) = step {
                if reserved.contains(&id) {
                    return false;
                }
                if by_value {
                    return *classes
                        .entry(self.object_mana_value(id))
                        .or_insert_with(|| problem.step_is_legal(step));
                }
            }
            problem.step_is_legal(step)
        }
    }

    pub(super) fn mana_evidence_actions(
        &self,
        player: PlayerId,
        activation: &ManaUpfrontActivation,
        selected: Option<&Action>,
    ) -> Vec<Action> {
        let mut payable = self.mana_exile_filter(player);
        let mut actions = Vec::new();
        for object in self.available_evidence(player, activation) {
            let action = Action::SelectCard { player, object };
            if selected.is_none_or(|pick| *pick == action)
                && payable(PaymentCandidate::EvidenceCard(object))
            {
                actions.push(action);
            }
        }
        let pay = Action::PayCost { player };
        if selected.is_none_or(|pick| *pick == pay)
            && activation
                .collect_evidence
                .is_some_and(|min| self.mana_evidence_value(activation) >= min)
            && payable(PaymentCandidate::PayEvidence)
        {
            actions.push(pay);
        }
        actions
    }

    pub(super) fn apply_mana_evidence(&mut self, action: &Action) -> Result<(), AgentError> {
        let slot = self.state.suspended_decision_mut();
        match action {
            Action::SelectCard { object, .. } => {
                let Some(SuspendedResolution {
                    decision: Decision::ManaUpfront { activation, .. },
                    ..
                }) = slot
                else {
                    return Err(AgentError("expected mana evidence".into()));
                };
                activation
                    .chosen
                    .contribute(*object, How::Exiled, Toward::GraveyardExile);
                Ok(())
            }
            Action::PayCost { .. } => {
                let caller = slot
                    .take()
                    .ok_or_else(|| AgentError("expected mana evidence".into()))?;
                self.complete_mana_upfront(caller)
            }
            _ => Err(AgentError("expected mana evidence".into())),
        }
    }

    /// Commit the remaining activation costs before evaluating its mana output.
    fn complete_mana_upfront(&mut self, caller: SuspendedResolution) -> Result<(), AgentError> {
        let Decision::ManaUpfront {
            player,
            permanent,
            ability_index,
            mut activation,
            resume,
            ..
        } = caller.decision
        else {
            unreachable!()
        };
        let tap_payers = self
            .upfront_tap_payers(player, permanent, &activation)
            .expect("a payable activation has eligible tap payers");
        self.commit_cost_taps(tap_payers, None, player);
        // Tapping the source for mana (CR 106.12) records what the source
        // was, so a sacrifice cost leaves its last known information; the
        // triggered mana abilities it triggers are read from the board once
        // the output is produced (CR 106.12a).
        let mut tapped = None;
        if activation.tap_source {
            self.tap_permanent(permanent, true, Some(player));
            tapped = Some(self.tapped_for_mana(player, permanent));
        }
        if activation.exert_source {
            if let Some(object) = self.permanent_object(permanent) {
                self.exert_permanent(object, player);
            }
        }
        self.pay_life(player, activation.life.amount)?;
        // CR 608.2h. Freeze the sacrificed permanent's layered output now.
        // Cost events and replacements still run before any mana is added.
        if activation.sacrifice.is_some()
            && activation
                .output
                .context_reads()
                .reads(ContextMask::PAID_COST)
        {
            let mut frame = Frame::new(player, Vec::new());
            let source = self.permanent_object(permanent);
            frame.bind_source(source, source);
            frame.env_mut().spent = activation.chosen.clone();
            activation.output = self
                .current_mana_output(&activation.output, &frame, None)
                .ok_or_else(|| AgentError("missing mana sacrifice payer".into()))?;
        }
        let mut events: Vec<_> = activation
            .sacrificed()
            .filter(|&target| self.state.permanent_of(target).is_some())
            .map(|target| ProposedEvent::Sacrifice { target })
            .collect();
        if activation.discard_hand {
            events.extend(
                self.discard_candidates(player, None)
                    .map(|card| self.discard_proposal(card, DiscardCause::Cost(player))),
            );
        }
        if activation.forage {
            for card in activation.graveyard_cards() {
                events.push(self.graveyard_exile_proposal(card)?);
            }
            self.emit_foraged(player, &activation.chosen);
        }
        if activation.collect_evidence.is_some() {
            self.commit_evidence(player, &[activation.graveyard_cards().collect()])?;
        }
        // CR 605.3b: the mana ability is activated once its costs are paid.
        if let Some(object) = self.permanent_object(permanent) {
            self.emit_ability_activated(player, object, None, |game| {
                game.mana_ability_is_exhaust(permanent, Some(ability_index))
            });
        }
        let source = self.state.permanents[permanent].as_ref();
        if let Some(sink) = &mut self.ability_coverage {
            let key = sink.mana_activations.remove(&(permanent, ability_index));
            if let (Some(source), Some(key)) = (source, key) {
                sink.mana_output.insert(source.object, key);
            }
        }
        let output = PendingManaOutput {
            announced_x: activation.announced_x,
            player,
            source: source.map(|source| source.object),
            tapped,
            chosen: source.and_then(|source| source.chosen.clone()),
            spent: if activation.exile.is_some() {
                activation.chosen
            } else {
                PaymentReceipt::default()
            },
            output: activation.output,
            suffix: activation.suffix,
            resume,
        };
        let counter_costs = [
            activation
                .remove_counters
                .map(|(kind, count)| (kind, -i32::from(count))),
            activation
                .add_counters
                .map(|(kind, count)| (kind, i32::from(count))),
        ];
        let has_counter_cost = counter_costs.iter().any(Option::is_some);
        if !has_counter_cost
            && activation.source_departure.is_none()
            && events.is_empty()
            && activation.graveyard_exile == 0
            && activation.exile.is_none()
        {
            return self.complete_mana_output(output, caller.execution);
        }
        let mut costs = Frame::new(player, Vec::new());
        costs.bind_source(output.source, output.source);
        if activation.exile.is_some() {
            costs.env_mut().spent = output.spent.clone();
            costs
                .program
                .edit()
                .push_back(Effect::exile(ObjectSelector::Paid(How::Exiled)));
        }
        if activation.graveyard_exile > 0 {
            let count = usize::from(activation.graveyard_exile);
            costs.program.edit().push_back(Effect::select_cards(
                ObjectSelector::Zone(ZoneType::Graveyard),
                CardPredicate::default(),
                count,
                EffectValue::Fixed(count as i32),
                vec![Effect::exile(ObjectSelector::Selected)],
                vec![],
            ));
        }
        if has_counter_cost || !events.is_empty() {
            let counters = output.source.into_iter().flat_map(|target| {
                counter_costs
                    .into_iter()
                    .flatten()
                    .map(move |(kind, delta)| ProposedEvent::CounterChange {
                        provenance: CounterProvenance::new(EventCause::Cost),
                        target,
                        kind,
                        delta,
                        by: Some(player),
                    })
            });
            let events = events.into_iter().chain(counters);
            costs.batch = Some(self.event_batch(EventBinding::None, events));
        }
        if let Some(how) = activation.source_departure {
            // The departure's last known information includes the cost counters.
            costs.program.edit().push_back(match how {
                How::Exiled => Effect::exile(ObjectSelector::This),
                _ => {
                    debug_assert_eq!(how, How::Sacrificed);
                    Effect::sacrifice_this()
                }
            });
        }
        let mut frame = caller.execution;
        frame.push(
            costs,
            super::decision::ReturnAction::ManaOutput(Box::new(output)),
        );
        self.run_execution(frame)
    }

    /// End the activation before evaluating its output or running its suffix
    /// (CR 401.5, 605.3b). The entry choice survives a sacrifice.
    pub(crate) fn complete_mana_output(
        &mut self,
        pending: PendingManaOutput,
        caller: super::decision::Execution,
    ) -> Result<(), AgentError> {
        self.complete_announcement(Announcement::Mana);
        let PendingManaOutput {
            announced_x,
            player,
            source,
            tapped,
            chosen,
            spent,
            output,
            suffix,
            resume,
        } = pending;
        let (then, suffix): (Vec<_>, Vec<_>) =
            suffix.into_iter().partition(Effect::reads_produced_color);
        let mut frame = Frame::new(player, Vec::new());
        frame.bind_source(source, source);
        frame.env_mut().spent = spent;
        frame.env_mut().x = announced_x.map_or(0, i32::from);
        let concrete = |mut choices: Vec<Mana>, tapped: Option<TappedForMana>, then| {
            if let Some(tapped) = &tapped {
                scale_mana_choices(&mut choices, tapped.multiplier);
            }
            (
                choices,
                ManaProduction::Output {
                    source,
                    tapped,
                    then,
                },
            )
        };
        // Fixed combinations retain their concrete modes. An announced X
        // can be large, so choose one unit per decision (CR 608.2d).
        let (choices, production) = match &output {
            Effect::AddManaCombination {
                amount,
                colors,
                restriction,
            } if announced_x.is_some() => {
                let split = super::resolution::ManaSplit::new(
                    self.effect_value(amount, &frame),
                    colors,
                    restriction,
                );
                match split.completed() {
                    Some(mana) => concrete(vec![mana], tapped, then),
                    None => (
                        split.step_choices().collect(),
                        ManaProduction::Split {
                            source,
                            tapped,
                            then,
                            split: Box::new(split),
                        },
                    ),
                }
            }
            _ => concrete(
                self.concrete_mana_outputs(&output, &frame, chosen.as_deref()),
                tapped,
                then,
            ),
        };
        let caller = SuspendedResolution {
            execution: caller,
            decision: Decision::ManaChoice {
                player,
                choices,
                production,
                resume,
            },
        };
        if suffix.is_empty() {
            *self.state.suspended_decision_mut() = Some(caller);
        } else {
            let mut child = Frame::new(player, suffix);
            child.bind_source(source, source);
            self.run_before_decision(child, caller)?;
        }
        Ok(())
    }

    /// Execute a tap from an exact production prefix, including fixed bonuses.
    fn perform_automatic_tap(
        &mut self,
        player: PlayerId,
        tap: AutomaticTap,
    ) -> Result<(), AgentError> {
        if self.produce_tap(player, tap)?.is_some() {
            return Err(automatic_bonus_choice());
        }
        Ok(())
    }

    /// Produce the source's own mana, then resolve its bonuses on the tapped board.
    fn produce_tap(
        &mut self,
        player: PlayerId,
        tap: AutomaticTap,
    ) -> Result<Option<Box<Decision>>, AgentError> {
        let permanent = tap.permanent;
        // Read fixed abilities on the untapped board. A chosen mode already
        // carries the replacement-adjusted output from the payment witness.
        let (mut produced, ability_index) = match tap.activation {
            Some((index, output)) => (output, Some(index)),
            None => {
                let fixed = self
                    .fixed_tap(permanent)
                    .ok_or_else(|| AgentError("mana source no longer has a fixed tap".into()))?;
                (fixed.mana, None)
            }
        };
        let source = self
            .permanent_object(permanent)
            .expect("an automatic mana source is on the battlefield");
        if self.ability_coverage.is_some() {
            if let Some(index) = ability_index {
                let key = self
                    .layer_view(permanent)
                    .activated_abilities
                    .get(index)
                    .and_then(|ability| self.coverage_activation(source, index, ability));
                if let Some(key) = key {
                    self.coverage_sink().mana(key);
                }
            } else {
                for key in self.coverage_fixed_mana(permanent) {
                    self.coverage_sink().mana(key);
                }
            }
        }
        self.tap_permanent(permanent, true, Some(player));
        self.emit_ability_activated(player, source, None, |game| {
            game.mana_ability_is_exhaust(permanent, ability_index)
        });
        let origin = self.mana_origin(source);
        let tapped = self.tapped_for_mana(player, permanent);
        if ability_index.is_none() {
            produced.scale(tapped.multiplier);
        }
        self.state
            .mana_pool_mut(player)
            .add(&produced, Some(origin));
        let bonuses = self.production_bonuses(player, &tapped);
        Ok(self.resolve_mana_bonuses(player, source, &produced, bonuses, None))
    }

    /// A tap's deterministic output or, if a bonus opens a choice, the
    /// activation the search must include in a witness.
    fn fixed_tap_payment(
        mut output: Mana,
        multiplier: u8,
        bonuses: &[TriggeredManaOutput],
    ) -> (Option<Mana>, Option<ManaActivation>) {
        output.scale(multiplier);
        if bonuses.is_empty() {
            return (Some(output), None);
        }
        // Conditional bonuses see only the original production.
        let mut extra = Mana::default();
        let has_choice = bonuses.iter().any(|bonus| {
            match bonus.alternatives(&output).as_slice() {
                [] => {}
                [mana] => extra.add(mana),
                _ => return true,
            }
            false
        });
        if !has_choice {
            output.add(&extra);
            return (Some(output), None);
        }
        let outputs = production_alternatives(vec![output], bonuses);
        (
            None,
            Some(ManaActivation {
                kind: ManaActivationKind::FixedTap,
                automatic: false,
                tap_source: true,
                chosen: None,
                repeat_outputs: None,
                limited: false,
                source_departure: None,
                counter_cost: None,
                cost: ManaCost::default(),
                outputs: outputs.into(),
                life_cost: 0,
                life_delta: 0,
                graveyard_exile: 0,
                collect_evidence: None,
                facts: ActivationFacts::default(),
            }),
        )
    }

    /// Delayed mana triggers follow battlefield triggers and can change
    /// independently of the evaluated board.
    fn mana_triggers<'a>(&'a self, board: &'a LayerBoard) -> impl Iterator<Item = ManaTrigger<'a>> {
        let mut triggers = Vec::new();
        for (seat, ids) in board.mana_trigger_sources.iter().enumerate() {
            for &id in ids {
                let permanent = self.live_permanent(id);
                let source = permanent.object;
                for (index, ability) in board.view(id).triggered_mana_abilities.iter().enumerate() {
                    let only_for = if ability.enchanted {
                        // Last known host: a trigger source outlives its host's
                        // removal until state-based actions detach it (CR 303.4).
                        let Some(host) = self.state.permanents[id]
                            .as_ref()
                            .and_then(|aura| aura.attached_object())
                        else {
                            continue;
                        };
                        Some(host)
                    } else {
                        None
                    };
                    let output = match &ability.output {
                        TriggeredManaOutput::ChosenColor => {
                            let Some(ValueChoice::Color(color)) = permanent.chosen.as_deref()
                            else {
                                continue;
                            };
                            let mut mana = Mana::default();
                            mana.mana[*color as usize] = 1;
                            Cow::Owned(TriggeredManaOutput::Fixed(mana))
                        }
                        output => Cow::Borrowed(output),
                    };
                    let times =
                        1 + self.additional_mana_triggers(board, source, permanent.controller);
                    for _ in 0..times {
                        triggers.push(ManaTrigger {
                            source,
                            controller: PlayerId(seat),
                            printed_index: Some(index),
                            who: ability.who,
                            only_for,
                            predicate: &ability.predicate,
                            output: output.clone(),
                        });
                    }
                }
            }
        }
        triggers
            .into_iter()
            .chain(self.state.delayed_triggers.iter().filter_map(|trigger| {
                let (who, predicate) = trigger.is_mana_trigger()?;
                let crate::state::ability::Program::Effects(effects) =
                    &trigger.effects.body().program
                else {
                    panic!("expected an effect list")
                };
                let [Effect::AddMana {
                    mana,
                    amount: EffectValue::Fixed(1),
                    until_end_of_combat: false,
                }] = effects.as_slice()
                else {
                    unreachable!("a delayed mana trigger has a fixed immediate output");
                };
                Some(ManaTrigger {
                    source: trigger.source_object(),
                    controller: trigger.controller,
                    printed_index: None,
                    who,
                    only_for: None,
                    predicate,
                    output: Cow::Owned(TriggeredManaOutput::Fixed(mana.clone())),
                })
            }))
    }

    /// The planner's estimate of the outputs of the triggered mana abilities
    /// that `producer` tapping `tapped` for mana would trigger, from the
    /// current board. Play reads them at production (`production_bonuses`).
    /// Production shares one answer per predicate across trigger sources, so
    /// the planner also matches without a trigger source.
    fn tap_bonuses(
        &self,
        triggers: &[ManaTrigger],
        producer: PlayerId,
        tapped: PermanentId,
        view: &Characteristics,
    ) -> SmallVec<[TriggeredManaOutput; 2]> {
        triggers
            .iter()
            .filter(|trigger| {
                trigger.who.includes(trigger.controller, producer)
                    && trigger
                        .only_for
                        .is_none_or(|host| self.permanent_object(tapped) == Some(host))
                    && {
                        let predicate = trigger.predicate;
                        let source =
                            self.object_predicate_source(Asker::SourceNotKept, predicate, |_| None);
                        super::layers::matches_view_after_tap(self, tapped, predicate, view, source)
                    }
            })
            .map(|trigger| trigger.output.as_ref().clone())
            .collect()
    }

    /// Record `permanent`, just tapped for mana, against every triggered
    /// mana ability predicate on the board.
    fn tapped_for_mana(&self, producer: PlayerId, permanent: PermanentId) -> TappedForMana {
        let mut matched = Vec::new();
        let mut attached = false;
        let object = self.permanent_object(permanent);
        let board = self.layer_board();
        for trigger in self.mana_triggers(&board) {
            if trigger.only_for.is_some_and(|host| Some(host) != object) {
                continue;
            }
            let predicate = trigger.predicate;
            // Production reuses one result per predicate across all trigger sources.
            let already_matched = matched.contains(predicate);
            if already_matched
                || self.permanent_matches_predicate(permanent, predicate, Asker::SourceNotKept)
            {
                if !already_matched {
                    matched.push(predicate.clone());
                }
                attached |= trigger.only_for == object;
            }
        }
        TappedForMana {
            matched,
            permanent: attached.then_some(object).flatten(),
            multiplier: self.tap_multiplier(producer, permanent),
        }
    }

    /// The product of every production replacement `producer` tapping
    /// `permanent` for mana meets (CR 614.1): Nyxbloom Ancient's triple,
    /// compounding across copies. Bonus mana added afterward is never scaled.
    pub(crate) fn tap_multiplier(&self, producer: PlayerId, permanent: PermanentId) -> u8 {
        self.with_layer_board(|board| {
            self.matching_tap_multiplier(permanent, board, self.tap_multipliers(producer, board))
        })
    }

    /// Replacements that apply to this producer, before matching the tapped permanent.
    fn tap_multipliers(
        &self,
        producer: PlayerId,
        board: &LayerBoard,
    ) -> impl Iterator<Item = (&CardPredicate, u8)> {
        board
            .arithmetic
            .flags
            .has(PaymentMask::MANA_MULTIPLIERS)
            .then(|| self.functioning_replacements(None))
            .into_iter()
            .flatten()
            .filter_map(move |(_, controller, _, effect)| match effect {
                ReplacementEffect::MultiplyTappedMana {
                    who,
                    predicate,
                    multiplier,
                } if who.includes(controller, producer) => Some((predicate, *multiplier)),
                _ => None,
            })
    }

    fn matching_tap_multiplier<'a>(
        &self,
        permanent: PermanentId,
        board: &LayerBoard,
        multipliers: impl Iterator<Item = (&'a CardPredicate, u8)>,
    ) -> u8 {
        multipliers
            .filter(|(predicate, _)| {
                self.permanent_matches_predicate_on_board(
                    permanent,
                    predicate,
                    Asker::SourceNotKept,
                    board,
                )
            })
            .fold(1u8, |total, (_, multiplier)| {
                total.saturating_mul(multiplier)
            })
    }

    fn matching_mana_triggers<'a>(
        &'a self,
        board: &'a LayerBoard,
        producer: PlayerId,
        tapped: &'a TappedForMana,
    ) -> impl Iterator<Item = ManaTrigger<'a>> {
        self.mana_triggers(board).filter(move |trigger| {
            trigger.who.includes(trigger.controller, producer)
                && tapped.matched.contains(trigger.predicate)
                && trigger
                    .only_for
                    .is_none_or(|host| tapped.permanent == Some(host))
        })
    }

    /// The triggered mana abilities that `producer` tapping a permanent
    /// for mana triggers, read from the board as the mana is produced
    /// (CR 106.12a): a trigger source removed while the ability's costs were
    /// paid triggers nothing, while the tapped permanent answers from
    /// `tapped` even after it left. In board order.
    pub(crate) fn production_bonuses(
        &self,
        producer: PlayerId,
        tapped: &TappedForMana,
    ) -> Vec<PendingManaBonus> {
        if tapped.matched.is_empty() {
            return Vec::new();
        }
        self.matching_mana_triggers(&self.layer_board(), producer, tapped)
            .map(|trigger| PendingManaBonus {
                source: trigger.source,
                printed_index: trigger.printed_index,
                output: trigger.output.into_owned(),
            })
            .collect()
    }

    /// Resolve `bonuses` after `tapped`'s production of `produced` into
    /// `player`'s pool (CR 605.4a): a fixed or single-type bonus adds at
    /// once; a choice among several produced types suspends as a
    /// `ManaChoice` naming its source and holding the rest. The caller
    /// resumes after the last bonus.
    pub(super) fn resolve_mana_bonuses(
        &mut self,
        player: PlayerId,
        tapped: ObjectId,
        produced: &Mana,
        bonuses: Vec<PendingManaBonus>,
        resume: Option<Box<Decision>>,
    ) -> Option<Box<Decision>> {
        let mut pending = bonuses.into_iter();
        while let Some(bonus) = pending.next() {
            let mut choices = bonus.output.alternatives(produced);
            let coverage = self.ability_coverage.as_ref().and_then(|_| {
                let face = self.coverage_face(bonus.source)?;
                let index = bonus.printed_index?;
                let row = default_content_pack().definition(face)?;
                row.triggered_mana_abilities.get(index).filter(|ability| {
                    ability.output == bonus.output
                        || ability.output == TriggeredManaOutput::ChosenColor
                })?;
                Some(CoverageKey(face, AbilityKind::TriggeredMana, index))
            });
            if choices.len() > 1 {
                if let Some(sink) = &mut self.ability_coverage {
                    sink.mana_bonus = coverage;
                }
                return Some(Box::new(Decision::ManaChoice {
                    player,
                    choices: choices.into_vec(),
                    production: ManaProduction::Bonus {
                        source: bonus.source,
                        tapped,
                        produced: produced.clone(),
                        pending: pending.collect(),
                    },
                    resume,
                }));
            }
            if let Some(mana) = choices.pop() {
                if let (Some(sink), Some(key)) = (&mut self.ability_coverage, coverage) {
                    sink.mana(key);
                }
                let origin = self.mana_origin(bonus.source);
                self.state.mana_pool_mut(player).add(&mana, Some(origin));
            }
        }
        resume
    }

    /// The same witness used by automatic production determines PayCost offers.
    pub(crate) fn can_pay_automatic_mana(&self, player: PlayerId, cost: &ManaCost) -> bool {
        let model = PaymentModel::current(self, player, None);
        let pool = self.pooled_mana(player);
        self.automatic_payability(&model, &pool, player, cost).1
    }

    /// `(fixed_payable, can_pay)` for `cost` from `pool` using `model`.
    fn automatic_payability(
        &self,
        model: &PaymentModel,
        pool: &Mana,
        player: PlayerId,
        cost: &ManaCost,
    ) -> (bool, bool) {
        let life = self.payment_life_owed(player);
        let exact = model.exact_tap_model();
        let model = exact.as_ref().unwrap_or(model);
        let fixed_payable = model
            .problem(pool, &Obligation::mana_and_life(cost, life))
            .with_policy(SourcePolicy::FixedOnly)
            .is_feasible();
        if model.coupled.is_some() {
            return (fixed_payable, fixed_payable);
        }
        let can_pay = fixed_payable
            || self.with_choice_tap_model(player, cost, model, |model, owed| {
                model
                    .problem(pool, &owed)
                    .with_policy(SourcePolicy::ManaOnly)
                    .is_feasible()
            }) == Some(true);
        (fixed_payable, can_pay)
    }

    /// Pooled mana with every class and expiry intact.
    pub(crate) fn pooled_mana(&self, player: PlayerId) -> Mana {
        self.state.players[player.0].mana_pool.mana().clone()
    }

    /// Observation only. Neither this assignment nor its residual commits a
    /// spend or determines which legal payment choices to offer.
    pub(crate) fn unfunded_mana(&self, player: PlayerId, cost: &ManaCost) -> ManaCost {
        matcher::unfunded(cost, self.state.players[player.0].mana_pool.mana())
    }

    /// `object` as the producer of mana it is adding to a pool.
    pub(crate) fn mana_origin(&self, object: ObjectId) -> ManaOrigin {
        ManaOrigin {
            object,
            definition: self
                .observed_source_definition(object)
                .unwrap_or(crate::state::card::CardDefId::ANONYMOUS),
        }
    }

    pub(crate) fn produce_mana(
        &mut self,
        player: PlayerId,
        cost: &ManaCost,
    ) -> Result<(), AgentError> {
        for tap in self.automatic_taps(player, cost)? {
            self.perform_automatic_tap(player, tap)?;
        }
        Ok(())
    }

    /// The exact production prefix shared by execution and inspection.
    fn automatic_taps(
        &self,
        player: PlayerId,
        cost: &ManaCost,
    ) -> Result<Vec<AutomaticTap>, AgentError> {
        let model = PaymentModel::current(self, player, None);
        let model = model.exact_tap_model().unwrap_or(model);
        let pool = self.state.players[player.0].mana_pool.mana();
        let life = self.payment_life_owed(player);
        // CR 601.2g–h, 602.2b. With no other obligation and no
        // coupled effects, a funded pool spends before any fixed tap.
        // There is no source choice for the autotapper to improve.
        if model.coupled.is_none() && life.amount == 0 && pool.can_pay(cost) {
            let path = [PaymentStep::Spend];
            debug_assert_eq!(
                model
                    .problem(pool, &Obligation::mana_and_life(cost, life))
                    .with_policy(SourcePolicy::FixedOnly)
                    .projected_plan()
                    .as_deref(),
                Some(path.as_slice())
            );
            #[cfg(feature = "benchmark")]
            crate::benchmark_payments::record_witness(&path);
            return Ok(Vec::new());
        }
        model
            .problem(pool, &Obligation::mana_and_life(cost, life))
            .with_policy(SourcePolicy::FixedOnly)
            .choose_auto_taps(self, player, cost)
    }

    /// If fixed sources cannot fund a payment, let the existing witness
    /// select colors from simple tap abilities. Costs such as sacrificing a
    /// Treasure and non-mana instructions still require an explicit activation.
    fn automatic_choice_taps(
        &self,
        player: PlayerId,
        cost: &ManaCost,
        model: &PaymentModel<'_>,
    ) -> Option<Vec<AutomaticTap>> {
        let pool = self.pooled_mana(player);
        let path = self.with_choice_tap_model(player, cost, model, |model, owed| {
            model
                .problem(&pool, &owed)
                .with_policy(SourcePolicy::ManaOnly)
                .witness()
        })??;
        let mut positions = None;
        let mut taps = Vec::new();
        let mut steps = path.into_iter();
        while let Some(step) = steps.next() {
            let permanent = match step {
                PaymentStep::Fixed(source) | PaymentStep::Activate(source, _) => source,
                PaymentStep::Spend => break,
                _ => unreachable!("automatic witness contains only tap abilities"),
            };
            let positions = positions.get_or_insert_with(|| {
                model
                    .sources
                    .iter()
                    .enumerate()
                    .map(|(i, source)| (source.permanent, i))
                    .collect::<FastHashMap<_, _>>()
            });
            let index = positions[&permanent];
            let source = &model.sources[index];
            let activation = match step {
                PaymentStep::Activate(_, ability) => {
                    let (Some(PaymentStep::Spend), Some(PaymentStep::Output(mode))) =
                        (steps.next(), steps.next())
                    else {
                        unreachable!("simple tap witness")
                    };
                    let activation = source
                        .abilities
                        .iter()
                        .find(|a| a.kind == ManaActivationKind::Activated(ability))?;
                    Some((ability, activation.outputs[mode].clone()))
                }
                _ => None,
            };
            taps.push((
                index,
                AutomaticTap {
                    permanent,
                    activation,
                },
            ));
        }

        // A search witness may tap a basic or restricted source before finding
        // the dual needed for a colored pip. Prune its concrete outputs in
        // preference order, retaining the witness's execution order.
        fn tap_output<'a>(
            sources: &'a [ManaSource],
            index: usize,
            tap: &'a AutomaticTap,
        ) -> &'a Mana {
            tap.activation
                .as_ref()
                .map(|(_, mana)| mana)
                .unwrap_or_else(|| sources[index].fixed.as_ref().unwrap())
        }
        let mut produced = pool;
        for (index, tap) in &taps {
            produced.add(tap_output(&model.sources, *index, tap));
        }
        let owed = u16::from(cost.mana_value);
        if produced.total() > owed {
            let tail = self.saved_obligations(player);
            let reluctance = self.source_reluctance(model);
            let mut order: Vec<_> = (0..taps.len()).collect();
            order.sort_unstable_by(|&a, &b| {
                let oa = tap_output(&model.sources, taps[a].0, &taps[a].1);
                let ob = tap_output(&model.sources, taps[b].0, &taps[b].1);
                reluctance[taps[b].0]
                    .cmp(&reluctance[taps[a].0])
                    .then_with(|| autotapper::cmp_mana_output(ob, oa))
                    .then_with(|| b.cmp(&a))
            });
            let mut keep = vec![true; taps.len()];
            for i in order {
                if produced.total() <= owed {
                    break;
                }
                let mana = tap_output(&model.sources, taps[i].0, &taps[i].1);
                let surplus = if tail.is_empty() {
                    model.is_surplus(&produced, mana, cost, &[])
                } else {
                    model
                        .tapped(
                            taps.iter()
                                .enumerate()
                                .filter(|(j, _)| *j != i && keep[*j])
                                .map(|(_, (index, _))| *index),
                        )
                        .is_surplus(&produced, mana, cost, &tail)
                };
                if surplus {
                    keep[i] = false;
                    produced.spend(mana);
                }
            }
            let mut keep = keep.into_iter();
            taps.retain(|_| keep.next().unwrap());
        }
        Some(taps.into_iter().map(|(_, tap)| tap).collect())
    }

    /// Price or plan using only activations suitable for automatic execution.
    fn with_choice_tap_model<T>(
        &self,
        player: PlayerId,
        cost: &ManaCost,
        model: &PaymentModel,
        query: impl FnOnce(&PaymentModel<'_>, Vec<Obligation>) -> T,
    ) -> Option<T> {
        let mut has_automatic = false;
        let mut has_manual = false;
        for ability in model.sources.iter().flat_map(|s| &s.abilities) {
            if ability.automatic {
                has_automatic = true;
            } else {
                has_manual = true;
            }
        }
        if !has_automatic {
            return None;
        }
        let mut obligations = vec![Obligation::mana(cost.clone())];
        obligations.extend(self.saved_obligations(player));
        if !has_manual {
            return Some(query(model, obligations));
        }
        let mut choice_model = model.clone();
        for source in Arc::make_mut(&mut choice_model.sources) {
            source.abilities.retain(|activation| activation.automatic);
        }
        Some(query(&choice_model, obligations))
    }

    /// Costs of the callers suspended behind the payment now being made.
    fn saved_obligations(&self, player: PlayerId) -> Vec<Obligation> {
        let Some(caller) = &self.state.suspended_decision else {
            // The colored, convoke and waterbend obligations can all belong
            // to this one announced cost. Paying it with mana replaces them all.
            return Obligation::life(self.payment_life_owed(player))
                .into_iter()
                .collect();
        };
        let mut obligations = self.payment_obligations(player);
        if let Decision::Payment(payment) = &caller.decision {
            if payment.can_decline() {
                // The caller is testing payment of this optional mana cost.
                obligations.extend(Obligation::life(payment.tail_life_cost()));
                return obligations;
            }
        }
        obligations.into_iter().skip(1).collect()
    }

    /// How reluctantly the smart payer taps each of `model`'s sources, read
    /// from the layered view. A land with just a plain mana tap, such as
    /// intrinsic mana from a land type, keeps its basic or nonbasic tier.
    fn source_reluctance(&self, model: &PaymentModel) -> Vec<autotapper::Reluctance> {
        use autotapper::Reluctance;
        self.with_layer_board(|board| {
            model
                .sources
                .iter()
                .filter_map(|source| {
                    let view = board.get(source.permanent)?;
                    Some(if view.is_creature() {
                        Reluctance::Creature
                    } else if !view.is_land() {
                        Reluctance::Permanent
                    } else {
                        let is_basic = self.state[source.object]
                            .supertypes
                            .iter()
                            .any(|supertype| supertype.eq_ignore_ascii_case("basic"));
                        Reluctance::for_land(
                            is_basic,
                            !view.mana_abilities.is_empty(),
                            view.activated_abilities
                                .iter()
                                .filter(|ability| ability.zone == ActivationZone::Battlefield)
                                .map(|ability| &ability.ability),
                        )
                    })
                })
                .collect()
        })
    }

    /// Bounded mana-cost options for automatic source preference. Hand costs
    /// are deduplicated; this is not a count of playable cards. Each other
    /// castable card in the payer's hand at its cost with default cast
    /// choices, less one copy of the spell being paid for, which is still in
    /// hand at this boundary. Then each non-mana battlefield ability of a
    /// permanent the payer controls with a positive mana cost as charged now.
    ///
    /// An ability is listed when its source's activations are not prohibited,
    /// its use limit is not spent, its turn restriction and life cost hold
    /// and, for a {T} cost, its source can tap; `tapping` then names that
    /// source, which neither pays for the ability nor survives a payment
    /// that taps it. Timing within the turn, targets and the other costs
    /// (sacrifice, counted taps, crew, discard, waterbend taps) are not
    /// checked, as for hand cards. Single-use abilities matching the paid
    /// cost are excluded by cost equality, not activation identity; this
    /// can also exclude another source with the same cost.
    fn payment_followups(
        &self,
        player: PlayerId,
        cost: &ManaCost,
        model: &PaymentModel,
    ) -> autotapper::PaymentProbe {
        let mut paying = match &cost.purpose {
            SpendingContext::Cast { spell, .. } => Some(spell.clone()),
            _ => None,
        };
        let mut probe = autotapper::PaymentProbe::default();
        let mut instant = Vec::new();
        for card in self.state.zone_cards(ZoneType::Hand, player) {
            let object_id = self.state.object_of(card);
            let object = &self.state[object_id];
            if !object.types.is_castable() {
                continue;
            }
            if paying.as_ref() == Some(&SpellSnapshot(object.copiable_definition())) {
                paying = None;
                continue;
            }
            let cast = &Default::default();
            let Some(cost) = self.unpriced_spell_cost(player, object_id, cast) else {
                continue;
            };
            let followup = if cost.monocolored_hybrid().is_empty()
                && !self.price_depends_on_hybrid_colors(player, object_id, cast, &cost)
            {
                self.price_spell_cost(player, object_id, cast, None, cost)
            } else if let Some(cost) = self.payable_spell_cost(player, object_id, cast, None) {
                cost
            } else {
                continue;
            };
            if followup.mana_value == 0 {
                continue;
            }
            let timing = self.has_instant_timing(player, object_id, cast);
            match probe.followups.iter().position(|known| *known == followup) {
                Some(index) => instant[index] |= timing,
                None => {
                    probe.followups.push(followup);
                    instant.push(timing);
                }
            }
        }
        probe.followups.truncate(autotapper::FOLLOWUPS);
        probe.instant = instant
            .iter()
            .take(autotapper::FOLLOWUPS)
            .enumerate()
            .fold(0, |set, (i, timing)| set | u64::from(*timing) << i);
        probe.hand = match probe.followups.len() {
            autotapper::FOLLOWUPS => u64::MAX,
            cards => (1 << cards) - 1,
        };
        probe.tapping = vec![None; probe.followups.len()];
        // One board for every view; a permanent with no activated
        // ability (a basic land's mana ability is not one) costs nothing more.
        let board = self.layer_board();
        if self.split_second_on_stack()
            || self.activation_lock(player, Some(&board)) != super::effects::ActivationLock::None
        {
            return probe;
        }
        let barred = self.has_activation_bars(&board, player);
        for (index, source) in model.sources.iter().enumerate() {
            let Some(raw) = board.get(source.permanent) else {
                continue;
            };
            if raw.activated_abilities.is_empty() {
                continue;
            }
            let Some(permanent) = self.state.permanents[source.permanent].as_ref() else {
                continue;
            };
            if self.source_activation_lock_on(&board, permanent.object)
                != super::effects::ActivationLock::None
                || (barred && self.activation_barred_for(&board, player, source.permanent))
            {
                continue;
            }
            let view = self.finalized_view(&board, permanent.controller, source.permanent, raw);
            let can_tap = !permanent.tapped
                && (!permanent.without_continuous_control
                    || !self.summoning_sick_for_activation(&board, source.permanent, &view));
            for ability in view.activated_abilities.iter() {
                if probe.followups.len() == autotapper::FOLLOWUPS {
                    return probe;
                }
                let single_use = ability.taps_source()
                    || ability.sacrifices_source()
                    || ability.is_use_limited();
                if ability.zone != ActivationZone::Battlefield
                    || ability.mana_cost.mana_value == 0
                    || !ability.mana_cost.monocolored_hybrid().is_empty()
                    || ability.pays_inline()
                    || self.activation_used(permanent, ability, self.activation_limits(player))
                    || self
                        .check_activation_terms(player, permanent.object, ability)
                        .is_err()
                    || (ability.taps_source() && !can_tap)
                    || (single_use && ability.mana_cost == *cost)
                {
                    continue;
                }
                let tapping = ability.taps_source().then_some(index);
                let known = probe
                    .followups
                    .iter()
                    .zip(&probe.tapping)
                    .skip(probe.hand.count_ones() as usize)
                    .any(|(known, tap)| *known == ability.mana_cost && *tap == tapping);
                if !known {
                    probe.followups.push(ability.mana_cost.clone());
                    probe.tapping.push(tapping);
                }
            }
        }
        probe
    }

    pub(crate) fn mana_spend_origin(
        &self,
        player: PlayerId,
        choice: &ManaSpendChoice,
    ) -> Option<ManaOrigin> {
        self.state.players[player.0]
            .mana_pool
            .unit_origin(choice.pool_index?)
    }

    /// Commit precisely the selected unit, retaining its expiry and origin.
    fn spend_mana_unit(
        &mut self,
        player: PlayerId,
        choice: &ManaSpendChoice,
        cost: &ManaCost,
    ) -> Vec<SpentMana> {
        let unit = &choice.unit;
        let combat_unit = unit
            .classes()
            .first()
            .is_some_and(|(class, _)| class.expiry == ManaExpiry::EndOfCombat);
        let pool = self.state.mana_pool_mut(player);
        let spent = match choice.pool_index {
            Some(index) => vec![pool.spend_at(index, &cost.purpose)],
            None => pool.spend(unit, &cost.purpose),
        };
        if !combat_unit {
            let remaining_non_combat = pool.total() - pool.expiry_total(ManaExpiry::EndOfCombat);
            if let Some(capture) = self.mana_capture(player) {
                capture.remove(unit.total(), remaining_non_combat, false);
            }
        }
        spent
    }

    /// Feasible unit selections preserve every saved caller, including the
    /// output of an in-progress filter before the outer cast's remaining cost.
    pub(crate) fn mana_spend_choices(
        &self,
        player: PlayerId,
        cost: &ManaCost,
    ) -> Vec<ManaSpendChoice> {
        let pool = self.pooled_mana(player);
        let obligations = self.payment_obligations(player);
        let tail = obligations.get(1..).unwrap_or(&[]);
        let model = (!tail.is_empty()).then(|| PaymentModel::current(self, player, None));
        let spending_upfront = matches!(
            self.state.suspended_decision.as_ref().map(|s| &s.decision),
            Some(Decision::ManaSpend { completion, .. }) if matches!(completion.as_ref(), SpendCompletion::Upfront(_))
        );
        // When every usable unit is needed, only the first feasible ordering
        // matters: all orders leave the same receipt and remaining pool.
        let limit = if pool.usable_total(cost) == u16::from(cost.mana_value) {
            1
        } else {
            usize::MAX
        };
        let source_pool = (limit != 1 && self.history_reads().reads(HistoryMask::MANA_SOURCES))
            .then_some(&self.state.players[player.0].mana_pool);
        let choices = pool
            .spending_choices(cost)
            .into_iter()
            .filter(|choice| {
                let mut remaining = pool.clone();
                remaining.spend(&choice.unit);
                if !remaining.can_pay(&choice.remaining) {
                    return false;
                }
                let Some(model) = &model else {
                    return true;
                };
                if model.coupled.is_some() && self.state.suspended_decision.is_some() {
                    let mut owed = self.payment_obligations_for(player, model);
                    if !spending_upfront {
                        owed.remove(0);
                    }
                    return model
                        .problem(&pool, &owed)
                        .witness_after(PaymentCandidate::Spend(choice.clone()))
                        .is_some();
                }
                let mut obligations = vec![Obligation::mana(choice.remaining.clone())];
                obligations.extend_from_slice(tail);
                model.problem(&remaining, &obligations).can_finish_spend()
            })
            .take(limit)
            .collect::<Vec<_>>();
        let Some(source_pool) = source_pool else {
            return choices;
        };
        let retain_producers = LazyCell::new(|| self.mana_sources_in_use());
        let mut expanded = Vec::with_capacity(choices.len());
        for choice in choices {
            let mut representatives: Vec<(_, Option<ManaOrigin>)> = Vec::new();
            for (index, origin) in source_pool.matching_runs(&choice.unit) {
                if !representatives
                    .iter()
                    .any(|&(_, prior)| match (origin, prior) {
                        (Some(origin), Some(prior)) => {
                            self.same_mana_producer(origin, prior)
                                || (!*retain_producers
                                    && self.same_mana_source_reads(origin.object, prior.object))
                        }
                        _ => origin == prior,
                    })
                {
                    representatives.push((index, origin));
                }
            }
            if representatives.len() <= 1 {
                expanded.push(choice);
            } else {
                expanded.extend(
                    representatives
                        .into_iter()
                        .map(|(index, _)| ManaSpendChoice {
                            pool_index: Some(index),
                            ..choice.clone()
                        }),
                );
            }
        }
        expanded
    }

    pub(crate) fn begin_mana_spend(
        &mut self,
        player: PlayerId,
        cost: ManaCost,
        completion: SpendCompletion,
        frame: impl Into<super::decision::Execution>,
    ) -> Result<(), AgentError> {
        self.suspend_resolution(
            frame.into(),
            Decision::ManaSpend {
                player,
                cost,
                spent: PaymentReceipt::default(),
                completion: Box::new(completion),
            },
        );
        self.advance_mana_spend(None)
    }

    pub(crate) fn advance_mana_spend(
        &mut self,
        mut selected: Option<usize>,
    ) -> Result<(), AgentError> {
        loop {
            let Some(suspended) = self.state.suspended_decision.as_ref() else {
                return Ok(());
            };
            let Decision::ManaSpend {
                player,
                cost,
                completion,
                ..
            } = &suspended.decision
            else {
                return Ok(());
            };
            let player = *player;
            let cost = cost.clone();
            if cost.mana_value > 0 {
                let choices = self.mana_spend_choices(player, &cost);
                let index = match selected.take() {
                    Some(index) => index,
                    None if choices.len() == 1 => 0,
                    None if !choices.is_empty() => return Ok(()),
                    None => return Err(AgentError("no feasible mana spending choice".into())),
                };
                let choice = choices
                    .get(index)
                    .ok_or_else(|| AgentError("illegal mana spending choice".into()))?;
                let count_paid = !matches!(**completion, SpendCompletion::Upfront(_));
                let receipt = self.spend_mana_unit(player, &choice, &cost);
                if count_paid {
                    if let Some(exposure) = self.exposure_mut() {
                        exposure.paid(player, u64::from(choice.unit.total()));
                    }
                }
                let suspended = self.state.suspended_decision_mut().as_mut().unwrap();
                let Decision::ManaSpend { cost, spent, .. } = &mut suspended.decision else {
                    unreachable!()
                };
                *cost = choice.remaining.clone();
                spent.record_mana(receipt);
                continue;
            }
            let suspended = self.state.suspended_decision_mut().take().unwrap();
            let Decision::ManaSpend {
                spent, completion, ..
            } = suspended.decision
            else {
                unreachable!()
            };
            match *completion {
                SpendCompletion::Announced(mut payment) => {
                    payment.receipt.record_mana(spent.mana().iter().cloned());
                    // Read before the drop: waterbending is the `Mana` help.
                    if payment.waterbends() {
                        self.record_bending(player, crate::flow::turn::Bending::Water);
                    }
                    payment
                        .owed
                        .retain(|component| !matches!(component, CostComponent::Mana { .. }));
                    self.advance_payment(player, payment)?;
                }
                SpendCompletion::Upfront(decision) => {
                    self.finish_mana_fee(SuspendedResolution {
                        execution: suspended.execution,
                        decision: *decision,
                    })?;
                }
                SpendCompletion::Resolution(mut payment) => {
                    payment.receipt.record_mana(spent.mana().iter().cloned());
                    self.advance_resolution_payment(payment, suspended.execution)?;
                }
                SpendCompletion::Plot(card) => self.complete_plot(card),
                SpendCompletion::Foretell(card) => self.complete_foretell(player, card),
                SpendCompletion::Suspend(card) => self.complete_suspend(card),
            }
            return Ok(());
        }
    }

    pub(super) fn fixed_tap(&self, permanent: PermanentId) -> Option<FixedTap> {
        fixed_output(
            &self.layer_view(permanent),
            &self.characteristics(permanent),
        )
    }

    /// The mana `player` could produce now by tapping each untapped
    /// permanent's mana abilities once, read from the layered board.
    pub fn producible_mana(&self, player: PlayerId) -> Mana {
        let mut total = Mana::default();
        let board = self.layer_board();
        let triggers: Vec<_> = self.mana_triggers(&board).collect();
        let multipliers: Vec<_> = self.tap_multipliers(player, &board).collect();
        let barred = self.has_activation_bars(&board, player);
        for permanent_id in self.iter_battlefield_permanents(player) {
            let Some(raw) = board.get(permanent_id) else {
                continue;
            };
            let view = self.finalized_view(&board, player, permanent_id, raw);
            let Some(tap) = fixed_output(raw, &view) else {
                continue;
            };
            if !self.permanent_can_pay_tap_cost(permanent_id)
                || self.activations_prohibited_on(&board, permanent_id)
                || (barred && self.activation_barred_for(&board, player, permanent_id))
            {
                continue;
            }
            let multiplier =
                self.matching_tap_multiplier(permanent_id, &board, multipliers.iter().copied());
            let bonuses = self.tap_bonuses(&triggers, player, permanent_id, raw);
            if let (Some(mana), _) = Self::fixed_tap_payment(tap.mana, multiplier, &bonuses) {
                total.add(&mana);
            }
        }
        total
    }

    /// CR 106.4 — pools empty as each step/phase ends, applying a single
    /// per-unit disposition (`Drop | Keep | Recolor(Color)`) across classes
    /// whose expiry ends here while leaving later-expiring classes intact.
    pub(crate) fn clear_mana_pools(&mut self, step: StepKind) {
        let combat_expires = matches!(step, StepKind::EndOfCombat | StepKind::Cleanup);
        let expires = |expiry: ManaExpiry| match expiry {
            ManaExpiry::Step => true,
            ManaExpiry::EndOfCombat => combat_expires,
            ManaExpiry::EndOfTurn => step == StepKind::Cleanup,
        };
        for player in [PlayerId(0), PlayerId(1)] {
            if self.state.players[player.0].mana_pool.total() == 0 {
                continue;
            }
            let becomes_red = self.unspent_mana_becomes_red(player);
            let keeps_red = !becomes_red && self.keeps_unspent_mana(player, Color::Red);
            let summary = self
                .state
                .mana_pool_mut(player)
                .empty_expiring(expires, |color| {
                    if becomes_red {
                        EmptyDisposition::Recolor(Color::Red)
                    } else if keeps_red && color == Color::Red {
                        EmptyDisposition::Keep
                    } else {
                        EmptyDisposition::Drop
                    }
                });
            if let Some(capture) = self.mana_capture(player) {
                if summary.regular_expired > 0 {
                    capture.remove(summary.regular_lost, summary.remaining_non_combat, true);
                }
                capture.combat_expired += u64::from(summary.combat_lost);
            }
        }
    }

    /// Whether `player` controls a permanent or emblem replacing mana loss (CR 614.1a).
    fn unspent_mana_becomes_red(&self, player: PlayerId) -> bool {
        self.functioning_replacements(Some(player))
            .any(|(_, _, _, effect)| matches!(effect, ReplacementEffect::UnspentManaBecomesRed))
    }
}

/// A triggered mana ability on the battlefield and its controller, the
/// "you" its `who` is relative to.
struct ManaTrigger<'a> {
    source: ObjectId,
    controller: PlayerId,
    who: crate::state::ability::Actor,
    /// The permanent this trigger is attached to, when only its taps trigger it.
    only_for: Option<ObjectId>,
    predicate: &'a CardPredicate,
    output: Cow<'a, TriggeredManaOutput>,
    printed_index: Option<usize>,
}

/// Each distinct total the triggered mana abilities `bonuses` can add after a
/// production of `produced`: one per combination of their alternatives.
fn bonus_alternatives(
    produced: &Mana,
    bonuses: impl IntoIterator<Item = impl Borrow<TriggeredManaOutput>>,
) -> Vec<Mana> {
    let mut totals = vec![Mana::default()];
    for bonus in bonuses {
        let alternatives = bonus.borrow().alternatives(produced);
        match alternatives.as_slice() {
            [] => continue,
            [extra] => {
                for total in &mut totals {
                    total.add(extra);
                }
                // Saturation can collapse distinct choices. Keep their first witnesses.
                deduplicate_mana(&mut totals);
                continue;
            }
            _ => {}
        }
        let mut next = Vec::new();
        for total in &totals {
            for alternative in &alternatives {
                let mut sum = total.clone();
                sum.add(alternative);
                if !next.contains(&sum) {
                    next.push(sum);
                }
            }
        }
        totals = next;
    }
    totals
}

fn fixed_output(raw: &Characteristics, finalized: &Characteristics) -> Option<FixedTap> {
    // Finalization snapshots dynamic outputs. Only use it to rule out taxed taps.
    let tap = fixed_tap(
        &raw.mana_abilities,
        raw.activated_abilities.iter().map(|a| &a.ability),
    )?;
    if !std::ptr::eq(raw, finalized) {
        match tap.activation {
            Some(index) => {
                finalized.activated_abilities[index].plain_mana_tap()?;
            }
            None if finalized.mana_abilities.is_empty() => return None,
            None => {}
        }
    }
    Some(tap)
}

/// Whether untapped automatic taps produce at most `limit` total units and no
/// source has two outputs with different spend effects.
fn automatic_units_within(sources: &[ManaSource], limit: u16) -> bool {
    let mut total = 0_u16;
    for source in sources.iter().filter(|s| s.untapped) {
        let mut source_units = 0_u16;
        let mut first_output: Option<&Mana> = None;
        for output in source.fixed.iter().chain(
            source
                .abilities
                .iter()
                .filter(|a| a.automatic)
                .flat_map(|a| a.outputs.iter()),
        ) {
            source_units = source_units.max(output.total());
            if let Some(first) = first_output {
                if !same_spend_effects(first, output) {
                    return false;
                }
            } else {
                first_output = Some(output);
            }
        }
        total = total.saturating_add(source_units);
        if total > limit {
            return false;
        }
    }
    true
}

/// Remaining `[W, U, B, R, G, C, generic]` pips after spending every unit of
/// `pool` against a non-hybrid `cost` (`pool.spendable_units(cost) == pool.total()`).
fn remaining_pips(pool: &Mana, cost: &ManaCost) -> Option<[u8; 7]> {
    if !cost.hybrid.is_empty()
        || cost.has_phyrexian()
        || cost.any_mana != 0
        || pool.has_nongeneric_mana()
    {
        return None;
    }
    let avail = pool.usable_colors(&cost.purpose);
    let mut rest = cost.cost;
    let mut excess: u8 = 0;
    for (have, required) in avail.into_iter().zip(rest[..6].iter_mut()) {
        let used = have.min(*required);
        *required -= used;
        excess = excess.saturating_add(have - used);
    }
    rest[Color::Generic as usize] = rest[Color::Generic as usize].checked_sub(excess)?;
    Some(rest)
}

/// A fully consumed output leaves only applicable riders on its receipt.
fn same_spend_effects(a: &Mana, b: &Mana) -> bool {
    fn effects(mana: &Mana) -> impl Iterator<Item = (&crate::state::mana::SpendEffect, u16)> {
        mana.classes().iter().filter_map(|(class, amounts)| {
            Some((
                class.effect.as_ref()?,
                amounts.iter().copied().map(u16::from).sum(),
            ))
        })
    }
    effects(a).eq(effects(b))
}

/// Fixed sources derive their output from their characteristics. A simple
/// choice-output activation carries its ability index and the chosen mana.
struct AutomaticTap {
    permanent: PermanentId,
    activation: Option<(usize, Mana)>,
}

fn automatic_bonus_choice() -> AgentError {
    AgentError("automatic mana prefix encountered a bonus choice".into())
}

impl AutomaticTap {
    fn fixed(permanent: PermanentId) -> Self {
        Self {
            permanent,
            activation: None,
        }
    }
}

pub(super) fn scale_mana_choices(choices: &mut [Mana], factor: u8) {
    if factor != 1 {
        for choice in choices {
            choice.scale(factor);
        }
    }
}

fn deduplicate_mana(outputs: &mut Vec<Mana>) {
    // Keep ordinary color choices allocation-free. Wide splits need constant-time
    // lookup, but the first payment witness still depends on vector order.
    if outputs.len() > 16 {
        let mut seen = FastHashSet::with_capacity_and_hasher(outputs.len(), Default::default());
        outputs.retain(|output| seen.insert(output.clone()));
        return;
    }

    let mut index = 0;
    while index < outputs.len() {
        if outputs[..index].contains(&outputs[index]) {
            outputs.remove(index);
        } else {
            index += 1;
        }
    }
}

/// Each distinct pool addition of a mana ability with `outputs` followed by
/// the triggered mana abilities it triggers. The planner reads these as one
/// output choice; play resolves the bonuses' own choices afterward.
fn production_alternatives(mut outputs: Vec<Mana>, bonuses: &[TriggeredManaOutput]) -> Vec<Mana> {
    if bonuses.is_empty() {
        // Keep the owned modes and their class metadata. Deduplicate in place,
        // preserving the first occurrence and therefore the first witness.
        deduplicate_mana(&mut outputs);
        return outputs;
    }
    let mut totals = Vec::new();
    for mut output in outputs {
        let mut alternatives = bonus_alternatives(&output, bonuses);
        // A deterministic bonus needs no copy of the original production.
        if alternatives.len() == 1 {
            output.add(&alternatives.pop().unwrap());
            if !totals.contains(&output) {
                totals.push(output);
            }
        } else {
            for bonus in alternatives {
                let mut sum = output.clone();
                sum.add(&bonus);
                if !totals.contains(&sum) {
                    totals.push(sum);
                }
            }
        }
    }
    totals
}

/// `cost` as obligations: the rest paid with mana, then `keyword` of its
/// generic that the taps convoke or improvise names may pay, then
/// `waterbend` that any artifact's or creature's tap may pay. Every
/// keyword tapper may also waterbend, so a tap pays the waterbend part only
/// when nothing else could.
fn tap_obligations(cost: &ManaCost, keyword: u8, waterbend: u8, convoke: bool) -> Vec<Obligation> {
    let generic = |amount: u8| {
        let mut generic = ManaCost {
            purpose: cost.purpose.clone(),
            ..ManaCost::default()
        };
        generic.set_generic(amount);
        generic
    };
    let taps = if convoke && !Taps::Convoke.convoke_pips(cost).is_empty() {
        Taps::Convoke
    } else {
        Taps::None
    };
    let mut obligations = vec![Obligation::Pay {
        cost: cost.reduced_generic(keyword + waterbend),
        taps,
    }];
    for (amount, taps) in [(keyword, Taps::Keyword), (waterbend, Taps::Any)] {
        if amount > 0 {
            obligations.push(Obligation::Pay {
                cost: generic(amount),
                taps,
            });
        }
    }
    obligations
}

#[cfg(test)]
mod tests;
