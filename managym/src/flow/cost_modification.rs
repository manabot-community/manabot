//! Price spells, activated abilities and special actions (CR 601.2f, 602.2b, 606.5, 116.2).

use super::{
    game::{ActivationSource, CastChoices, Game},
    layers::matches_view,
    statics::{Asker, LayerBoard},
};
use crate::state::{
    ability::{clause_requirements, EffectValue, PaymentCost, TargetRequirement},
    card::{ActivatedAbilityDefinition, PrintedCharacteristics, SpellProfile, StaticAbility},
    cost_modification::{
        CastOrigin, CostChange, CostModification, CostSubject, CostTarget, ManaAmount,
    },
    effect::{ContinuousEffect, Modification, PlayerEffectRecord, SpellCostRecord},
    game_object::{ObjectId, PermanentId, PlayerId, Target, Timestamp},
    mana::{ManaCost, ManaSpending},
    permanent::CounterKind,
    predicate::CardPredicate,
    zone::ZoneType,
};
use smallvec::SmallVec;
use std::{borrow::Cow, cell::LazyCell, sync::Arc};

/// One immutable priority enumeration. Only plain type tests on cards in
/// your graveyard are independent of the permanent being turned face up.
#[derive(Default)]
pub(super) struct DisguiseCounts(Option<(PlayerId, CardPredicate, i32)>);

impl DisguiseCounts {
    fn read(
        &mut self,
        player: PlayerId,
        value: &EffectValue,
        evaluate: impl FnOnce() -> i32,
    ) -> i32 {
        use crate::state::ability::{EachSelector, ObjectClause, ObjectSelector};
        let EffectValue::Objects { of, in_zone: None } = value else {
            return evaluate();
        };
        let ObjectSelector::Each(each) = of.as_ref() else {
            return evaluate();
        };
        let EachSelector {
            clause,
            controller: None,
            except: None,
            max_mana_value: None,
            exact_mana_value: None,
            max_toughness: None,
            min_power: None,
            same_name_as_target: false,
        } = each.as_ref()
        else {
            return evaluate();
        };
        let predicate = &clause.predicate;
        // ChosenCardType also reads only the types domain, but its leaf
        // consults the choice recorded on this particular source.
        if !predicate.only_card_types()
            || !predicate.leaves().is_empty()
            || **clause != ObjectClause::graveyard_card_you_own(predicate.clone())
        {
            return evaluate();
        }
        if let Some((owner, prior, count)) = &self.0 {
            if *owner == player && prior == predicate {
                return *count;
            }
        }
        let count = evaluate();
        self.0 = Some((player, predicate.clone(), count));
        count
    }
}

/// A functioning battlefield or command-zone modifier, indexed by the payer.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct CostModifierSource {
    pub object: ObjectId,
    pub controller: PlayerId,
    pub modifier: Arc<CostModification>,
}

/// All doors a player can unlock share that player’s modifiers.
/// Combine unfloored, fixed generic reductions (CR 118.7b, 601.2f).
#[derive(Clone, Debug, PartialEq)]
pub(super) enum UnlockCosts {
    GenericReduction(u8),
    Modifiers(Vec<CostModifierSource>),
}

impl Default for UnlockCosts {
    fn default() -> Self {
        Self::GenericReduction(0)
    }
}

impl UnlockCosts {
    pub(super) fn from_sources(sources: Vec<CostModifierSource>) -> Self {
        let total = sources
            .iter()
            .try_fold(0u8, |sum, source| match source.modifier.as_ref() {
                CostModification {
                    change:
                        CostChange::Reduce {
                            amount: ManaAmount::Generic(EffectValue::Fixed(value)),
                            minimum_mana: 0,
                        },
                    condition: None,
                    target: None,
                    ..
                } => Some(sum.saturating_add(generic_amount(*value))),
                _ => None,
            });
        match total {
            Some(amount) => Self::GenericReduction(amount),
            None => Self::Modifiers(sources),
        }
    }

    pub(super) fn price(&self, game: &Game, cost: ManaCost) -> ManaCost {
        match self {
            Self::GenericReduction(0) => cost,
            Self::GenericReduction(amount) => {
                cost.reduced_by(&ManaCost::default().with_generic(*amount))
            }
            Self::Modifiers(sources) => game.price_special_action(cost, sources),
        }
    }
}

fn price_requirements<'a>(
    face: &'a PrintedCharacteristics,
    cast: &CastChoices,
) -> Cow<'a, [TargetRequirement]> {
    clause_requirements(super::spell_program::candidate_clauses(
        face,
        &[],
        &cast.announced_costs,
    ))
}

fn cost_modification(ability: &StaticAbility) -> Option<&CostModification> {
    match ability {
        StaticAbility::CostModification(modifier) => Some(modifier),
        _ => None,
    }
}

pub(super) fn generic_amount(value: i32) -> u8 {
    value.clamp(0, i32::from(u8::MAX)) as u8
}

fn mana_amount(amount: &ManaAmount, value: impl FnOnce(&EffectValue) -> i32) -> ManaCost {
    match amount {
        ManaAmount::Generic(amount) => {
            ManaCost::default().with_generic(generic_amount(value(amount)))
        }
        ManaAmount::Mana(amount) => amount.clone(),
        ManaAmount::Repeated { mana, count } => repeat_mana(mana, value(count)),
    }
}

fn repeat_mana(mana: &ManaCost, times: i32) -> ManaCost {
    (0..times.clamp(0, i32::from(u8::MAX))).fold(ManaCost::default(), |sum, _| sum.plus(mana))
}

fn increase_spell_cost(
    cost: ManaCost,
    modifier: &CostModification,
    applies: impl FnOnce() -> bool,
    value: impl FnOnce(&EffectValue) -> i32,
) -> ManaCost {
    match &modifier.change {
        CostChange::Increase(amount) if applies() => cost.plus(&mana_amount(amount, value)),
        _ => cost,
    }
}

fn mana_reduction(
    change: &CostChange,
    value: impl FnOnce(&EffectValue) -> i32,
) -> Option<(ManaCost, u8)> {
    match change {
        CostChange::Reduce {
            amount,
            minimum_mana,
        } => Some((mana_amount(amount, value), *minimum_mana)),
        _ => None,
    }
}

/// A static activation price change: increases apply before reductions
/// (CR 601.2f).
enum ActivationPrice {
    Increase(ManaCost),
    Reduce(ManaCost, u8),
}

fn activation_price(
    change: &CostChange,
    value: impl FnOnce(&EffectValue) -> i32,
) -> Option<ActivationPrice> {
    match change {
        CostChange::Increase(amount) => Some(ActivationPrice::Increase(mana_amount(amount, value))),
        _ => {
            mana_reduction(change, value).map(|(cost, floor)| ActivationPrice::Reduce(cost, floor))
        }
    }
}

fn apply_activation_prices(
    mut cost: ManaCost,
    prices: impl IntoIterator<Item = ActivationPrice>,
) -> ManaCost {
    // CR 601.2f: apply all increases before the first reduction.
    let mut reductions = SmallVec::<[(ManaCost, u8); 4]>::new();
    for price in prices {
        match price {
            ActivationPrice::Increase(amount) => cost = cost.plus(&amount),
            ActivationPrice::Reduce(amount, floor) => reductions.push((amount, floor)),
        }
    }
    // CR 601.2f: the player picks the order, so take the best: floored
    // reductions first (each stops at its floor), unfloored ones last.
    reductions.sort_by_key(|(_, floor)| std::cmp::Reverse(*floor));
    reductions.into_iter().fold(cost, apply_mana_reduction)
}

/// Each floor limits only the reduction that supplied it.
fn apply_mana_reduction(cost: ManaCost, (reduction, minimum_mana): (ManaCost, u8)) -> ManaCost {
    if minimum_mana == 0 {
        cost.reduced_by(&reduction)
    } else {
        // The reductions with a floor are generic (Training Grounds).
        cost.reduced_generic(
            reduction
                .generic()
                .min(cost.mana_value.saturating_sub(minimum_mana)),
        )
    }
}

/// Avoid matching subjects, enumerating targets or evaluating dynamic amounts
/// for generic discounts once no generic mana remains (CR 118.7b).
fn reduce_spell_cost(
    cost: ManaCost,
    modifier: &CostModification,
    multiplier: impl FnOnce() -> i32,
    value: impl FnOnce(&EffectValue) -> i32,
) -> ManaCost {
    let CostChange::Reduce {
        amount,
        minimum_mana,
    } = &modifier.change
    else {
        return cost;
    };
    if cost.generic() == 0 && matches!(amount, ManaAmount::Generic(_)) {
        return cost;
    }
    let multiplier = multiplier();
    if multiplier <= 0 {
        return cost;
    }
    let reduction = match amount {
        ManaAmount::Generic(amount) => ManaCost::default()
            .with_generic(generic_amount(value(amount).saturating_mul(multiplier))),
        ManaAmount::Mana(amount) if multiplier == 1 => amount.clone(),
        ManaAmount::Repeated { mana, count } => {
            repeat_mana(mana, value(count).saturating_mul(multiplier))
        }
        ManaAmount::Mana(amount) => {
            (1..multiplier.min(i32::from(u8::MAX))).fold(amount.clone(), |sum, _| sum.plus(amount))
        }
    };
    apply_mana_reduction(cost, (reduction, *minimum_mana))
}

impl Game {
    fn modifier_condition(
        &self,
        modifier: &CostModification,
        controller: PlayerId,
        source: Option<ObjectId>,
        announced: Option<&crate::state::stack_object::AnnouncedCosts>,
    ) -> bool {
        modifier
            .condition
            .as_ref()
            .is_none_or(|condition| match source {
                Some(object) => {
                    self.check_source_condition_announced(condition, controller, object, announced)
                }
                None => {
                    condition.needs().fits(Default::default())
                        && self.check_static_condition(condition, controller)
                }
            })
    }

    /// A matching target earns the price change once, or once for each named
    /// counter on it. If several targets qualify, use the largest reduction.
    fn target_multiplier(
        &self,
        test: &CostTarget,
        you: PlayerId,
        source: ObjectId,
        targets: impl Iterator<Item = Target>,
    ) -> i32 {
        targets
            .filter_map(|target| match (test, target) {
                (CostTarget::This, Target::Permanent(id)) => {
                    (self.live_permanent(id).object == source).then_some(1)
                }
                (
                    CostTarget::Matching {
                        predicate,
                        whose,
                        per,
                    },
                    Target::Permanent(id),
                ) => {
                    let permanent = self.live_permanent(id);
                    (whose.matches(you, permanent.controller, || {
                        Some(self.state[permanent.object].owner)
                    }) && self.permanent_matches_predicate(id, predicate, Asker::Source(source)))
                    .then(|| {
                        per.map_or(1, |property| {
                            self.permanent_property(id, property, || self.layer_view(id))
                                .count()
                        })
                    })
                }
                (
                    CostTarget::Matching {
                        predicate,
                        whose,
                        per: None,
                    },
                    Target::StackSpell(object)
                    | Target::GraveyardCard(object)
                    | Target::ExiledCard(object),
                ) => {
                    let owner = self.state[object].owner;
                    let controller = self
                        .spell_on_stack(object)
                        .map_or(owner, |spell| spell.controller);
                    (whose.matches(you, controller, || Some(owner))
                        && self.object_matches_predicate(object, predicate, Asker::Source(source)))
                    .then_some(1)
                }
                _ => None,
            })
            .max()
            .unwrap_or(0)
    }

    pub(crate) fn spell_priced_by_targets(&self, object: ObjectId, cast: &CastChoices) -> bool {
        cast.spell(&self.state[object]).payment_costs().any(|cost| {
            matches!(
                cost,
                crate::state::ability::PaymentCost::CollectEvidenceValue(_)
            )
        }) || self.has_target_price_modifier(object, cast)
    }

    pub(super) fn has_target_price_modifier(&self, object: ObjectId, cast: &CastChoices) -> bool {
        cast.spell(&self.state[object])
            .statics
            .iter()
            .any(|ability| {
                cost_modification(ability).is_some_and(|modifier| {
                    matches!(modifier.subject, CostSubject::This) && modifier.target.is_some()
                }) && self.static_ability_functions(object, ability)
            })
            || self.with_layer_board(|board| {
                board.play_rules.iter().any(|rules| {
                    !rules.target_life_costs.is_empty()
                        || rules.spell_cost_modifiers.iter().any(|source| {
                            source.modifier.target.is_some()
                                && matches!(source.modifier.subject, CostSubject::Spells { .. })
                        })
                })
            })
    }

    fn own_spell_modifiers<'a>(
        &'a self,
        player: PlayerId,
        object: ObjectId,
        cast: &'a CastChoices,
    ) -> impl Iterator<Item = &'a CostModification> {
        cast.spell(&self.state[object])
            .statics
            .iter()
            .filter_map(move |ability| {
                let modifier = cost_modification(ability)?;
                (matches!(modifier.subject, CostSubject::This)
                    && self.static_ability_functions(object, ability)
                    && self.modifier_condition(
                        modifier,
                        player,
                        Some(object),
                        Some(&cast.announced_costs),
                    ))
                .then_some(modifier)
            })
    }

    fn spell_modifier_applies(
        &self,
        modifier: &CostModification,
        controller: PlayerId,
        source: Option<ObjectId>,
        object: ObjectId,
        cast: &CastChoices,
    ) -> bool {
        let CostSubject::Spells { predicate, origin } = &modifier.subject else {
            return false;
        };
        self.spell_subject_matches(object, cast, predicate, *origin, Asker::if_present(source))
            && self.modifier_condition(
                modifier,
                controller,
                source,
                source
                    .filter(|&s| s == object)
                    .map(|_| &cast.announced_costs),
            )
    }

    /// Whether casting `object` with `cast` matches a spell subject's
    /// casting-zone origin and card predicate (CR 601.2a, 601.2f).
    pub(super) fn spell_subject_matches(
        &self,
        object: ObjectId,
        cast: &CastChoices,
        predicate: &crate::state::predicate::CardPredicate,
        origin: CastOrigin,
        asker: Asker<'_>,
    ) -> bool {
        origin.matches(self.casting_zone(object))
            && (predicate.is_default() || cast.matches_spell(self, object, predicate, asker))
    }

    /// Spell price changes recorded on `player` by resolved effects ("artifact
    /// spells you cast this turn cost {1} less"), CR 601.2f.
    pub(super) fn player_spell_modifiers(
        &self,
        player: PlayerId,
    ) -> impl Iterator<Item = (&ContinuousEffect, &CostModification)> {
        self.player_effects(player)
            .filter_map(|effect| match &effect.modification {
                Modification::SpellCost(modifier) | Modification::NextSpellCost(modifier) => {
                    Some((effect, &**modifier))
                }
                _ => None,
            })
    }

    /// Lock in every matching one-shot grant with the total cost (CR 601.2f),
    /// including redundant discounts. Paying the cost can change eligibility.
    pub(super) fn next_spell_costs(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: &CastChoices,
    ) -> Vec<Timestamp> {
        if !self
            .state
            .effects
            .has_spell_cost(player, SpellCostRecord::OneShot)
        {
            return Vec::new();
        }
        self.player_spell_modifiers(player)
            .filter_map(|(effect, modifier)| {
                (matches!(effect.modification, Modification::NextSpellCost(_))
                    && self.spell_modifier_applies(
                        modifier,
                        effect.controller,
                        effect.source_object,
                        object,
                        cast,
                    ))
                .then_some(effect.timestamp)
            })
            .collect()
    }

    /// Usually either half leaves the same total cost. A colored reduction
    /// can make the halves price differently, so fix them before pricing.
    pub(super) fn price_depends_on_hybrid_colors(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: &CastChoices,
        cost: &ManaCost,
    ) -> bool {
        if cost.hybrid.is_empty() {
            return false;
        }
        let reduces_half = |modifier: &CostModification| {
            matches!(&modifier.change, CostChange::Reduce {
                amount: ManaAmount::Mana(reduction),
                minimum_mana: 0,
            } if cost.hybrid.iter().flatten().any(|&color| reduction.cost[color as usize] != 0))
        };
        self.own_spell_modifiers(player, object, cast)
            .any(reduces_half)
            || self
                .state
                .effects
                .has_spell_cost(player, SpellCostRecord::ManaReduction)
                && self
                    .player_spell_modifiers(player)
                    .any(|(effect, modifier)| {
                        reduces_half(modifier)
                            && self.spell_modifier_applies(
                                modifier,
                                effect.controller,
                                effect.source_object,
                                object,
                                cast,
                            )
                    })
            || self.layer_board().play_rules[player.0]
                .spell_cost_modifiers
                .iter()
                .any(|source| {
                    reduces_half(&source.modifier)
                        && self.spell_modifier_applies(
                            &source.modifier,
                            source.controller,
                            Some(source.object),
                            object,
                            cast,
                        )
                })
    }

    /// CR 601.2f: price the announced obligations. Before targets are chosen,
    /// the cheapest candidate sets the price: a target-dependent reduction
    /// applies if one would earn it, a tax only if all would.
    pub(crate) fn effective_spell_cost(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: &CastChoices,
        targets: Option<&[Target]>,
    ) -> Option<ManaCost> {
        let (cost, complete) = self.spell_cost_after_hybrid_choices(player, object, cast)?;
        complete.then(|| self.price_spell_cost(player, object, cast, targets, cost))
    }

    /// Life the spell's caster must also pay from static additional life costs
    /// ("spells your opponents cast that target this creature cost an
    /// additional 3 life", CR 118.8, 601.2f). Each source counts once. Before
    /// targets are chosen, a target-dependent cost counts only if every
    /// candidate would owe it, so a spell stays castable at other targets.
    pub(crate) fn effective_spell_life_cost(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: &CastChoices,
        targets: Option<&[Target]>,
    ) -> u32 {
        if self.with_layer_board(|board| {
            let rules = &board.play_rules[player.0];
            rules.spell_cost_modifiers.is_empty() && rules.target_life_costs.is_empty()
        }) {
            return 0;
        }
        let board = self.layer_board();
        let rules = &board.play_rules[player.0];
        let card_ref = cast.spell(&self.state[object]);
        let requirements = LazyCell::new(|| price_requirements(card_ref, cast));
        let mut life = 0u32;
        let mut charge = |source: &CostModifierSource, target: Option<&CostTarget>| {
            let modifier = &*source.modifier;
            let CostChange::IncreaseLife(value) = &modifier.change else {
                return;
            };
            if !self.spell_modifier_applies(
                modifier,
                source.controller,
                Some(source.object),
                object,
                cast,
            ) {
                return;
            }
            if let Some(test) = target {
                let taxed = |target| {
                    self.target_multiplier(
                        test,
                        source.controller,
                        source.object,
                        std::iter::once(target),
                    ) > 0
                };
                let owed = match targets {
                    Some(chosen) => chosen.iter().copied().any(taxed),
                    // Before selection, only a required clause with no untaxed
                    // legal choice can force payment.
                    None => requirements.iter().filter(|req| req.min > 0).any(|req| {
                        let mut legal = self
                            .legal_spell_targets(player, object, card_ref, req)
                            .peekable();
                        legal.peek().is_some() && legal.all(taxed)
                    }),
                };
                if !owed {
                    return;
                }
            }
            let amount = self.spell_cost_value(
                value,
                source.controller,
                Some(source.object),
                card_ref,
                &cast.announced_costs,
            );
            life = life.saturating_add(amount.max(0) as u32);
        };
        for source in &rules.spell_cost_modifiers {
            charge(source, source.modifier.target.as_ref());
        }
        if !rules.target_life_costs.is_empty() {
            if let Some(chosen) = targets {
                // CR 115.3 allows repeated targets across clauses. Each ability
                // applies once even when its source is targeted more than once.
                let mut objects: SmallVec<[_; 4]> = chosen
                    .iter()
                    .filter_map(|target| match target {
                        Target::Permanent(id) => Some(self.live_permanent(*id).object),
                        _ => None,
                    })
                    .collect();
                objects.sort_unstable();
                objects.dedup();
                for id in objects {
                    if let Some(costs) = rules.target_life_costs.get(&id) {
                        for source in costs {
                            charge(source, None);
                        }
                    }
                }
            } else {
                for source in rules.target_life_costs.values().flatten() {
                    charge(source, source.modifier.target.as_ref());
                }
            }
        }
        life
    }

    pub(super) fn price_spell_cost(
        &self,
        player: PlayerId,
        object: ObjectId,
        cast: &CastChoices,
        targets: Option<&[Target]>,
        cost: ManaCost,
    ) -> ManaCost {
        let card_ref = cast.spell(&self.state[object]);
        let effects = &self.state.effects;
        let own: smallvec::SmallVec<[_; 2]> =
            self.own_spell_modifiers(player, object, cast).collect();
        if own.is_empty()
            && cast.route.is_none()
            && cast.harmonize.creature().is_none()
            && cast.emerge.is_none()
            && cast.spending.is_none()
            && !effects.has_spell_costs(player)
            && self.player_effects(player).next().is_none()
            && self.with_layer_board(|board| {
                board.play_rules[player.0].spell_cost_modifiers.is_empty()
                    && board.player_modifications[player.0].is_empty()
            })
        {
            return cost;
        }
        let board = self.layer_board();
        let battlefield = &board.play_rules[player.0].spell_cost_modifiers;
        let permission = self.cast_play_permission(object, cast);
        let requirements = LazyCell::new(|| price_requirements(card_ref, cast));
        let candidates = || {
            requirements.iter().flat_map(|requirement| {
                self.legal_spell_targets(player, object, card_ref, requirement)
            })
        };
        let untargeted = || {
            own.iter()
                .copied()
                .filter(|modifier| modifier.target.is_none())
        };
        let evaluate = |controller, source| {
            move |value: &EffectValue| {
                self.spell_cost_value(value, controller, source, card_ref, &cast.announced_costs)
            }
        };
        let bound = evaluate(player, Some(object));
        let recorded = || {
            self.player_spell_modifiers(player)
                .map(|(effect, modifier)| (modifier, effect.controller, effect.source_object))
        };
        let battlefield = || {
            battlefield
                .iter()
                .map(|source| (&*source.modifier, source.controller, Some(source.object)))
        };
        let mut cost = untargeted().fold(cost, |cost, modifier| {
            increase_spell_cost(cost, modifier, || true, bound)
        });
        let increases = effects.has_spell_cost(player, SpellCostRecord::Increase);
        for (modifier, controller, source) in increases
            .then(recorded)
            .into_iter()
            .flatten()
            .chain(battlefield())
        {
            cost = increase_spell_cost(
                cost,
                modifier,
                || self.spell_modifier_applies(modifier, controller, source, object, cast),
                evaluate(controller, source),
            );
        }

        // "Costs {N} more to cast if it targets ..." (CR 601.2f).
        for &modifier in &own {
            let Some(test) = &modifier.target else {
                continue;
            };
            if matches!(test, CostTarget::BeyondFirst) {
                // CR 601.2f: once for each target beyond the first. Before
                // targets are chosen, the clauses' minimum already owes it.
                let count = match targets {
                    Some(targets) => targets.len(),
                    None => requirements.iter().map(|req| req.min).sum(),
                };
                for _ in 1..count {
                    cost = increase_spell_cost(cost, modifier, || true, bound);
                }
                continue;
            }
            cost = increase_spell_cost(
                cost,
                modifier,
                || match targets {
                    Some(targets) => {
                        self.target_multiplier(test, player, object, targets.iter().copied()) > 0
                    }
                    // Before targets are chosen, a tax applies only when
                    // every candidate would earn it.
                    None => {
                        let mut candidates = candidates().peekable();
                        candidates.peek().is_some()
                            && candidates.all(|target| {
                                self.target_multiplier(test, player, object, [target].into_iter())
                                    > 0
                            })
                    }
                },
                bound,
            );
        }

        // A play permission's own surcharge is an increase (CR 601.2f).
        if let Some(extra) = permission
            .as_ref()
            .and_then(|permission| permission.terms().cost_increase.as_ref())
        {
            cost = cost.plus(extra);
        }

        for modifier in untargeted() {
            cost = reduce_spell_cost(cost, modifier, || 1, bound);
        }
        let mana_reduction = effects.has_spell_cost(player, SpellCostRecord::ManaReduction);
        if mana_reduction
            || (cost.generic() != 0
                && (effects.has_spell_cost(player, SpellCostRecord::GenericReduction)
                    // Before announcement the profile supplies the face. On the stack
                    // the object itself carries it (CR 601.2a, 708.2).
                    || (effects.has_spell_cost(player, SpellCostRecord::FaceDownGenericReduction)
                        && (cast.profile == SpellProfile::FaceDown || self.state[object].is_face_down()))))
        {
            for (modifier, controller, source) in recorded() {
                cost = reduce_spell_cost(
                    cost,
                    modifier,
                    || {
                        i32::from(
                            self.spell_modifier_applies(modifier, controller, source, object, cast),
                        )
                    },
                    evaluate(controller, source),
                );
                if cost.generic() == 0 && !mana_reduction {
                    break;
                }
            }
        }
        for (modifier, controller, source) in battlefield() {
            cost = reduce_spell_cost(
                cost,
                modifier,
                || {
                    if !self.spell_modifier_applies(modifier, controller, source, object, cast) {
                        return 0;
                    }
                    // "Spells you cast that target a creature cost {2} less" (CR 601.2f).
                    match &modifier.target {
                        None => 1,
                        Some(test) => match targets {
                            Some(targets) => self.target_multiplier(
                                test,
                                controller,
                                source.unwrap_or(object),
                                targets.iter().copied(),
                            ),
                            None => self.target_multiplier(
                                test,
                                controller,
                                source.unwrap_or(object),
                                candidates(),
                            ),
                        },
                    }
                },
                evaluate(controller, source),
            );
        }
        // CR 702.180a: a generic reduction, after increases (CR 601.2f).
        if let Some(creature) = cast.harmonize.creature() {
            let generic = &mut cost.cost[crate::state::mana::Color::Generic as usize];
            let reduction = self.harmonize_reduction(creature).min(*generic);
            *generic -= reduction;
            cost.mana_value -= reduction;
        }
        // CR 702.119b: the sacrificed permanent's mana value, likewise.
        if let Some(permanent) = cast.emerge {
            let generic = &mut cost.cost[crate::state::mana::Color::Generic as usize];
            let reduction = self.object_mana_value(permanent).min(*generic);
            *generic -= reduction;
            cost.mana_value -= reduction;
        }
        for &modifier in &own {
            let Some(test) = &modifier.target else {
                continue;
            };
            cost = reduce_spell_cost(
                cost,
                modifier,
                || match targets {
                    Some(targets) => {
                        self.target_multiplier(test, player, object, targets.iter().copied())
                    }
                    None => self.target_multiplier(test, player, object, candidates()),
                },
                bound,
            );
        }

        // CR 601.2h applies spending permissions after settling the total.
        let route_spending = permission
            .as_ref()
            .and_then(|permission| permission.terms().spending)
            .or(cast.spending);
        let grant = |modification: &Modification, asker| {
            let (predicate, spending) = match modification {
                Modification::SpendAnyManaToCast(p) => (p, ManaSpending::AnyType),
                Modification::SpendAnyColorToCast(p) => (p, ManaSpending::AnyColor),
                _ => return None,
            };
            cast.matches_spell(self, object, predicate, asker)
                .then_some(spending)
        };
        // AnyType also covers {C}, so it subsumes AnyColor regardless of timestamp.
        let statics = board.player_modifications[player.0]
            .iter()
            .filter_map(|rule| {
                grant(&rule.modification, Asker::Source(rule.source)).filter(|_| rule.applies(self))
            });
        let effects = effects
            .has_player_effect(player, PlayerEffectRecord::Spending)
            .then(|| self.player_effects(player))
            .into_iter()
            .flatten()
            .filter_map(|effect| {
                grant(
                    &effect.modification,
                    Asker::if_present(effect.source_object),
                )
            });
        let spending = statics.chain(effects).chain(route_spending).max();
        // When mana is forbidden, preserve the original pips for convoke.
        let Some(spending) = spending.filter(|_| cost.purpose.allows_mana()) else {
            return cost;
        };
        let colors = self.life_payment_colors_on(&board, player);
        if colors == 0 {
            return cost.spent_as(spending);
        }

        let mut covered = 0u8;
        for color in crate::state::mana::Color::COLORS {
            if colors & color.bit() != 0 {
                covered = covered.saturating_add(cost.cost[color as usize]);
            }
        }
        for &[a, b] in &cost.hybrid {
            if colors & (a.bit() | b.bit()) != 0 {
                covered = covered.saturating_add(1);
            }
        }
        let mut cost = cost.spent_as(spending);
        // Keep a life option for a symbol the spending permission made generic.
        covered = covered.min(cost.any_mana);
        cost.any_mana -= covered;
        cost.cost[crate::state::mana::Color::Generic as usize] -= covered;
        cost.phyrexian_any = cost.phyrexian_any.saturating_add(covered);
        cost
    }

    fn own_activation_reductions<'a>(
        &'a self,
        player: PlayerId,
        object: ObjectId,
        ability: &'a ActivatedAbilityDefinition,
    ) -> impl Iterator<Item = (ManaCost, u8)> + 'a {
        ability
            .cost_modifications
            .iter()
            .filter_map(move |modifier| {
                if modifier.target.is_some()
                    || !self.modifier_condition(modifier, player, Some(object), None)
                {
                    return None;
                }
                mana_reduction(&modifier.change, |value| {
                    if let EffectValue::Objects { of, in_zone: None } = value {
                        if let Some(predicate) = of.as_each_you_control() {
                            return i32::from(self.controlled_matches(
                                player,
                                predicate,
                                Asker::Source(object),
                            ));
                        }
                    }
                    self.bound_value(value, player, Some(object), None)
                })
            })
    }

    /// The priced cost to plot `object` (CR 702.170a): its printed plot cost
    /// from hand or the top of the library, or when `granted` its mana cost
    /// from the top of the library (CR 702.170f; `{X}` is 0, CR 107.3b).
    pub(crate) fn plot_cost(
        &self,
        player: PlayerId,
        object: ObjectId,
        granted: bool,
    ) -> Option<ManaCost> {
        let record = self.state.object(object).ok()?;
        let printed = if granted {
            None
        } else {
            // Priority checks every candidate. Reject non-plot cards before scanning the hand.
            let cost = record.plot()?;
            if self.state.zones.contains(object, ZoneType::Hand, player) {
                // Doc Aurlock only discounts plots from hand.
                let board = self.layer_board();
                return Some(self.price_special_action(
                    cost.clone(),
                    &board.play_rules[player.0].plot_cost_modifiers,
                ));
            }
            Some(cost)
        };
        if record.types.is_land()
            || self.state.zones.top(ZoneType::Library, player) != Some(object)
            || !self.layer_board().play_rules[player.0].plot_library_top
        {
            return None;
        }
        if let Some(cost) = printed {
            return Some(cost.clone());
        }
        let mut cost = record.mana_cost.clone()?;
        cost.x = 0;
        Some(cost)
    }

    // CR 702.168e: read disguise modifiers from the face-up printing.
    pub(super) fn price_turn_up_cost(
        &self,
        object: ObjectId,
        controller: PlayerId,
        printing: &PrintedCharacteristics,
        cost: ManaCost,
        mut counts: Option<&mut DisguiseCounts>,
    ) -> ManaCost {
        let prices = printing
            .statics
            .iter()
            .filter_map(cost_modification)
            .filter(|modifier| matches!(modifier.subject, CostSubject::ThisDisguise))
            .filter_map(|modifier| {
                self.special_action_price(object, controller, modifier, counts.as_deref_mut())
            });
        apply_activation_prices(cost, prices)
    }

    fn price_special_action(&self, cost: ManaCost, modifiers: &[CostModifierSource]) -> ManaCost {
        let prices = modifiers.iter().filter_map(|source| {
            self.special_action_price(source.object, source.controller, &source.modifier, None)
        });
        apply_activation_prices(cost, prices)
    }

    fn special_action_price(
        &self,
        object: ObjectId,
        controller: PlayerId,
        modifier: &CostModification,
        counts: Option<&mut DisguiseCounts>,
    ) -> Option<ActivationPrice> {
        if !self.modifier_condition(modifier, controller, Some(object), None) {
            return None;
        }
        activation_price(&modifier.change, |value| {
            let evaluate = || self.bound_value(value, controller, Some(object), None);
            match counts {
                Some(counts) => counts.read(controller, value, evaluate),
                None => evaluate(),
            }
        })
    }

    pub(super) fn price_card_activation_cost(
        &self,
        player: PlayerId,
        object: ObjectId,
        ability: &ActivatedAbilityDefinition,
        cost: ManaCost,
    ) -> ManaCost {
        let board = self.layer_board();
        let battlefield = board.play_rules[player.0]
            .activation_cost_modifiers
            .iter()
            .filter(|source| {
                source.modifier.target.is_none()
                    && (source.modifier.activation_zone.is_some()
                        || matches!(source.modifier.change, CostChange::Increase(_))
                        || matches!(
                            source.modifier.subject,
                            CostSubject::Activated { any_zone: true, .. }
                        ))
                    && self.activation_modifier_matches(source, object, ability)
            })
            .filter_map(|source| {
                activation_price(&source.modifier.change, |value| {
                    self.bound_value(value, source.controller, Some(source.object), None)
                })
            });
        let own = self
            .own_activation_reductions(player, object, ability)
            .map(|(cost, floor)| ActivationPrice::Reduce(cost, floor));
        apply_activation_prices(cost, battlefield.chain(own))
    }

    pub(super) fn price_activation_cost(
        &self,
        board: &LayerBoard,
        id: PermanentId,
        ability: &ActivatedAbilityDefinition,
        cost: ManaCost,
    ) -> ManaCost {
        let permanent = self.live_permanent(id);
        let player = permanent.controller;
        let object = permanent.object;
        let battlefield = board.play_rules[player.0]
            .activation_cost_modifiers
            .iter()
            .filter_map(|source| {
                let modifier = &source.modifier;
                if modifier.target.is_some()
                    || modifier
                        .activation_zone
                        .is_some_and(|zone| zone != ZoneType::Battlefield)
                {
                    return None;
                }
                let subject = match &modifier.subject {
                    CostSubject::Activated {
                        source: predicate,
                        ability: kind,
                        other,
                        non_mana,
                        ..
                    } => {
                        kind.is_none_or(|kind| ability.is_kind(kind))
                            && !(*other && source.object == object)
                            && !(*non_mana && ability.is_mana_ability())
                            && {
                                let asker = self.object_predicate_source(
                                    Asker::Source(source.object),
                                    predicate,
                                    |id| Some(board.view(id)),
                                );
                                matches_view(self, id, predicate, board.view(id), asker)
                            }
                    }
                    CostSubject::ThisActivated { ability: kind } => {
                        source.object == object && kind.is_none_or(|kind| ability.is_kind(kind))
                    }
                    CostSubject::This
                    | CostSubject::Spells { .. }
                    | CostSubject::Plot
                    | CostSubject::Unlock
                    | CostSubject::ThisDisguise => false,
                };
                if !subject
                    || !self.modifier_condition(
                        modifier,
                        source.controller,
                        Some(source.object),
                        None,
                    )
                {
                    return None;
                }
                activation_price(&modifier.change, |value| {
                    self.bound_value(value, source.controller, Some(source.object), None)
                })
            });
        let power_up = (ability.restrictions.power_up
            && permanent.entered_this_turn(self.state.turn.turn_number))
        .then(|| self.copiable_printed(object).mana_cost.as_ref())
        .flatten()
        .map(|cost| ActivationPrice::Reduce(cost.clone(), 0));
        let own = self
            .own_activation_reductions(player, object, ability)
            .map(|(cost, floor)| ActivationPrice::Reduce(cost, floor));
        let cost =
            apply_activation_prices(cost, power_up.into_iter().chain(own).chain(battlefield));
        // CR 601.2h: spending permissions apply to the settled total.
        let any_color = board.player_modifications[player.0].iter().any(|rule| {
            let Modification::SpendAnyColorToActivate(sources) = &rule.modification else {
                return false;
            };
            rule.applies(self) && {
                let asker =
                    self.object_predicate_source(Asker::Source(rule.source), sources, |id| {
                        Some(board.view(id))
                    });
                matches_view(self, id, sources, board.view(id), asker)
            }
        });
        if any_color {
            cost.spent_as(ManaSpending::AnyColor)
        } else {
            cost
        }
    }

    pub(crate) fn activation_priced_by_targets(
        &self,
        player: PlayerId,
        ability: &ActivatedAbilityDefinition,
    ) -> bool {
        ability
            .cost_modifications
            .iter()
            .any(|modifier| modifier.target.is_some())
            || ability.equip
                && self.with_layer_board(|board| {
                    let modifiers = &board.play_rules[player.0].activation_cost_modifiers;
                    modifiers
                        .iter()
                        .any(|source| source.modifier.target.is_some())
                        || !modifiers.is_empty()
                            && ability.costs.iter().any(PaymentCost::has_mana_branch)
                })
    }

    fn activation_modifier_matches(
        &self,
        source: &CostModifierSource,
        object: ObjectId,
        ability: &ActivatedAbilityDefinition,
    ) -> bool {
        let subject = match &source.modifier.subject {
            CostSubject::Activated {
                source: predicate,
                ability: kind,
                other,
                non_mana,
                ..
            } => {
                kind.is_none_or(|kind| ability.is_kind(kind))
                    && !(*other && source.object == object)
                    && !(*non_mana && ability.is_mana_ability())
                    && (predicate.is_default()
                        || self.object_matches_predicate(
                            object,
                            predicate,
                            Asker::Source(source.object),
                        ))
            }
            CostSubject::ThisActivated { ability: kind } => {
                source.object == object && kind.is_none_or(|kind| ability.is_kind(kind))
            }
            CostSubject::This
            | CostSubject::Spells { .. }
            | CostSubject::Plot
            | CostSubject::Unlock
            | CostSubject::ThisDisguise => false,
        };
        subject
            && source
                .modifier
                .activation_zone
                .is_none_or(|zone| zone == ability.zone.zone())
            && self.modifier_condition(
                &source.modifier,
                source.controller,
                Some(source.object),
                None,
            )
    }

    /// CR 601.2f, 702.6a. The mana branch of an alternative activation cost
    /// takes the battlefield's untargeted modifiers (Firion's equip
    /// reduction) before the target-priced ones.
    pub(crate) fn price_activation_branch(
        &self,
        player: PlayerId,
        object: Option<ObjectId>,
        ability: &ActivatedAbilityDefinition,
        targets: impl Iterator<Item = Target> + Clone,
        cost: ManaCost,
    ) -> ManaCost {
        let cost = match object.and_then(|object| self.state.permanent_of(object)) {
            Some(id) => self.price_activation_cost(&self.layer_board(), id, ability, cost),
            None => cost,
        };
        self.price_activation_targets(player, object, ability, targets, cost)
    }

    /// The printed and battlefield prices are already fixed. Target choices
    /// supply the remaining reductions on that finalized cost.
    pub(crate) fn price_activation_targets(
        &self,
        player: PlayerId,
        object: Option<ObjectId>,
        ability: &ActivatedAbilityDefinition,
        targets: impl Iterator<Item = Target> + Clone,
        cost: ManaCost,
    ) -> ManaCost {
        let Some(object) = object.filter(|_| self.activation_priced_by_targets(player, ability))
        else {
            return cost;
        };
        let own = ability.cost_modifications.iter().filter_map(|modifier| {
            let test = modifier.target.as_ref()?;
            if !self.modifier_condition(modifier, player, Some(object), None) {
                return None;
            }
            let multiplier = self.target_multiplier(test, player, object, targets.clone());
            mana_reduction(&modifier.change, |value| {
                self.bound_value(value, player, Some(object), None)
                    .saturating_mul(multiplier)
            })
        });
        let board = ability.equip.then(|| self.layer_board());
        let battlefield = board.iter().flat_map(|board| {
            board.play_rules[player.0]
                .activation_cost_modifiers
                .iter()
                .filter_map(|source| {
                    let test = source.modifier.target.as_ref()?;
                    if !self.activation_modifier_matches(source, object, ability) {
                        return None;
                    }
                    let multiplier = self.target_multiplier(
                        test,
                        source.controller,
                        source.object,
                        targets.clone(),
                    );
                    mana_reduction(&source.modifier.change, |value| {
                        self.bound_value(value, source.controller, Some(source.object), None)
                            .saturating_mul(multiplier)
                    })
                })
        });
        own.chain(battlefield).fold(cost, apply_mana_reduction)
    }

    /// When every target-dependent price on this activation is a generic
    /// reduction earned only by targeting its grantor (CR 601.2f), a host
    /// other than those grantors pays the untargeted price. Returns those
    /// grantor permanents, or `None` for any other modifier shape.
    pub(crate) fn activation_self_discount_hosts(
        &self,
        player: PlayerId,
        object: ObjectId,
        ability: &ActivatedAbilityDefinition,
    ) -> Option<Vec<Target>> {
        let generic_self_reduction = |modifier: &CostModification| {
            matches!(modifier.target, Some(CostTarget::This))
                && matches!(
                    modifier.change,
                    CostChange::Reduce {
                        amount: ManaAmount::Generic(_),
                        ..
                    }
                )
        };
        let mut hosts = Vec::new();
        for modifier in &ability.cost_modifications {
            if modifier.target.is_none()
                || !self.modifier_condition(modifier, player, Some(object), None)
            {
                continue;
            }
            if !generic_self_reduction(modifier) {
                return None;
            }
            hosts.extend(self.state.permanent_of(object).map(Target::Permanent));
        }
        if ability.equip {
            for source in &self.layer_board().play_rules[player.0].activation_cost_modifiers {
                if source.modifier.target.is_none()
                    || !self.activation_modifier_matches(source, object, ability)
                {
                    continue;
                }
                if !generic_self_reduction(&source.modifier) {
                    return None;
                }
                hosts.extend(
                    self.state
                        .permanent_of(source.object)
                        .map(Target::Permanent),
                );
            }
        }
        hosts.sort_unstable();
        hosts.dedup();
        Some(hosts)
    }

    pub(super) fn activation_alternative_cost(
        &self,
        player: PlayerId,
        object: Option<ObjectId>,
        ability: &ActivatedAbilityDefinition,
    ) -> Option<ManaCost> {
        let object = object.filter(|_| ability.equip && !ability.waterbend)?;
        self.layer_board().play_rules[player.0]
            .activation_cost_modifiers
            .iter()
            .find_map(|source| {
                let CostChange::Alternative(cost) = &source.modifier.change else {
                    return None;
                };
                self.activation_modifier_matches(source, object, ability)
                    .then(|| cost.clone())
            })
    }

    pub(crate) fn activation_has_free_alternative(
        &self,
        player: PlayerId,
        object: Option<ObjectId>,
        ability: &ActivatedAbilityDefinition,
    ) -> bool {
        self.activation_alternative_cost(player, object, ability)
            .is_some_and(|cost| cost.mana_value == 0 && cost.x == 0)
    }

    /// CR 606.5 combines the printed symbol, additional loyalty costs and
    /// continuous modifiers into one signed cost. This is its offset at any X.
    pub(super) fn loyalty_cost_adjustment(
        &self,
        player: PlayerId,
        source: ActivationSource,
        ability: &ActivatedAbilityDefinition,
    ) -> i32 {
        let source_counters = |cost: Option<(CounterKind, u16)>| {
            cost.filter(|(kind, _)| *kind == CounterKind::Loyalty)
                .map_or(0, |(_, count)| i32::from(count))
        };
        let additional =
            source_counters(ability.add_counters()) - source_counters(ability.remove_counters());
        let ActivationSource::Permanent(id) = source else {
            return additional;
        };
        let Some(object) = self.permanent_object(id) else {
            return additional;
        };
        let board = self.layer_board();
        let delta: i32 = board.play_rules[player.0]
            .activation_cost_modifiers
            .iter()
            .filter_map(|source| {
                let CostChange::Loyalty(delta) = source.modifier.change else {
                    return None;
                };
                self.activation_modifier_matches(source, object, ability)
                    .then_some(delta)
            })
            .sum();
        additional + delta
    }
}

#[test]
fn activation_increases_precede_even_earlier_reductions_with_floors() {
    let one = ManaCost::parse("1");
    let prices = [
        ActivationPrice::Reduce(one.clone(), 1),
        ActivationPrice::Increase(one.clone()),
    ];
    assert_eq!(apply_activation_prices(one.clone(), prices), one);
}

#[cfg(test)]
mod activation_price_tests {
    use super::*;

    #[test]
    fn disguise_counts_share_only_identical_source_independent_reads() {
        use crate::state::ability::{Except, ObjectClause, ObjectSelector};
        let mut counts = DisguiseCounts::default();
        let objects = |predicate| EffectValue::Objects {
            of: Box::new(ObjectSelector::each(ObjectClause::graveyard_card_you_own(
                predicate,
            ))),
            in_zone: None,
        };
        let spells = objects(CardPredicate::instant_or_sorcery());
        assert_eq!(counts.read(PlayerId(0), &spells, || 3), 3);
        assert_eq!(counts.read(PlayerId(0), &spells, || unreachable!()), 3);
        assert_eq!(counts.read(PlayerId(1), &spells, || 1), 1);
        let chosen = objects(CardPredicate::default().with(|fields| {
            fields.source_relation = Some(crate::state::predicate::SourceRelation::ChosenCardType);
        }));
        assert_eq!(counts.read(PlayerId(1), &chosen, || 2), 2);
        assert_eq!(counts.read(PlayerId(1), &chosen, || 5), 5);
        let mut creatures = objects(CardPredicate::creature());
        assert_eq!(counts.read(PlayerId(1), &creatures, || 4), 4);
        let EffectValue::Objects { of, .. } = &mut creatures else {
            unreachable!()
        };
        let ObjectSelector::Each(each) = of.as_mut() else {
            unreachable!()
        };
        each.except = Some(Except::This);
        assert_eq!(counts.read(PlayerId(1), &creatures, || 2), 2);
        assert_eq!(counts.read(PlayerId(1), &creatures, || 3), 3);
    }

    #[test]
    fn unlock_costs_match_ordered_pricing() {
        use crate::state::{ability::Condition, mana::SpendingContext, player::PlayerConfig};
        let players =
            ["a", "b"].map(|name| PlayerConfig::new(name, [("Island".into(), 40)].into()));
        let mut game = Game::new(Vec::from(players), 244, true);
        game.keep_opening_hands();
        let controller = game.active_player();
        let id = game
            .scenario_force_battlefield(controller, "Island", true)
            .unwrap();
        let object = game.permanent_object(id).unwrap();
        let check = |modifiers: Vec<CostModification>| {
            let sources: Vec<_> = modifiers
                .into_iter()
                .map(|modifier| CostModifierSource {
                    object,
                    controller,
                    modifier: Arc::new(modifier),
                })
                .collect();
            let unlock = UnlockCosts::from_sources(sources.clone());
            for printed in ["0", "2", "U", "3UB"] {
                let cost = ManaCost {
                    purpose: SpendingContext::UnlockDoor,
                    ..ManaCost::parse(printed)
                };
                assert_eq!(
                    unlock.price(&game, cost.clone()),
                    game.price_special_action(cost, &sources)
                );
            }
        };
        let reduce = |n: i32| CostModification::reduce(CostSubject::Unlock, n);
        check(vec![]);
        check(vec![reduce(1), reduce(1)]);
        check(vec![reduce(-1), reduce(300), reduce(1)]);
        for other in [
            CostModification::increase(CostSubject::Unlock, 2),
            CostModification::reduce_with_floor(CostSubject::Unlock, 3, 2),
            CostModification::reduce(CostSubject::Unlock, ManaCost::parse("U")),
            reduce(2).when(Condition::DuringCombat),
        ] {
            check(vec![other.clone(), reduce(1)]);
            check(vec![reduce(1), other]);
        }
    }

    /// CR 601.2f: Agatha's floored reduction and Blossoming Tortoise's
    /// unfloored one give {0} from {2} in either entry order.
    #[test]
    fn floored_reduction_applies_before_unfloored_in_any_order() {
        let one = || ManaCost::parse("{1}");
        let floored = || ActivationPrice::Reduce(one(), 1);
        let plain = || ActivationPrice::Reduce(one(), 0);
        let two = ManaCost::parse("{2}");
        for prices in [[floored(), plain()], [plain(), floored()]] {
            assert_eq!(apply_activation_prices(two.clone(), prices).generic(), 0);
        }
        assert_eq!(
            apply_activation_prices(two.clone(), [ActivationPrice::Reduce(two.clone(), 1)])
                .generic(),
            1
        );
    }
}
